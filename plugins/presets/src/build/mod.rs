//! Building a preset in the room. The furni are dropped together on a free place, the wired are set up there, and then each furni
//! is moved to its place on a stacking tile, which gives it its height.

mod builder;
mod moving;
mod placing;
mod stacking;
#[cfg(test)]
pub mod tests;
mod wiring;

use std::collections::BTreeSet;
use std::rc::Rc;

use self::builder::Builder;
pub use self::stacking::CLASSES as STACKING_TILES;
use crate::format::Preset;
use crate::look::Kinds;
use crate::script::Hand;
use crate::stock::{Shelf, Source};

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
}

impl Report {
    pub fn told(&self) -> Vec<String> {
        let mut told = vec![format!("Preset built: {} of {} furni.", self.placed, self.wanted)];
        if self.wired > 0 {
            told.push(format!("Wired set up: {} of {}.", self.wired - self.unsaved, self.wired));
        }
        if self.misplaced > 0 {
            told.push(format!("Furni that could not be moved to their place: {}.", self.misplaced));
        }
        if self.uneven > 0 {
            told.push(format!("Furni that are not at their height: {}.", self.uneven));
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
        if !self.lacks.is_empty() {
            let names = self.lacks.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            told.push(format!("These variables are not in the room, so the wired that use them do not work: {names}. Put them in the room and build the preset again."));
        }
        told
    }
}

pub async fn build(hand: Hand, plan: Plan) -> Result<Report, String> {
    let mut builder = Builder::prepare(hand, plan).await?;
    builder.place_all().await?;
    builder.paint_all().await;
    builder.set_backgrounds().await;
    builder.set_up_wired().await;
    builder.move_all().await;
    Ok(builder.report())
}
