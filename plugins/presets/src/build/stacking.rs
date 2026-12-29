use std::collections::HashSet;

use crate::look::{Kinds, Place, RoomLook, turned};

/// The stacking tiles, with the most useful one first.
pub const CLASSES: [&str; 6] =
    ["tile_stackmagic2", "tile_stackmagic4x4", "tile_stackmagic6x6", "tile_stackmagic8x8", "tile_stackmagic", "tile_stackmagic1"];
const WIRED: [&str; 3] = ["wf_cnd_", "wf_trg_", "wf_act_"];

/// A stacking tile of the room, with where it was and what was last asked of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackTile {
    pub id: i32,
    pub size: (i32, i32),
    pub home: Place,
    pub at: Option<Place>,
    pub height: Option<i32>,
}

pub fn tiles(look: &RoomLook, kinds: &Kinds, wanted: Option<(i32, i32)>) -> Vec<StackTile> {
    let is_wanted = |(width, length): (i32, i32)| wanted.is_none_or(|wanted| wanted == (width.min(length), width.max(length)));
    let first = |class: &&str| {
        let kind = kinds.of(class).filter(|kind| is_wanted(kind.size))?;
        let (&id, furni) = look.furni.iter().filter(|(_, furni)| furni.class == kind.class).min_by_key(|(id, _)| **id)?;
        Some(StackTile { id, size: kind.size, home: furni.place, at: None, height: None })
    };
    CLASSES.iter().filter_map(first).collect()
}

fn covers(at: Place, tile: (i32, i32), (x, y): (i32, i32), (width, length): (i32, i32)) -> bool {
    let tile = turned(tile, at.direction);
    at.x <= x && at.y <= y && x + width <= at.x + tile.0 && y + length <= at.y + tile.1
}

fn nearest(look: &RoomLook, tile: (i32, i32), (x, y): (i32, i32), wanted: (i32, i32)) -> Option<Place> {
    let directions: &[i32] = if tile.0 == tile.1 { &[0] } else { &[0, 2] };
    let places = directions.iter().flat_map(|&direction| {
        let size = turned(tile, direction);
        let shifts = (0..=size.0 - wanted.0).flat_map(move |dx| (0..=size.1 - wanted.1).map(move |dy| (dx, dy)));
        shifts
            .filter(move |(dx, dy)| look.is_level((x - dx, y - dy), size))
            .map(move |(dx, dy)| (dx * dx + dy * dy, Place { x: x - dx, y: y - dy, direction }))
    });
    places.min_by_key(|(distance, _)| *distance).map(|(_, place)| place)
}

/// The stacking tile to use for a furni, and where it has to be: the largest one that is already there, or that fits.
pub fn under(look: &RoomLook, tiles: &[StackTile], target: (i32, i32), size: (i32, i32)) -> Option<(usize, Place)> {
    let mut largest: Vec<usize> = (0..tiles.len()).collect();
    largest.sort_by_key(|&index| std::cmp::Reverse(tiles[index].size.0 * tiles[index].size.1));
    [size, (1, 1)].into_iter().find_map(|wanted| {
        largest.iter().find_map(|&index| {
            let tile = &tiles[index];
            let stays = tile.at.filter(|at| covers(*at, tile.size, target, wanted));
            Some((index, stays.or_else(|| nearest(look, tile.size, target, wanted))?))
        })
    })
}

/// Where the furni wait until they go to their places.
pub struct Yard {
    pub pile: (i32, i32),
    /// The triggers go apart from the rest: together they would already work.
    pub triggers: (i32, i32),
    /// Where a furni is used until it has its state.
    pub aside: (i32, i32),
}

pub fn pile_at(look: &RoomLook, tile: (i32, i32), (x, y): (i32, i32)) -> Option<(i32, i32)> {
    let shifts = (0..tile.0).flat_map(|dx| (0..tile.1).map(move |dy| (dx, dy)));
    let level = shifts.filter(|(dx, dy)| look.is_level((x - dx, y - dy), tile));
    level.min_by_key(|(dx, dy)| dx * dx + dy * dy).map(|(dx, dy)| (x - dx, y - dy))
}

type Area = ((i32, i32), (i32, i32));

pub fn yard(look: &RoomLook, kinds: &Kinds, tile: (i32, i32), (root, size): Area, chosen: Option<(i32, i32)>) -> Option<Yard> {
    let covered = look.covered(kinds);
    let wired: HashSet<_> = look
        .furni
        .values()
        .filter(|furni| WIRED.iter().any(|prefix| furni.class.starts_with(prefix)))
        .map(|furni| (furni.place.x, furni.place.y))
        .collect();
    let corners = || (0..look.width).flat_map(|x| (0..look.length).map(move |y| (x, y)));
    let is_inside = |(x, y): (i32, i32)| (root.0..root.0 + size.0).contains(&x) && (root.1..root.1 + size.1).contains(&y);
    let each = |(x, y): (i32, i32), (width, length): (i32, i32)| (x..x + width).flat_map(move |x| (y..y + length).map(move |y| (x, y)));
    let is_free = |at, size| look.is_level(at, size) && each(at, size).all(|tile| !covered.contains(&tile));
    let is_quiet = |at| look.is_level(at, tile) && each(at, (2, 1)).all(|at| !wired.contains(&at));
    let outside = |at, size| each(at, size).all(|tile| !is_inside(tile));
    let pile = chosen
        .or_else(|| corners().find(|&at| is_free(at, tile) && outside(at, tile)))
        .or_else(|| corners().find(|&at| is_free(at, tile)))
        .or_else(|| corners().find(|&at| is_quiet(at)))?;
    let triggers = if tile.0 > 1 { (pile.0 + 1, pile.1) } else { pile };
    let is_apart = |at: &(i32, i32)| each(*at, (2, 2)).all(|at| each(pile, tile).all(|pile| pile != at));
    let aside = corners().filter(is_apart).find(|&at| is_free(at, (2, 2)) && outside(at, (2, 2))).unwrap_or(pile);
    Some(Yard { pile, triggers, aside })
}
