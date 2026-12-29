//! Choosing a place in the room with the pointer.

use std::rc::Rc;

use plugins::prelude::*;

use crate::area::Area;
use crate::format::Location;
use crate::look::{Kinds, RoomLook, direction_of};
use crate::pack::{Model, Piece};

/// The marks over the room are 500 at most.
const MOST_PAINTED: i32 = 400;
/// More would be too slow to move with the pointer.
const MOST_GHOSTS: usize = 1_000;
/// How many are moved each time that the pointer is looked at.
const GHOSTS_AT_ONCE: usize = 60;
const SOLID: u8 = 65;
const FITS: Color = Color::of(0x4c_9a_ff);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// Where the preset begins.
    Root,
    /// Where the furni are dropped in this room.
    Drop,
    /// The area to save with this name.
    Corners(String),
}

pub struct Shape {
    class: Rc<str>,
    at: Location,
    direction: Direction,
    state: i32,
}

#[derive(Default)]
pub struct Outline {
    pub size: (i32, i32),
    shapes: Vec<Shape>,
}

impl Outline {
    /// The highest furni of the preset hide the others, so they go first.
    pub fn of(model: &Model, kinds: &Kinds) -> Self {
        let is_known: Vec<bool> = model.classes.iter().map(|(class, _)| kinds.of(class).is_some()).collect();
        let mut highest: Vec<&Piece> = model.furni.iter().filter(|furni| is_known[furni.class]).collect();
        highest.sort_by_cached_key(|piece| -(piece.at.z * 10_000.0) as i64);
        let shape = |furni: &&Piece| Shape {
            class: model.classes[furni.class].0.clone(),
            at: furni.at,
            direction: direction_of(furni.rotation),
            state: furni.state,
        };
        Self { size: model.size(), shapes: highest.iter().take(MOST_GHOSTS).map(shape).collect() }
    }
}

pub struct Picking {
    pub goal: Goal,
    outline: Outline,
    first: Option<(i32, i32)>,
    tile: Option<(i32, i32)>,
    ghosts: Vec<GhostId>,
    /// Which ghost moves next, and how many are not where the pointer is.
    turn: usize,
    behind: usize,
    outside: usize,
    floor: RoomLook,
}

impl Picking {
    pub fn new(goal: Goal, outline: Outline, floor: RoomLook) -> Self {
        Self { goal, outline, first: None, tile: None, ghosts: Vec::new(), turn: 0, behind: 0, outside: 0, floor }
    }

    pub fn follow(&mut self, tile: Option<Tile>) {
        let tile = tile.map(|tile| (tile.x, tile.y));
        if tile.is_some() && tile != self.tile {
            self.tile = tile;
            self.behind = self.outline.shapes.len();
            self.count_outside();
        }
        self.show_ghosts();
    }

    fn show_ghosts(&mut self) {
        let Some((x, y)) = self.tile.filter(|_| self.goal == Goal::Root && self.behind > 0) else { return };
        let Some(base) = self.floor.lowest((x, y), self.outline.size) else { return };
        let ghost = |shape: &Shape| {
            let ghost = Ghost::new(&shape.class, (x + shape.at.x, y + shape.at.y)).direction(shape.direction);
            ghost.state(shape.state).height(base as f32 + shape.at.z as f32).opacity(SOLID)
        };
        let some = self.behind.min(GHOSTS_AT_ONCE);
        for _ in 0..some {
            let ghost = ghost(&self.outline.shapes[self.turn]);
            match self.ghosts.get(self.turn) {
                Some(id) => id.change(&ghost),
                None => self.ghosts.push(ghost.show()),
            }
            self.turn = (self.turn + 1) % self.outline.shapes.len();
        }
        self.behind -= some;
    }

    fn count_outside(&mut self) {
        let Some((x, y)) = self.tile.filter(|_| self.goal == Goal::Root) else { return };
        let is_outside = |shape: &&Shape| self.floor.height(x + shape.at.x, y + shape.at.y).is_none();
        self.outside = self.outline.shapes.iter().filter(is_outside).count();
    }

    /// The area that was chosen, when this click ends it.
    pub fn click(&mut self, tile: Tile) -> Option<Area> {
        let tile = (tile.x, tile.y);
        if matches!(self.goal, Goal::Corners(_)) && self.first.is_none() {
            (self.first, self.tile) = (Some(tile), Some(tile));
            return None;
        }
        Some(Area::between(self.first.unwrap_or(tile), tile))
    }

    fn area(&self) -> Option<Area> {
        let (x, y) = self.tile?;
        Some(match (&self.goal, self.first) {
            (Goal::Root, _) => Area { x, y, width: self.outline.size.0, length: self.outline.size.1 },
            (_, first) => Area::between(first.unwrap_or((x, y)), (x, y)),
        })
    }

    /// What the player has to do now.
    pub fn help(&self) -> String {
        let help = match (&self.goal, self.first) {
            (Goal::Root, _) => "Click the tile where the preset begins.",
            (Goal::Drop, _) => "Click the tile where the furni of a preset drop in this room.",
            (Goal::Corners(_), None) => "Click a corner of the area.",
            (Goal::Corners(_), Some(_)) => "Now click the opposite corner.",
        };
        let mut help = Hotel.translate(help);
        if self.outside > 0 {
            help += " ";
            help += &Hotel.translate(format!("Here {} furni would be outside the floor.", self.outside));
        }
        help
    }

    pub fn draw(&self, over: &mut Overlay) {
        let Some(area) = self.area() else { return };
        let is_small = area.width * area.length <= MOST_PAINTED;
        let is_edge = |(x, y): &(i32, i32)| *x == area.x || *y == area.y || *x == area.x + area.width - 1 || *y == area.y + area.length - 1;
        let tiles = area.tiles().filter(|(x, y)| self.floor.height(*x, *y).is_some());
        for tile in tiles.filter(|tile| is_small || is_edge(tile)).take(MOST_PAINTED as usize) {
            over.tile(tile).paint(FITS).opacity(45);
        }
    }

    pub fn clear(&self) {
        if !self.ghosts.is_empty() {
            Scenery.remove_ghosts();
        }
    }
}
