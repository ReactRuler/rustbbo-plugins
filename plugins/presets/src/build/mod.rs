//! Building a preset in the room. The furni are dropped together on a free place, the wired are set up there, and then each furni
//! is moved to its place on a stacking tile, which gives it its height.

mod builder;
mod hanging;
mod moving;
mod placing;
mod stacking;
#[cfg(test)]
pub mod tests;
mod wiring;

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use self::builder::Builder;
use self::hanging::Hanger;
pub use self::stacking::CLASSES as STACKING_TILES;
use crate::format::Preset;
use crate::look::Kinds;
use crate::script::{Hand, Weight, Wish};
use crate::stock::{Part, Shelf, Source};
use crate::turning::{self, Facings, Turn};
use crate::walls::{Corner, Walls};

/// How long to wait after each thing, in thousandths of a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// Nothing when it depends on where the furni come from.
    pub placing: Option<u32>,
    pub moving: u32,
    pub wired: u32,
}

#[derive(Clone)]
pub struct Plan {
    pub preset: Rc<Preset>,
    pub kinds: Rc<Kinds>,
    pub shelf: Shelf,
    /// Whether the shelf begins empty, and each furni is looked for in the inventory when it is needed.
    pub asks_inventory: bool,
    pub source: Source,
    /// The tile where the preset begins.
    pub root: (i32, i32),
    /// Where the player wants the furni to be dropped.
    pub drop: Option<(i32, i32)>,
    pub skips_missing: bool,
    pub may_wire: bool,
    pub sets_wired: bool,
    /// The size of the stacking tile to use, or any.
    pub tile: Option<(i32, i32)>,
    pub pace: Pace,
    pub checks: u32,
    pub part: Part,
    pub turn: Turn,
    pub walls: Walls,
    /// The offers of the Builders Club that are known, by the class of their furni.
    pub offers: HashMap<String, i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub wanted: usize,
    pub placed: usize,
    pub wired: usize,
    pub unsaved: usize,
    pub misplaced: usize,
    /// Those that are on their tile, higher or lower than they should.
    pub uneven: usize,
    /// The blocks that the hotel does not give any more and were placed as the ones that can be painted.
    pub swapped: usize,
    /// The variables that the preset uses and the room does not have.
    pub lacks: BTreeSet<String>,
    pub skips_wired: bool,
    pub is_full: bool,
    pub is_refused: bool,
    /// Those that were placed. Only the player can set them up.
    pub contracts: usize,
    pub to_hang: usize,
    pub hung: usize,
    /// Those that cannot look to the side where the preset is turned.
    pub stiff: usize,
    pub lost_areas: usize,
}

impl Report {
    pub fn told(&self) -> Vec<String> {
        let mut told = Vec::new();
        if self.wanted > 0 || self.to_hang == 0 {
            told.push(format!("Preset built: {} of {} furni.", self.placed, self.wanted));
        }
        if self.to_hang > 0 {
            told.push(format!("Furni hung on the walls: {} of {}.", self.hung, self.to_hang));
        }
        if self.wired > 0 {
            told.push(format!("Wired set up: {} of {}.", self.wired - self.unsaved, self.wired));
        }
        if self.misplaced > 0 {
            told.push(format!("Furni that could not be moved to their place: {}.", self.misplaced));
        }
        if self.uneven > 0 {
            told.push(format!("Furni that are not at their height: {}.", self.uneven));
        }
        if self.stiff > 0 {
            told.push(format!("Furni that cannot be turned to that side: {}.", self.stiff));
        }
        if self.lost_areas > 0 {
            told.push(format!(
                "Wired with an area that is not turned: {}. Save the preset again in its room to turn them.",
                self.lost_areas
            ));
        }
        if self.swapped > 0 {
            told.push(format!("Blocks that the hotel does not give, replaced by the recolourable ones: {}.", self.swapped));
        }
        if self.is_full {
            told.push("The room is full: it does not take more furni.".into());
        } else if self.is_refused {
            told.push("The hotel refused many furni in a row, so the rest was not placed.".into());
        }
        if self.skips_wired {
            told.push("The wired are not set up: you may not change the wired of this room.".into());
        }
        if self.contracts > 0 {
            told.push(format!("Contracts to set up by hand: {}.", self.contracts));
        }
        if !self.lacks.is_empty() {
            let names = self.lacks.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            told.push(format!("These variables are not in the room, so the wired that use them do not work: {names}. Put them in the room and build the preset again."));
        }
        told
    }
}

/// The client knows where a furni can look once it has its pictures.
const PICTURES_MS: f64 = 4_000.0;
const LOOK_AGAIN_MS: f64 = 200.0;
const CLASSES_AT_ONCE: usize = 25;

async fn facings(hand: &Hand, preset: &Preset) -> Facings {
    let classes: BTreeSet<&str> = preset.furni.iter().map(|furni| furni.class_name.as_str()).collect();
    let mut unknown: Vec<String> = classes.into_iter().map(str::to_owned).collect();
    let (mut found, end) = (Facings::new(), hand.now() + PICTURES_MS);
    loop {
        for some in unknown.chunks(CLASSES_AT_ONCE) {
            let seen = hand.look_with(Wish::Facings(some.to_vec())).await.facings;
            found.extend(seen.into_iter().filter(|(_, directions)| !directions.is_empty()));
            hand.rest().await;
        }
        unknown.retain(|class| !found.contains_key(class));
        if unknown.is_empty() || hand.now() >= end {
            return found;
        }
        hand.sleep(LOOK_AGAIN_MS).await;
    }
}

pub async fn build(hand: Hand, mut plan: Plan) -> Result<Report, String> {
    let facings = if plan.turn == Turn::None { Facings::new() } else { facings(&hand, &plan.preset).await };
    let floor = hand.look_with(Wish::Floor).await;
    let mut turned = turning::preset((*plan.preset).clone(), &plan.kinds, &facings, plan.turn);
    turning::move_areas(&mut turned.preset, plan.root, (floor.width, floor.length));
    if !plan.part.has_walls() {
        turned.preset.walls.clear();
    }
    let (size, to_hang) = (turned.size, turned.preset.walls.len());
    let base = floor.lowest(plan.root, turned.preset.size()).unwrap_or_default();
    let corner = Corner { tile: plan.root, base, wall_top: plan.walls.top(floor.highest_floor()) };
    let has_floor = plan.part.has_floor() && !turned.preset.furni.is_empty();
    plan.preset = Rc::new(turned.preset);
    if !has_floor {
        let hung = Hanger::new(&hand, &plan, &floor, corner, size).hang_all().await;
        return Ok(Report { to_hang, hung, ..Report::default() });
    }
    let mut builder = Builder::prepare(hand.clone(), plan.clone()).await?;
    if to_hang > 0 {
        builder.counts.to_hang = to_hang;
        builder.counts.hung = Hanger::new(&hand, &plan, &floor, corner, size).hang_all().await;
        builder.promise_to_return_tiles();
    }
    (builder.counts.stiff, builder.counts.lost_areas) = (turned.stiff, turned.lost_areas);
    if turned.stiff > 0 {
        hand.note(Weight::Trouble, format!("{} furni cannot be turned to that side", turned.stiff));
    }
    builder.place_all().await?;
    builder.paint_all().await;
    builder.set_backgrounds().await;
    builder.set_up_wired().await;
    builder.move_all().await;
    Ok(builder.report())
}
