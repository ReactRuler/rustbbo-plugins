//! Saving what there is in an area of the room as a preset.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use plugins::prelude::FurniId;

use crate::area::Area;
use crate::dialogs::{is_contract, is_dialog};
use crate::format::{AdsBackground, Binding, Dialog, Labelled, Location, Preset, PresetFurni, Recolorable, Spot, WiredBox, Wireds};
use crate::labels::{Known, Label, Labels, is_label};
use crate::look::{Dress, RoomFurni, RoomLook};
use crate::script::{Hand, Heard, Order, Wish};
use crate::turning::is_area;
use crate::walls::{Corner, Ground, Hook, Hung, Walls, is_note};
use crate::wired::{Extra, Named, WiredKind, WiredSettings};

const BETWEEN_WIRED_MS: f64 = 110.0;
const LAST_WIRED_MS: f64 = 1_500.0;
const VARIABLES_MS: f64 = 5_000.0;
const DRESS_AT_ONCE: usize = 60;
const GATHERED_AT_ONCE: usize = 80;
const ROUNDS: usize = 5;
const NOTHING: &str = "N";
/// These remember how their furni were when they were saved, written in their text.
const REMEMBERS_FURNI: [&str; 4] = ["wf_act_match_to_sshot", "wf_cnd_match_snapshot", "wf_cnd_not_match_snap", "wf_trg_stuff_state"];

pub struct Capture {
    pub area: Area,
    pub may_read_wired: bool,
    pub labels: Labels,
    /// What hangs on the walls, when it is saved too.
    pub walls: Option<Walls>,
    /// Only these, when they are chosen one by one. What hangs can then be out of the area.
    pub only: Option<BTreeSet<FurniId>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Captured {
    pub preset: Preset,
    pub skips_wired: bool,
    /// How many windows and old wired the hotel did not show.
    pub unread: usize,
    pub contracts: usize,
    /// How many labels were written before the plugin could hear them.
    pub untold: usize,
    /// Whether something was hung on the walls before the plugin could hear where.
    pub skips_walls: bool,
    /// The sticky notes, which are not saved.
    pub notes: usize,
}

fn inside(look: &RoomLook, area: Area) -> Vec<(i32, &RoomFurni)> {
    let is_inside = |furni: &RoomFurni| area.has((furni.place.x, furni.place.y));
    let mut inside: Vec<_> = look.furni.iter().filter(|(_, furni)| is_inside(furni)).map(|(id, furni)| (*id, furni)).collect();
    inside.sort_by(|(id, a), (other, b)| {
        let tiles = (a.place.x, a.place.y).cmp(&(b.place.x, b.place.y));
        tiles.then(a.z.total_cmp(&b.z)).then(id.cmp(other))
    });
    inside
}

pub async fn capture(hand: Hand, order: Capture) -> Result<Captured, String> {
    let mut look = hand.look().await;
    if let Some(only) = &order.only {
        look.furni.retain(|id, _| only.contains(&FurniId { number: *id, on_wall: false }));
    }
    let furni = inside(&look, order.area);
    let (walls, notes) = match order.walls.as_ref().filter(|walls| walls.are_known) {
        Some(walls) => hanging(&hand, walls, &look, &order).await,
        None => (Vec::new(), 0),
    };
    if furni.is_empty() && walls.is_empty() {
        return Err("There are no furni there.".into());
    }
    let asked: Vec<(i32, Asked)> = furni.iter().filter_map(|(id, furni)| Some((*id, Asked::of(&furni.class)?))).collect();
    let contracts = furni.iter().filter(|(_, furni)| is_contract(&furni.class)).count();
    let (mut labels, mut untold, mut hides) = (HashMap::new(), 0, false);
    for (id, _) in furni.iter().filter(|(_, furni)| is_label(&furni.class)) {
        match order.labels.of(*id) {
            Known::Written(label) if label.is_of_the_wired() && !order.may_read_wired => hides = true,
            Known::Written(label) => _ = labels.insert(*id, label),
            Known::Untold => untold += 1,
            Known::Blank => {}
        }
    }
    let skips_wired = (!asked.is_empty() || hides) && !order.may_read_wired;
    let (mut settings, mut unread, mut variables) = (Settings::default(), 0, Vec::new());
    if !asked.is_empty() && !skips_wired {
        (settings, unread) = read_settings(&hand, &asked).await?;
    }
    settings.labels = labels;
    if !settings.wired.is_empty() {
        hand.say("Reading the variables");
        let found = hand.ask_variables(VARIABLES_MS).await;
        variables = found.ok_or("Stopped: the hotel did not send the wired variables.")?;
    }
    let mut dress = HashMap::new();
    for some in furni.chunks(DRESS_AT_ONCE) {
        dress.extend(hand.look_at_dress(some.iter().map(|(id, _)| *id).collect()).await);
        hand.rest().await;
    }
    let mut preset = gather(&hand, &look, order.area, &dress, &settings, &variables).await;
    preset.walls = walls;
    let skips_walls = order.walls.is_some_and(|walls| !walls.are_known);
    Ok(Captured { preset, skips_wired, unread, contracts, untold, skips_walls, notes })
}

/// What hangs over the area, and how many sticky notes are left out.
async fn hanging(hand: &Hand, walls: &Walls, look: &RoomLook, order: &Capture) -> (Vec<Hung>, usize) {
    let area = order.area;
    let is_there = |id: i32, hook: Hook| match &order.only {
        Some(only) => only.contains(&FurniId { number: id, on_wall: true }),
        None => area.has(hook.tile()),
    };
    let mut there: Vec<_> = walls.iter().filter(|(id, hanging)| is_there(*id, hanging.hook)).collect();
    there.sort_by_key(|(id, hanging)| (hanging.hook.is_right, hanging.hook.depth, hanging.hook.along, hanging.hook.drop, *id));
    let base = look.lowest((area.x, area.y), (area.width, area.length)).unwrap_or_default();
    let wall_top = walls.top(look.highest_floor());
    let (corner, ground) = (Corner { tile: (area.x, area.y), base, wall_top }, Ground { look, wall_top });
    let (mut hung, mut notes) = (Vec::new(), 0);
    for some in there.chunks(DRESS_AT_ONCE) {
        let seen = hand.look_with(Wish::OnWall(some.iter().map(|(id, _)| *id).collect())).await.on_wall;
        for (id, hanging) in some {
            match seen.get(id) {
                Some((class, _)) if is_note(class) => notes += 1,
                Some((class, state)) if !class.is_empty() => {
                    hung.push(corner.hung(class, hanging.hook.under_the_top(ground), *state, &hanging.text));
                }
                _ => {}
            }
        }
        hand.rest().await;
    }
    (hung, notes)
}

/// What the hotel is asked about a furni.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Wired,
    /// It may have nothing to show.
    OldWired,
    Dialog,
}

impl Asked {
    fn of(class: &str) -> Option<Self> {
        if is_dialog(class) {
            return Some(Self::Dialog);
        }
        WiredKind::of(class).map(|_| if WiredKind::is_old(class) { Self::OldWired } else { Self::Wired })
    }
}

#[derive(Default)]
struct Settings {
    wired: HashMap<i32, WiredSettings>,
    dialogs: HashMap<i32, Vec<u8>>,
    labels: HashMap<i32, Label>,
}

/// The settings of the wired and of the windows, and how many of those that may be left out did not arrive.
async fn read_settings(hand: &Hand, asked: &[(i32, Asked)]) -> Result<(Settings, usize), String> {
    let (all, mut count) = (asked.len(), 0);
    let lacks = |heard: &Heard, id: &i32| !heard.wired.contains_key(id) && !heard.dialogs.contains_key(id);
    let missing = || hand.heard(|heard| asked.iter().filter(|(id, _)| lacks(heard, id)).copied().collect::<Vec<_>>());
    for _ in 0..ROUNDS {
        for (id, what) in missing() {
            count += 1;
            let done = all.min(count);
            hand.say(format!("Reading the wired: {done} of {all}"));
            hand.send(if what == Asked::Dialog { Order::OpenDialog(id) } else { Order::OpenWired(id) });
            hand.sleep(BETWEEN_WIRED_MS).await;
        }
        let is_all = hand.hear(LAST_WIRED_MS, |heard| (!asked.iter().any(|(id, _)| lacks(heard, id))).then_some(())).await;
        if is_all.is_some() {
            break;
        }
    }
    let (needed, others): (Vec<_>, Vec<_>) = missing().into_iter().partition(|(_, what)| *what == Asked::Wired);
    if !needed.is_empty() {
        let count = needed.len();
        return Err(format!("Stopped: the hotel did not show {count} of the {all} wired."));
    }
    let (wired, dialogs) = hand.heard(|heard| (std::mem::take(&mut heard.wired), std::mem::take(&mut heard.dialogs)));
    let wired = wired.into_iter().map(|(id, (_, settings))| (id, settings)).collect();
    Ok((Settings { wired, dialogs, labels: HashMap::new() }, others.len()))
}

/// What a wired remembers of its furni: `id,state,direction,x,y,altitude;…`, with an `N` for what it does not.
fn remembered(wired_id: i32, config: &str) -> Vec<Binding> {
    let one = |text: &str| {
        let parts: Vec<&str> = text.split(',').collect();
        let number = |index: usize| parts.get(index).filter(|part| **part != NOTHING)?.trim().parse::<i32>().ok();
        let location = number(3).zip(number(4)).map(|(x, y)| Spot { x, y });
        let state = parts.get(1).filter(|state| **state != NOTHING).map(|state| (*state).to_owned());
        Some(Binding { furni_id: number(0)?, wired_id, location, rotation: number(2), altitude: number(5), state })
    };
    config.split(';').filter_map(one).collect()
}

fn boxed(settings: &WiredSettings, wired_id: i32, numbers: &HashMap<i32, i32>) -> WiredBox {
    let numbered = |ids: &[i32]| ids.iter().filter_map(|id| numbers.get(id).copied()).collect();
    let mut wired = WiredBox {
        wired_id,
        options: settings.options.clone(),
        config: settings.config.clone(),
        items: numbered(&settings.items),
        second_items: numbered(&settings.second_items),
        furni_sources: settings.furni_sources.clone(),
        user_sources: settings.user_sources.clone(),
        variable_ids: settings.variable_ids.clone(),
        ..WiredBox::default()
    };
    match settings.extra {
        Extra::Delay(delay) => wired.delay = Some(delay),
        Extra::Quantifier(quantifier) => wired.quantifier = Some(quantifier),
        Extra::Selector { filter, inverse } => (wired.filter, wired.inverse) = (Some(filter), Some(inverse)),
        Extra::None => {}
    }
    wired
}

/// The hotel never says more than four decimals of a height.
fn exact(height: f64) -> f64 {
    (height * 10_000.0).round() / 10_000.0
}

async fn gather(hand: &Hand, look: &RoomLook, area: Area, dress: &HashMap<i32, Dress>, settings: &Settings, variables: &[Named]) -> Preset {
    let furni = inside(look, area);
    let base = look.lowest((area.x, area.y), (area.width, area.length)).unwrap_or_default();
    let numbers: HashMap<i32, i32> = furni.iter().zip(1..).map(|((id, _), number)| (*id, number)).collect();
    let custom = variables.iter().filter(|variable| variable.is_custom);
    let variables_map: BTreeMap<_, _> = custom.map(|variable| (variable.name.clone(), variable.id.clone())).collect();
    let mut preset = Preset { wired: Wireds { variables_map, ..Wireds::default() }, ..Preset::default() };
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (index, (id, furni)) in furni.iter().enumerate() {
        if index % GATHERED_AT_ONCE == GATHERED_AT_ONCE - 1 {
            hand.rest().await;
        }
        let (number, class) = (numbers[id], &*furni.class);
        let kind = WiredKind::of(class);
        let count = counts.entry(class).or_default();
        preset.furni.push(PresetFurni {
            id: number,
            name: format!("{class}[{count}]"),
            class_name: class.to_owned(),
            location: Location { x: furni.place.x - area.x, y: furni.place.y - area.y, z: exact(furni.z - f64::from(base)) },
            rotation: furni.place.direction,
            state: furni.state.filter(|_| kind.is_none()).map(|state| state.to_string()),
        });
        *count += 1;
        match dress.get(id).cloned() {
            Some(Dress::Background([image_url, offset_x, offset_y, offset_z])) => {
                preset.ads_backgrounds.push(AdsBackground { furni_id: number, image_url, offset_x, offset_y, offset_z });
            }
            Some(Dress::Colour(parts)) => {
                let [red, green, blue] = parts.map(|part| part.to_string());
                preset.recolorables.push(Recolorable { furni_id: number, red, green, blue });
            }
            None => {}
        }
        if let Some(settings) = settings.dialogs.get(id).cloned() {
            preset.dialogs.push(Dialog { furni_id: number, settings });
        }
        if let Some(label) = settings.labels.get(id).cloned() {
            preset.labels.push(Labelled { furni_id: number, label });
        }
        let (Some(kind), Some(settings)) = (kind, settings.wired.get(id)) else { continue };
        let mut wired = boxed(settings, number, &numbers);
        if kind == WiredKind::Variable {
            wired.variable_id = preset.wired.variables_map.get(&wired.config).cloned();
        }
        if REMEMBERS_FURNI.contains(&class) && !wired.config.is_empty() {
            for binding in remembered(number, &std::mem::take(&mut wired.config)) {
                let Some(&furni_id) = numbers.get(&binding.furni_id) else { continue };
                let location = binding.location.map(|spot| Spot { x: spot.x - area.x, y: spot.y - area.y });
                let altitude = binding.altitude.map(|height| height - base * 100);
                preset.bindings.push(Binding { furni_id, location, altitude, ..binding });
            }
        }
        if is_area(class) {
            preset.origin = Some(Spot { x: area.x, y: area.y });
        }
        preset.wired.of_mut(kind).push(wired);
    }
    preset
}
