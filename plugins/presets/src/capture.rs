//! Saving what there is in an area of the room as a preset.

use std::collections::{BTreeMap, HashMap};

use crate::area::Area;
use crate::format::{AdsBackground, Binding, Location, Preset, PresetFurni, Recolorable, Spot, WiredBox, Wireds};
use crate::look::{Dress, RoomFurni, RoomLook};
use crate::script::{Hand, Order};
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Captured {
    pub preset: Preset,
    pub skips_wired: bool,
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
    let look = hand.look().await;
    let furni = inside(&look, order.area);
    if furni.is_empty() {
        return Err("There are no furni there.".into());
    }
    let wired: Vec<i32> = furni.iter().filter(|(_, furni)| WiredKind::of(&furni.class).is_some()).map(|(id, _)| *id).collect();
    let skips_wired = !wired.is_empty() && !order.may_read_wired;
    let (mut settings, mut variables) = (HashMap::new(), Vec::new());
    if !wired.is_empty() && !skips_wired {
        settings = read_wired(&hand, &wired).await?;
        hand.say("Reading the variables");
        let found = hand.ask_variables(VARIABLES_MS).await;
        variables = found.ok_or("Stopped: the hotel did not send the wired variables.")?;
    }
    let mut dress = HashMap::new();
    for some in furni.chunks(DRESS_AT_ONCE) {
        dress.extend(hand.look_at_dress(some.iter().map(|(id, _)| *id).collect()).await);
        hand.rest().await;
    }
    let preset = gather(&hand, &look, order.area, &dress, &settings, &variables).await;
    Ok(Captured { preset, skips_wired })
}

type Settings = HashMap<i32, WiredSettings>;

async fn read_wired(hand: &Hand, wired: &[i32]) -> Result<Settings, String> {
    let (all, mut asked) = (wired.len(), 0);
    let missing = || hand.heard(|heard| wired.iter().filter(|id| !heard.wired.contains_key(id)).copied().collect::<Vec<_>>());
    for _ in 0..ROUNDS {
        for id in missing() {
            asked += 1;
            let done = all.min(asked);
            hand.say(format!("Reading the wired: {done} of {all}"));
            hand.send(Order::OpenWired(id));
            hand.sleep(BETWEEN_WIRED_MS).await;
        }
        let is_all = hand.hear(LAST_WIRED_MS, |heard| wired.iter().all(|id| heard.wired.contains_key(id)).then_some(())).await;
        if is_all.is_some() {
            break;
        }
    }
    let count = missing().len();
    if count > 0 {
        return Err(format!("Stopped: the hotel did not show {count} of the {all} wired."));
    }
    let heard = hand.heard(|heard| std::mem::take(&mut heard.wired));
    Ok(heard.into_iter().map(|(id, (_, settings))| (id, settings)).collect())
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
        let (Some(kind), Some(settings)) = (kind, settings.get(id)) else { continue };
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
        preset.wired.of_mut(kind).push(wired);
    }
    preset
}
