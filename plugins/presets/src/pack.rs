//! A preset as it is kept: about a tenth of its text, because all the files of a plugin together can have 8 MB.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::format::{AdsBackground, Binding, Dialog, Labelled, Location, Preset, PresetFurni, Recolorable, Spot, WiredBox, Wireds};
use crate::labels::Label;
use crate::script::Hand;
use crate::walls::Hung;
use crate::wired::WiredKind;

/// How many things are read before the client goes on.
const AT_ONCE: usize = 100;
/// The heights are kept with four decimals.
const PARTS: f64 = 10_000.0;
/// A preset with something on the walls ends with it, with its length and with this, so that it is found without reading the rest.
const WALLS: &[u8; 8] = b"\xF5walls\xF5\x01";
const LENGTH: usize = size_of::<u32>();

type PackedFurni<T> = (i32, u32, i32, i32, i32, i32, Option<T>);
type Lists = (Vec<i32>, Vec<i32>, Vec<i32>, Vec<i32>, Vec<i32>, Vec<String>);
type Extras = (Option<i32>, Option<i32>, Option<bool>, Option<bool>, Option<String>);
type Boxed = (i32, String, Lists, Extras);
type Pose = (i32, i32, Option<(i32, i32)>, Option<i32>, Option<i32>, Option<String>);

#[derive(Serialize)]
struct Packed {
    classes: Vec<String>,
    furni: Vec<PackedFurni<String>>,
    wired: [Vec<Boxed>; 6],
    variables: BTreeMap<String, String>,
    poses: Vec<Pose>,
    backgrounds: Vec<(i32, [String; 4])>,
    colours: Vec<(i32, [String; 3])>,
}

fn boxed(wired: &WiredBox) -> Boxed {
    let WiredBox { options, items, second_items, furni_sources, user_sources, variable_ids, .. } = wired.clone();
    let lists = (options, items, second_items, furni_sources, user_sources, variable_ids);
    let extras = (wired.delay, wired.quantifier, wired.filter, wired.inverse, wired.variable_id.clone());
    (wired.wired_id, wired.config.clone(), lists, extras)
}

fn unboxed((wired_id, config, lists, extras): Boxed) -> WiredBox {
    let (options, items, second_items, furni_sources, user_sources, variable_ids) = lists;
    let (delay, quantifier, filter, inverse, variable_id) = extras;
    WiredBox {
        wired_id,
        options,
        config,
        items,
        second_items,
        furni_sources,
        user_sources,
        variable_ids,
        delay,
        quantifier,
        filter,
        inverse,
        variable_id,
    }
}

async fn all_boxed(hand: &Hand, wired: &[WiredBox]) -> Vec<Boxed> {
    let mut all = Vec::with_capacity(wired.len());
    for some in wired.chunks(AT_ONCE) {
        all.extend(some.iter().map(boxed));
        if some.len() == AT_ONCE {
            hand.rest().await;
        }
    }
    all
}

pub async fn pack(hand: &Hand, preset: &Preset) -> Vec<u8> {
    let is_large = preset.furni.len() > AT_ONCE;
    let (mut classes, mut numbers) = (Vec::new(), HashMap::new());
    let mut number = |class: &str| {
        *numbers.entry(class.to_owned()).or_insert_with(|| {
            classes.push(class.to_owned());
            classes.len() as u32 - 1
        })
    };
    let pieces = preset.furni.iter().map(|furni| {
        let Location { x, y, z } = furni.location;
        (furni.id, number(&furni.class_name), x, y, (z * PARTS).round() as i32, furni.rotation, furni.state.clone())
    });
    let furni = pieces.collect();
    if is_large {
        hand.rest_after(preset.furni.len() / AT_ONCE / 3).await;
    }
    let [one, two, three, four, five, six] = WiredKind::ALL.map(|kind| all_boxed(hand, preset.wired.of(kind)));
    let wired = [one.await, two.await, three.await, four.await, five.await, six.await];
    let pose = |binding: &Binding| {
        let Binding { furni_id, wired_id, location, rotation, altitude, state } = binding.clone();
        (furni_id, wired_id, location.map(|spot| (spot.x, spot.y)), rotation, altitude, state)
    };
    let background = |ads: &AdsBackground| {
        let AdsBackground { furni_id, image_url, offset_x, offset_y, offset_z } = ads.clone();
        (furni_id, [image_url, offset_x, offset_y, offset_z])
    };
    let colour = |painted: &Recolorable| {
        let Recolorable { furni_id, red, green, blue } = painted.clone();
        (furni_id, [red, green, blue])
    };
    let packed = Packed {
        classes,
        furni,
        wired,
        variables: preset.wired.variables_map.clone(),
        poses: preset.bindings.iter().map(pose).collect(),
        backgrounds: preset.ads_backgrounds.iter().map(background).collect(),
        colours: preset.recolorables.iter().map(colour).collect(),
    };
    if is_large {
        hand.rest_after(preset.furni.len() / AT_ONCE / 3).await;
    }
    let bytes = postcard::to_allocvec(&packed).unwrap_or_default();
    // They came later, so they go behind: a preset without them is as it always was.
    let dialogs: Vec<(i32, &[u8])> = preset.dialogs.iter().map(|dialog| (dialog.furni_id, dialog.settings.as_slice())).collect();
    let labels: Vec<_> = preset.labels.iter().map(|Labelled { furni_id, label }| (furni_id, label)).collect();
    let bytes = match (dialogs.is_empty(), labels.is_empty()) {
        (true, true) => bytes,
        (false, true) => postcard::to_extend(&dialogs, bytes).unwrap_or_default(),
        (_, false) => postcard::to_extend(&(dialogs, labels), bytes).unwrap_or_default(),
    };
    if preset.walls.is_empty() && preset.origin.is_none() {
        return bytes;
    }
    let own = bytes.len();
    let origin = preset.origin.map(|origin| (origin.x, origin.y));
    let walls: Vec<_> = preset.walls.iter().map(packed_hung).collect();
    let mut bytes = postcard::to_extend(&(origin, walls), bytes).unwrap_or_default();
    bytes.extend(((bytes.len() - own) as u32).to_le_bytes());
    bytes.extend(WALLS);
    bytes
}

type PackedHung<T> = (T, bool, i32, i32, i32, i32, T);

fn packed_hung(hung: &Hung) -> PackedHung<&str> {
    let Hung { class_name, is_right, along, depth, height, state, text } = hung;
    (class_name, *is_right, *along, *depth, *height, *state, text)
}

/// What is not on the walls, and what is there with the tile where the preset was.
fn parted(bytes: &[u8]) -> Option<(&[u8], Vec<Hung>, Option<Spot>)> {
    let Some((rest, length)) = bytes.strip_suffix(WALLS).and_then(|rest| rest.split_last_chunk::<LENGTH>()) else {
        return Some((bytes, Vec::new(), None));
    };
    let (rest, walls) = rest.split_at_checked(rest.len().checked_sub(u32::from_le_bytes(*length) as usize)?)?;
    let (origin, walls): (Option<(i32, i32)>, Vec<PackedHung<String>>) = postcard::from_bytes(walls).ok()?;
    let hung = |(class_name, is_right, along, depth, height, state, text)| Hung { class_name, is_right, along, depth, height, state, text };
    Some((rest, walls.into_iter().map(hung).collect(), origin.map(|(x, y)| Spot { x, y })))
}

#[cfg(test)]
pub fn pack_now(preset: &Preset) -> Vec<u8> {
    let preset = preset.clone();
    crate::script::tests::finish(|hand| async move { pack(&hand, &preset).await })
}

/// Only the furni of a preset, which is all that is seen of it before it is built.
#[derive(Debug, Default)]
pub struct Model {
    /// The kinds, with how many furni there are of each one.
    pub classes: Vec<(Rc<str>, usize)>,
    pub furni: Vec<Piece>,
    pub walls: Vec<Hung>,
}

/// A furni of a model.
#[derive(Debug, Clone, Copy)]
pub struct Piece {
    /// The place of its kind in the list.
    pub class: usize,
    pub at: Location,
    pub rotation: i32,
    pub state: i32,
}

impl Model {
    pub async fn unpack(hand: &Hand, bytes: &[u8]) -> Option<Self> {
        let (bytes, walls, _) = parted(bytes)?;
        let mut reader = Reader { hand, rest: bytes };
        let mut classes = reader.all(|class: Cow<'_, str>| Some((Rc::from(&*class), 0))).await?;
        let piece = |(_, class, x, y, z, rotation, state): PackedFurni<Cow<'_, str>>| {
            let class = class as usize;
            classes.get_mut(class)?.1 += 1;
            let state = state.and_then(|state| state.trim().parse().ok()).unwrap_or_default();
            Some(Piece { class, at: Location { x, y, z: f64::from(z) / PARTS }, rotation, state })
        };
        let furni = reader.all(piece).await?;
        Some(Self { classes, furni, walls })
    }

    #[cfg(test)]
    pub fn of(preset: &Preset) -> Self {
        let packed = pack_now(preset);
        crate::script::tests::finish(|hand| async move { Self::unpack(&hand, &packed).await }).unwrap()
    }

    pub fn size(&self) -> (i32, i32) {
        let end = |of: fn(&Location) -> i32| self.furni.iter().map(|furni| of(&furni.at) + 1).max().unwrap_or(0);
        (end(|at| at.x), end(|at| at.y))
    }
}

/// Reads what is packed one after another, and lets the client go on now and then.
struct Reader<'a> {
    hand: &'a Hand,
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn next<T: Deserialize<'a>>(&mut self) -> Option<T> {
        let (found, rest) = postcard::take_from_bytes(self.rest).ok()?;
        self.rest = rest;
        Some(found)
    }

    async fn all<T: Deserialize<'a>, R>(&mut self, mut turn: impl FnMut(T) -> Option<R>) -> Option<Vec<R>> {
        let count: usize = self.next()?;
        let mut found = Vec::new();
        for index in 0..count {
            if index % AT_ONCE == AT_ONCE - 1 {
                self.hand.rest().await;
            }
            found.push(turn(self.next()?)?);
        }
        Some(found)
    }
}

pub async fn unpack(hand: &Hand, bytes: &[u8]) -> Option<Preset> {
    let (bytes, walls, origin) = parted(bytes)?;
    let mut reader = Reader { hand, rest: bytes };
    let classes: Vec<String> = reader.next()?;
    let mut counts: HashMap<u32, usize> = HashMap::new();
    let furni = reader.all(|(id, class, x, y, z, rotation, state): PackedFurni<String>| {
        let class_name = classes.get(class as usize)?.clone();
        let count = counts.entry(class).or_default();
        let name = format!("{class_name}[{count}]");
        *count += 1;
        Some(PresetFurni { id, name, class_name, location: Location { x, y, z: f64::from(z) / PARTS }, rotation, state })
    });
    let furni = furni.await?;
    let mut wired = Wireds::default();
    for kind in WiredKind::ALL {
        *wired.of_mut(kind) = reader.all(|one| Some(unboxed(one))).await?;
    }
    wired.variables_map = reader.next()?;
    let binding = |(furni_id, wired_id, location, rotation, altitude, state): Pose| {
        let location = location.map(|(x, y)| Spot { x, y });
        Some(Binding { furni_id, wired_id, location, rotation, altitude, state })
    };
    let bindings = reader.all(binding).await?;
    let background = |(furni_id, [image_url, offset_x, offset_y, offset_z]): (i32, [String; 4])| {
        Some(AdsBackground { furni_id, image_url, offset_x, offset_y, offset_z })
    };
    let ads_backgrounds = reader.all(background).await?;
    let recolorables =
        reader.all(|(furni_id, [red, green, blue]): (i32, [String; 3])| Some(Recolorable { furni_id, red, green, blue })).await?;
    let dialogs = if reader.rest.is_empty() {
        Vec::new()
    } else {
        reader.all(|(furni_id, settings): (i32, Vec<u8>)| Some(Dialog { furni_id, settings })).await?
    };
    let labels = if reader.rest.is_empty() {
        Vec::new()
    } else {
        reader.all(|(furni_id, label): (i32, Label)| Some(Labelled { furni_id, label })).await?
    };
    Some(Preset { furni, wired, bindings, ads_backgrounds, recolorables, dialogs, labels, walls, origin })
}
