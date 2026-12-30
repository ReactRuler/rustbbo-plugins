//! Choosing a place in the room with the pointer.

use std::collections::BTreeSet;
use std::rc::Rc;

use plugins::prelude::*;

use crate::area::Area;
use crate::format::Location;
use crate::hangings::Hangings;
use crate::look::{Kinds, RoomLook, direction_of};
use crate::pack::{Model, Piece};
use crate::walls::{Corner, Hung, usual_hooks};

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
    /// Which furni to save with this name.
    Furni(String),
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
    walls: Vec<Hung>,
    /// How many times it is turned to the right, and the size it had before.
    turned: (i32, (i32, i32)),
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
        Self { size: model.size(), shapes: highest.iter().take(MOST_GHOSTS).map(shape).collect(), ..Self::default() }
    }

    /// With what goes on the walls, as it is before it is turned.
    pub fn with_walls(mut self, walls: &[Hung], quarters: i32, size: (i32, i32)) -> Self {
        (self.walls, self.turned) = (walls.to_vec(), (quarters, size));
        self
    }
}

pub struct Picking {
    pub goal: Goal,
    outline: Outline,
    first: Option<(i32, i32)>,
    tile: Option<(i32, i32)>,
    ghosts: Vec<GhostId>,
    hangings: Hangings,
    wall_top: f64,
    /// Which ghost moves next, and how many are not where the pointer is.
    turn: usize,
    behind: usize,
    outside: usize,
    floor: RoomLook,
    /// The furni that are chosen one by one.
    chosen: BTreeSet<FurniId>,
}

impl Picking {
    pub fn new(goal: Goal, outline: Outline, floor: RoomLook, wall_top: f64) -> Self {
        let (ghosts, hangings) = (Vec::new(), Hangings::default());
        Self {
            goal,
            outline,
            first: None,
            tile: None,
            ghosts,
            hangings,
            wall_top,
            turn: 0,
            behind: 0,
            outside: 0,
            floor,
            chosen: BTreeSet::new(),
        }
    }

    pub fn follow(&mut self, tile: Option<Tile>) {
        let tile = tile.map(|tile| (tile.x, tile.y));
        if tile.is_some() && tile != self.tile {
            self.tile = tile;
            self.behind = self.outline.shapes.len();
            self.count_outside();
            self.show_hangings();
        }
        self.show_ghosts();
    }

    /// Those of a wall that is not there are hung by hand later.
    fn show_hangings(&mut self) {
        let Some(tile) = self.tile.filter(|_| self.goal == Goal::Root) else { return };
        let (quarters, size) = self.outline.turned;
        let corner = Corner { tile, base: self.floor.lowest(tile, self.outline.size).unwrap_or_default(), wall_top: self.wall_top };
        let mut all = Vec::new();
        for is_right in [false, true] {
            let group: Vec<&Hung> = self.outline.walls.iter().filter(|hung| hung.is_right == is_right).collect();
            let hooks = usual_hooks(&group, corner, quarters, size, |x, y| self.floor.height(x, y));
            all.extend(group.into_iter().cloned().zip(hooks.into_iter().flatten()));
        }
        self.hangings.show(all, self.wall_top);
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

    /// Shows another one in the same place, because it was turned.
    pub fn change(&mut self, outline: Outline) {
        self.clear();
        self.ghosts.clear();
        (self.turn, self.behind, self.outside) = (0, outline.shapes.len(), 0);
        self.outline = outline;
        self.count_outside();
        self.show_hangings();
        self.show_ghosts();
    }

    /// Whether they are clicked one by one.
    pub fn is_of_furni(&self) -> bool {
        matches!(self.goal, Goal::Furni(_))
    }

    pub fn chosen(&self) -> &BTreeSet<FurniId> {
        &self.chosen
    }

    /// Takes these, or leaves them out when all of them were taken already.
    pub fn choose(&mut self, some: &[FurniId]) {
        let is_out = some.iter().all(|id| self.chosen.contains(id));
        for id in some {
            if is_out {
                self.chosen.remove(id);
                Things::OneFurni(*id).clean();
            } else if self.chosen.insert(*id) {
                Things::OneFurni(*id).paint(&Paint::new().outline(FITS).tint(FITS));
            }
        }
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
        if self.is_of_furni() {
            return None;
        }
        let (x, y) = self.tile?;
        Some(match (&self.goal, self.first) {
            (Goal::Root, _) => Area { x, y, width: self.outline.size.0, length: self.outline.size.1 },
            (_, first) => Area::between(first.unwrap_or((x, y)), (x, y)),
        })
    }

    /// What the player has to do now.
    pub fn help(&self) -> String {
        let help = match (&self.goal, self.first) {
            (Goal::Root, _) => {
                "Click the tile where the preset begins. Turn it with the button or with the wheel here, or with Ctrl and the wheel over the room."
            }
            (Goal::Drop, _) => "Click the tile where the furni of a preset drop in this room.",
            (Goal::Corners(_), None) => "Click a corner of the area.",
            (Goal::Corners(_), Some(_)) => "Now click the opposite corner.",
            (Goal::Furni(_), _) => {
                "Click the furni to save, one by one, and again to leave one out. With Shift it is all that is on its tile."
            }
        };
        let mut help = Hotel.translate(help);
        if self.is_of_furni() {
            help += " ";
            help += &Hotel.translate(format!("{} chosen.", self.chosen.len()));
        }
        if self.outside > 0 {
            help += " ";
            help += &Hotel.translate(format!("Here {} furni would be outside the floor.", self.outside));
        }
        help
    }

    pub fn draw(&self, over: &mut Overlay) {
        self.hangings.draw(over);
        let Some(area) = self.area() else { return };
        let is_small = area.width * area.length <= MOST_PAINTED;
        let is_edge = |(x, y): &(i32, i32)| *x == area.x || *y == area.y || *x == area.x + area.width - 1 || *y == area.y + area.length - 1;
        let tiles = area.tiles().filter(|(x, y)| self.floor.height(*x, *y).is_some());
        for tile in tiles.filter(|tile| is_small || is_edge(tile)).take(MOST_PAINTED as usize) {
            over.tile(tile).paint(FITS).opacity(45);
        }
    }

    pub fn clear(&mut self) {
        std::mem::take(&mut self.chosen).into_iter().for_each(|id| Things::OneFurni(id).clean());
        self.hangings.clear();
        if !self.ghosts.is_empty() {
            Scenery.remove_ghosts();
        }
    }
}
