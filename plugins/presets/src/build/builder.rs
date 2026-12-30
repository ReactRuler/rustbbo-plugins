use std::collections::HashMap;
use std::rc::Rc;

use super::stacking::{self, StackTile, Yard};
use super::{Pace, Plan, Report};
use crate::dialogs::is_contract;
use crate::format::PresetFurni;
use crate::look::{Kind, Place, RoomFurni, RoomLook, turned};
use crate::script::{Hand, Order, Weight};

/// The hotel does not let these be on a stacking tile, so they go straight to their place, before the others.
const FIXED: [&str; 48] = [
    "bb_patch1",
    "bw_nt_water_2",
    "bw_water_1",
    "bw_water_2",
    "easter11_grasspatch",
    "easter_c20_rapids",
    "es_skating_ice",
    "es_tile",
    "fball_gate",
    "hblooza14_track",
    "hblooza14_track_crl",
    "hblooza14_track_crr",
    "hc_rllr",
    "hole",
    "hole1x1",
    "hole1x1test",
    "hole2",
    "hole3",
    "hole4",
    "hween10_pond",
    "hween12_track",
    "hween12_track_crl",
    "hween_c15_sdwater",
    "jungle_c16_watertile",
    "jungle_c16_watertrap",
    "pet_breeding_bear",
    "pet_breeding_cat",
    "pet_breeding_dog",
    "pet_breeding_pig",
    "pet_breeding_terrier",
    "queue_tile1*0",
    "queue_tile1*1",
    "queue_tile1*2",
    "queue_tile1*3",
    "queue_tile1*4",
    "queue_tile1*5",
    "queue_tile1*6",
    "queue_tile1*7",
    "queue_tile1*8",
    "queue_tile1*9",
    "room_info15_roller",
    "sf_roller",
    "snowb_slope",
    "sunsetcafe_c20_shallow",
    "thai_c21_crystalwater",
    "val11_floor",
    "val13_water",
    "val15_water",
];

pub fn is_stackable(class: &str) -> bool {
    !FIXED.contains(&class)
}

/// How many times the stacking tile is asked to go to a place, when it is checked.
const TILE_TRIES: usize = 3;
const TILE_MOVES_MS: f64 = 500.0;
const LOOK_AGAIN_MS: f64 = 60.0;

/// How many furni are gone through several times before a rest.
const PIECES_AT_ONCE: usize = 800;

pub struct Builder {
    pub hand: Hand,
    pub plan: Plan,
    pub look: RoomLook,
    pub tiles: Vec<StackTile>,
    pub yard: Yard,
    /// The lowest floor under the preset.
    pub base: i32,
    /// The furni of the room for each one of the preset.
    pub real: HashMap<i32, i32>,
    /// The states already asked for.
    pub states: HashMap<i32, i32>,
    pub counts: Report,
    pub refused: usize,
    /// How much longer than usual it waits, because the hotel asked for it.
    pub slower_ms: f64,
    /// The furni of the inventory that were asked for, with their class.
    pub sent: Vec<(String, i32)>,
    /// The classes that the hotel does not give, with the block to place and its colour.
    pub swaps: HashMap<String, (Rc<str>, [u8; 3])>,
    /// The colour that each painted furni of the preset has to have.
    pub colours: HashMap<i32, [u8; 3]>,
    /// Some furni did not go to their places, so it looks whether the stacking tile goes to its own.
    pub is_checking: bool,
}

impl Builder {
    pub async fn prepare(hand: Hand, plan: Plan) -> Result<Self, String> {
        let look = hand.look().await;
        let pieces = (look.furni.len() + plan.preset.furni.len()) / PIECES_AT_ONCE;
        hand.rest_after(pieces).await;
        let tiles = stacking::tiles(&look, &plan.kinds, plan.tile);
        let Some(main) = tiles.first() else {
            return Err(match plan.tile {
                Some((width, length)) => {
                    format!("There is no stacking tile of {width} x {length} in the room. Put one, or choose another size in the settings.")
                }
                None => "Put a stacking tile in the room first, 2 x 2 or larger is best.".into(),
            });
        };
        let (size, (x, y)) = (plan.preset.size(), plan.root);
        let base = look.lowest(plan.root, size).ok_or("There is no floor there.")?;
        let is_outside = |furni: &&PresetFurni| look.height(x + furni.location.x, y + furni.location.y).is_none();
        let outside = plan.preset.furni.iter().filter(is_outside).count();
        if outside > 0 && !plan.skips_missing {
            return Err(format!("The preset does not fit there: {outside} furni would be outside the floor."));
        }
        hand.rest_after(pieces).await;
        let pile = match plan.drop {
            Some(drop) => Some(stacking::pile_at(&look, main.size, drop).ok_or(
                "The stacking tile does not fit where the furni drop in this room: the floor is not level there. Choose another tile.",
            )?),
            None => None,
        };
        let yard = stacking::yard(&look, &plan.kinds, main.size, (plan.root, size), pile)
            .ok_or("There is no level floor in the room for the stacking tile.")?;
        hand.rest_after(pieces).await;
        let note = |text: String| hand.note(Weight::Line, text);
        note(format!("The room is {} x {} and has {} furni", look.width, look.length, look.furni.len()));
        note(format!("The preset takes {} x {} tiles from {x}, {y}. Its lowest floor is {base}", size.0, size.1));
        if outside > 0 {
            hand.note(Weight::Trouble, format!("{outside} furni would be outside the floor"));
        }
        for StackTile { id, size: (width, length), home, .. } in &tiles {
            note(format!("Stacking tile of {width} x {length} ({id}) at {}, {}", home.x, home.y));
        }
        let (x, y) = yard.pile;
        note(match plan.drop {
            Some(_) => format!("The furni drop at {x}, {y}, the tile that you chose"),
            None => format!("The furni drop at {x}, {y}, the first free floor"),
        });
        let Pace { placing, moving, wired } = plan.pace;
        let checks = plan.checks;
        note(match placing {
            Some(placing) => format!("Pauses: placing {placing} ms, moving {moving} ms, wired {wired} ms. Checks: {checks}"),
            None => format!("Pauses: placing automatic, moving {moving} ms, wired {wired} ms. Checks: {checks}"),
        });
        let counts = Report { wanted: plan.preset.furni.len(), ..Report::default() };
        let builder = Self {
            hand,
            plan,
            look,
            tiles,
            yard,
            base,
            real: HashMap::new(),
            states: HashMap::new(),
            counts,
            refused: 0,
            slower_ms: 0.0,
            sent: Vec::new(),
            swaps: HashMap::new(),
            colours: HashMap::new(),
            is_checking: false,
        };
        builder.promise_to_return_tiles();
        Ok(builder)
    }

    /// The stacking tiles go home although it is stopped.
    pub fn promise_to_return_tiles(&self) {
        self.hand.leave_with(self.tiles.iter().map(|tile| Order::Move { id: tile.id, place: tile.home }).collect());
    }

    pub fn report(&self) -> Report {
        let is_placed = |furni: &&PresetFurni| is_contract(&furni.class_name) && self.real.contains_key(&furni.id);
        let contracts = self.plan.preset.furni.iter().filter(is_placed).count();
        Report { placed: self.real.len(), contracts, ..self.counts.clone() }
    }

    pub fn note(&self, weight: Weight, text: impl Into<String>) {
        self.hand.note(weight, text);
    }

    pub fn kind(&self, class: &str) -> Option<&Kind> {
        self.plan.kinds.of(class)
    }

    pub fn name(&self, class: &str) -> String {
        self.kind(class).map_or(class, |kind| &kind.name).to_owned()
    }

    /// The name of a furni of the room with its number, to tell it from the others.
    pub fn title(&self, class: &str, id: i32) -> String {
        format!("{} ({id})", self.name(class))
    }

    pub fn target(&self, furni: &PresetFurni) -> Place {
        let (x, y) = self.plan.root;
        Place { x: x + furni.location.x, y: y + furni.location.y, direction: furni.rotation }
    }

    /// In hundredths of a tile.
    pub fn altitude(&self, z: f64) -> i32 {
        (z * 100.0).round() as i32 + self.base * 100
    }

    /// Looks again at the furni of the preset and at the stacking tiles.
    pub async fn refresh(&mut self) {
        self.look.furni = self.hand.look().await.furni;
    }

    pub async fn refresh_one(&mut self, id: i32) {
        self.look.furni.extend(self.hand.look_at(vec![id]).await);
    }

    pub fn seen(&self, id: i32) -> Option<&RoomFurni> {
        self.look.furni.get(&id)
    }

    pub async fn put(&self, id: i32, place: Place) {
        self.hand.send(Order::Move { id, place });
        self.hand.sleep(self.plan.pace.moving.into()).await;
    }

    pub async fn put_tile(&mut self, index: usize, place: Place) {
        if self.tiles[index].at == Some(place) {
            return;
        }
        let id = self.tiles[index].id;
        self.put(id, place).await;
        if self.is_checking && !self.follow_tile(id, place).await {
            let Place { x, y, .. } = place;
            self.note(Weight::Trouble, format!("The stacking tile does not go to {x}, {y}"));
        }
        (self.tiles[index].at, self.tiles[index].height) = (Some(place), None);
    }

    /// Whether the stacking tile is where it was asked to go. It is asked again when it is not.
    async fn follow_tile(&mut self, id: i32, place: Place) -> bool {
        for tried in 1..=TILE_TRIES {
            let end = self.hand.now() + TILE_MOVES_MS;
            loop {
                self.refresh_one(id).await;
                if self.seen(id).is_some_and(|tile| (tile.place.x, tile.place.y) == (place.x, place.y)) {
                    return true;
                }
                if self.hand.now() >= end {
                    break;
                }
                self.hand.sleep(LOOK_AGAIN_MS).await;
            }
            if tried < TILE_TRIES {
                self.put(id, place).await;
            }
        }
        false
    }

    /// Moves a furni with a stacking tile under it, which has the height first when there is one.
    pub async fn put_stacked(&mut self, id: i32, place: Place, altitude: Option<i32>) {
        let size = self.seen(id).map_or((1, 1), |furni| turned(self.plan.kinds.size(&furni.class), place.direction));
        if let Some((index, at)) = stacking::under(&self.look, &self.tiles, (place.x, place.y), size) {
            self.put_tile(index, at).await;
            if let Some(centimeters) = altitude.filter(|height| self.tiles[index].height != Some(*height)) {
                self.hand.send(Order::Raise { id: self.tiles[index].id, centimeters });
                self.tiles[index].height = Some(centimeters);
                self.hand.sleep(self.plan.pace.moving.into()).await;
            }
        }
        self.put(id, place).await;
    }

    /// What was asked for may not have happened, so it is asked for again.
    pub fn forget_orders(&mut self) {
        for tile in &mut self.tiles {
            (tile.at, tile.height) = (None, None);
        }
        self.states.clear();
    }

    pub async fn return_tiles(&mut self) {
        for index in 0..self.tiles.len() {
            self.put(self.tiles[index].id, self.tiles[index].home).await;
        }
        self.hand.leave_with(Vec::new());
    }
}
