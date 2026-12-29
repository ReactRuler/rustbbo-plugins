//! A preset as it would be in the room: with the pictures of its furni, or made of blocks from far away, because the client
//! draws neither smaller pictures nor many of them.

use std::rc::Rc;

use plugins::prelude::*;
use plugins::ui::CanvasPart;

use crate::look::{Kinds, direction_of, turned};
use crate::pack::{Model, Piece};
use crate::script::Hand;
use crate::waiting::draw_waiting;

/// All the canvases of a window have 500 pictures of furni together.
const MOST_PICTURES: usize = 490;
const MOST_PIXELS: u32 = 4;
/// From this size on, coming closer shows the pictures.
const NEARLY_WHOLE: f64 = 0.7;
/// Of many furni, only those around what is seen have pictures. They are chosen again when it moves this far.
const STEP: i32 = 96;
/// But not before this, because it is much work.
const CHOSEN_AGAIN: Duration = Duration::from_millis(700);
/// Half of the size of the largest picture.
const AROUND: (i32, i32) = (65, 55);
/// All the canvases of a window have 50,000 points together, and a block takes twelve.
const MOST_BLOCKS: usize = 1_800;
const AT_ONCE: usize = 100;
/// How many blocks a layer has. Each time that it is drawn, a few more layers appear.
const IN_A_LAYER: usize = 60;
const LAYERS_AT_ONCE: usize = 1;
/// To find the place of many blocks is much work, and it waits until the work of reading them is over.
const BEFORE_PLACING: Duration = Duration::from_millis(1_500);
/// The first one waits until the rest of the window has been drawn, which is much work too.
const FIRST_LAYER: Duration = Duration::from_secs(1);
/// And the next ones this long after the last, because the window is drawn many times while the pointer moves.
const NEXT_LAYER: Duration = Duration::from_millis(200);
/// How many kinds of furni the client is asked about before a rest.
const KINDS_AT_ONCE: usize = 20;
const HIDDEN_AT_ONCE: usize = 300;
const MARGIN: f64 = 8.0;
const CLOSEST: f64 = 24.0;
const ZOOM_STEP: f64 = 1.25;
/// Half of a tile, in the pixels of the room.
const HALF: (f64, f64) = (32.0, 16.0);
const TALL: f64 = 32.0;
/// To put heights in order as whole numbers, which is much faster.
const PARTS: f64 = 10_000.0;
/// Furni that are closer than this are at the same height.
const SAME: f64 = 0.05;
const LOWEST_TOP: f64 = 0.15;
const HIGHEST_TOP: f64 = 4.0;
/// What is lower than this lies on the floor, such as a rug, and others stand on it.
const FLAT: f64 = 0.15;
/// How high something is when nothing is on it.
const USUAL_TOP: f64 = 0.6;

pub struct Block {
    corner: (f64, f64, f64),
    size: (f64, f64, f64),
    color: Color,
    picture: Option<Picture>,
    /// Whether it lies on the floor of the room.
    is_floor: bool,
    /// Whether others are in front of all of it.
    is_hidden: bool,
    /// Whether it is one of those that are seen from far away.
    is_far_seen: bool,
}

struct Picture {
    class: Rc<str>,
    look: FurniLook,
    /// Its middle, in the pixels of the room.
    middle: (f64, f64),
}

/// What is drawn: from far away, everything with its picture, or what is around a place.
#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Far(f64),
    Whole,
    Around(Point, u32),
}

/// Left, top, right and bottom.
type Bounds = [f64; 4];

#[derive(Default)]
pub struct Preview {
    /// Which preset it is, for the client to know when it is another one.
    number: u32,
    blocks: Vec<Block>,
    bounds: Option<Bounds>,
    zoom: f64,
    /// With the pictures of the furni, which only have one size: how many pixels each one of theirs takes. Nothing with blocks.
    pixels: u32,
    sight: Sight,
    /// When it was read.
    shown: Duration,
    is_placed: bool,
    scene: Option<Scene>,
    /// When what is in the scene was chosen.
    chosen: Duration,
    placed: Duration,
    grown: Duration,
    /// Which blocks are in the scene, from behind to the front, and whether they have their picture.
    cast: Vec<(usize, bool)>,
    /// How many layers of the scene there are already.
    layers: usize,
}

fn seen(x: f64, y: f64, z: f64) -> (f64, f64) {
    ((x - y) * HALF.0, (x + y) * HALF.1 - z * TALL)
}

fn color_of(class: &str) -> Color {
    let hash = class.bytes().fold(7_u32, |hash, byte| hash.wrapping_mul(31).wrapping_add(byte.into()));
    let part = |shift: u32| 95 + ((hash >> shift) % 128) as u8;
    Color::rgb(part(3), part(11), part(19))
}

fn darker(color: Color, percent: u32) -> Color {
    let [_, red, green, blue] = color.number().to_be_bytes();
    let part = |side: u8| (u32::from(side) * percent / 100) as u8;
    Color::rgb(part(red), part(green), part(blue))
}

/// The blocks of a preset, from the ones behind to the ones in front.
pub async fn blocks(hand: &Hand, model: &Model, kinds: &Kinds) -> Vec<Block> {
    let look = |(class, _): &(Rc<str>, usize)| (kinds.size(class), color_of(class));
    let looks: Vec<((i32, i32), Color)> = model.classes.iter().map(look).collect();
    hand.rest_after(model.furni.len() / AT_ONCE / 4).await;
    let mut furni: Vec<&Piece> = model.furni.iter().collect();
    furni.sort_by_cached_key(|piece| (piece.at.x, piece.at.y, (piece.at.z * PARTS) as i64));
    // Putting many in order costs less than going through them, and cannot be left halfway.
    let whole = furni.len() / AT_ONCE / 2;
    if whole > 0 {
        hand.rest_after(whole).await;
    }
    let (mut heights, mut are_flat) = (Vec::with_capacity(model.classes.len()), Vec::with_capacity(model.classes.len()));
    for (index, (class, _)) in model.classes.iter().enumerate() {
        if index % KINDS_AT_ONCE == KINDS_AT_ONCE - 1 {
            hand.rest().await;
        }
        let height = Furniture.shape(class).map(|shape| f64::from(shape.height));
        are_flat.push(height.is_some_and(|height| height < FLAT));
        heights.push(height.unwrap_or_default());
    }
    // Of several furni in the same place only one is seen, but what lies on the floor has others on it.
    furni.dedup_by(|a, b| {
        let is_same_place = (a.at.x, a.at.y) == (b.at.x, b.at.y) && (a.at.z - b.at.z).abs() < SAME;
        is_same_place && (a.class == b.class || !are_flat[a.class] && !are_flat[b.class])
    });
    let mut blocks = Vec::with_capacity(furni.len());
    for (index, Piece { class, at, rotation, state }) in furni.iter().enumerate() {
        if index % AT_ONCE == AT_ONCE - 1 {
            hand.rest().await;
        }
        let above = furni[index + 1..].iter().take_while(|other| (other.at.x, other.at.y) == (at.x, at.y));
        let next = above.map(|other| other.at.z - at.z).find(|height| *height > LOWEST_TOP);
        let top = next.unwrap_or(USUAL_TOP).min(HIGHEST_TOP);
        let (size, color) = looks[*class];
        let (width, length) = turned(size, *rotation);
        // The client puts the middle of the picture where it is told, and that is the middle of the furni.
        let half = |side: i32| f64::from(side) / 2.0;
        let middle = seen(f64::from(at.x) + half(width), f64::from(at.y) + half(length), at.z + heights[*class] / 2.0);
        let look = FurniLook { direction: Some(direction_of(*rotation)), state: Some(*state), color: None };
        blocks.push(Block {
            corner: (at.x.into(), at.y.into(), at.z),
            size: (width.into(), length.into(), top),
            color,
            picture: Some(Picture { class: model.classes[*class].0.clone(), look, middle }),
            is_floor: are_flat[*class] && at.z < FLAT,
            is_hidden: false,
            is_far_seen: true,
        });
    }
    if blocks.len() > MOST_PICTURES {
        let places: Vec<(i32, i32)> = furni.iter().map(|piece| (piece.at.x, piece.at.y)).collect();
        hide(hand, &mut blocks, &places).await;
        hand.rest_after(whole).await;
    }
    if blocks.len() > MOST_BLOCKS {
        // What is above hides what is under it.
        blocks.sort_by_cached_key(|block| -(block.corner.2 * PARTS) as i64);
        blocks[MOST_BLOCKS..].iter_mut().for_each(|block| block.is_far_seen = false);
        hand.rest_after(whole).await;
    }
    let depth = |block: &Block| {
        let ((x, y, z), (width, length, _)) = (block.corner, block.size);
        // What lies on the floor is behind everything on its tiles, also on the ones at the back.
        if block.is_floor { x + y + 0.5 } else { x + y + (width + length) / 2.0 + z / 1_000.0 }
    };
    blocks.sort_by_cached_key(|block| (depth(block) * PARTS * 100.0) as i64);
    blocks
}

/// Finds those that have another one on top and on both sides that are seen. The blocks of a place are together, from below up.
async fn hide(hand: &Hand, blocks: &mut [Block], places: &[(i32, i32)]) {
    let mut hidden = Vec::new();
    for (index, (block, (x, y))) in blocks.iter().zip(places).enumerate() {
        if index % HIDDEN_AT_ONCE == HIDDEN_AT_ONCE - 1 {
            hand.rest().await;
        }
        let (width, length, top) = block.size;
        let middle = block.corner.2 + top / 2.0;
        // The places are in order too.
        let covers = |place: (i32, i32)| {
            let first = places.partition_point(|other| *other < place);
            let column = blocks[first..].iter().zip(&places[first..]).take_while(|(_, other)| **other == place);
            column.map(|(other, _)| other).any(|other| other.corner.2 <= middle && middle < other.corner.2 + other.size.2)
        };
        let has_one_on_top = places.get(index + 1) == Some(&(*x, *y));
        if (width, length) == (1.0, 1.0) && has_one_on_top && covers((x + 1, *y)) && covers((*x, y + 1)) {
            hidden.push(index);
        }
    }
    hidden.into_iter().for_each(|index| blocks[index].is_hidden = true);
}

impl Block {
    fn bounds(&self) -> Bounds {
        let ((x, y, z), (width, length, top)) = (self.corner, self.size);
        [seen(x, y + length, 0.0).0, seen(x, y, z + top).1, seen(x + width, y, 0.0).0, seen(x + width, y + length, z).1]
    }

    fn draw(&self, draw: &mut Sketch, place: impl Fn((f64, f64)) -> Point) {
        let ((x, y, z), (width, length, top)) = (self.corner, self.size);
        let at = |dx, dy, dz| place(seen(x + dx, y + dy, z + dz));
        let front = (at(width, length, top), at(width, length, 0.0));
        if front.0 != front.1 {
            let left = [at(0.0, length, top), front.0, front.1, at(0.0, length, 0.0)];
            draw.polygon(left).color(darker(self.color, 80));
            let right = [front.0, at(width, 0.0, top), at(width, 0.0, 0.0), front.1];
            draw.polygon(right).color(darker(self.color, 62));
        }
        let lid = [at(0.0, 0.0, top), at(width, 0.0, top), front.0, at(0.0, length, top)];
        draw.polygon(lid).color(self.color);
    }
}

/// How much smaller than in the room it has to be to fit whole.
fn fits([left, top, right, bottom]: Bounds, (width, height): (i32, i32)) -> f64 {
    let room = |side: i32| f64::from(side) - 2.0 * MARGIN;
    (room(width) / (right - left).max(1.0)).min(room(height) / (bottom - top).max(1.0)).min(1.0)
}

impl Preview {
    pub fn show(&mut self, blocks: Vec<Block>) {
        let bounds = blocks
            .iter()
            .map(Block::bounds)
            .reduce(|[left, top, right, bottom], [l, t, r, b]| [left.min(l), top.min(t), right.max(r), bottom.max(b)]);
        let pixels = u32::from(blocks.len() <= MOST_PICTURES);
        *self = Self { number: self.number + 1, blocks, bounds, zoom: 1.0, pixels, shown: Clock.open_for(), ..Self::default() };
    }

    pub fn clear(&mut self) {
        *self = Self { number: self.number + 1, ..Self::default() };
    }

    fn scale(&self, bounds: Bounds, size: (i32, i32)) -> f64 {
        if self.pixels > 0 { 1.0 } else { fits(bounds, size) * self.zoom }
    }

    fn centre(&mut self, bounds: Bounds, size: (i32, i32)) {
        let scale = self.scale(bounds, size);
        let [left, top, right, bottom] = bounds;
        let corner = |whole: f64, side: i32| ((whole * scale - f64::from(side)) / 2.0).round() as i32;
        self.sight.corner = Point { x: corner(right - left, size.0), y: corner(bottom - top, size.1) };
        self.is_placed = true;
    }

    fn scene_now(&self, scale: f64) -> Scene {
        if self.pixels == 0 {
            return Scene::Far(scale);
        }
        if self.blocks.len() <= MOST_PICTURES {
            return Scene::Whole;
        }
        let Point { x, y } = self.sight.corner;
        Scene::Around(Point { x: x.div_euclid(STEP), y: y.div_euclid(STEP) }, self.pixels)
    }

    fn cast_of(&self, scene: Scene, size: (i32, i32), place: impl Fn((f64, f64)) -> Point) -> Vec<(usize, bool)> {
        let all = self.blocks.iter().enumerate();
        let Scene::Around(at, pixels) = scene else {
            let has_picture = scene == Scene::Whole;
            return all.filter(|(_, block)| has_picture || block.is_far_seen).map(|(index, _)| (index, has_picture)).collect();
        };
        let half = |side: i32, around: i32| (side / pixels as i32 + STEP) / 2 + around;
        let (width, height) = (half(size.0, AROUND.0), half(size.1, AROUND.1));
        let middle = Point { x: at.x * STEP + width - AROUND.0, y: at.y * STEP + height - AROUND.1 };
        let mut near: Vec<(bool, i32, usize)> = all
            .filter_map(|(index, block)| {
                let away = place(block.picture.as_ref()?.middle) - middle;
                let is_near = away.x.abs() <= width && away.y.abs() <= height;
                is_near.then_some((block.is_hidden, away.x * away.x + away.y * away.y, index))
            })
            .collect();
        if near.len() > MOST_PICTURES {
            near.sort_unstable();
        }
        let mut cast: Vec<(usize, bool)> = near.iter().enumerate().map(|(turn, (.., index))| (*index, turn < MOST_PICTURES)).collect();
        cast.sort_unstable();
        cast
    }

    /// The wheel comes closer to what is under the pointer. The client moves the drawing by itself.
    pub fn draw(&mut self, canvas: &mut CanvasPart, size: (i32, i32), is_opening: bool) {
        let now = Clock.open_for();
        let waits = !self.is_placed && self.blocks.len() > IN_A_LAYER && now < self.shown + BEFORE_PLACING;
        let Some(bounds) = self.bounds.filter(|_| !waits) else {
            let drawn = canvas.draw(|draw| {
                if is_opening || waits {
                    draw_waiting(draw, (0, 0), size);
                }
            });
            drawn.sight(&mut self.sight);
            return;
        };
        if !self.is_placed {
            self.placed = now;
            self.pixels = self.pixels.max(u32::from(fits(bounds, size) >= 1.0));
            self.centre(bounds, size);
        }
        let scale = self.scale(bounds, size);
        let place = |(x, y): (f64, f64)| Point { x: ((x - bounds[0]) * scale).round() as i32, y: ((y - bounds[1]) * scale).round() as i32 };
        let mut scene = self.scene_now(scale);
        if let (Some(before @ Scene::Around(..)), Scene::Around(..)) = (self.scene, scene)
            && now < self.chosen + CHOSEN_AGAIN
        {
            scene = before;
        }
        if self.scene != Some(scene) {
            self.cast = self.cast_of(scene, size, place);
            (self.scene, self.layers, self.chosen) = (Some(scene), 0, now);
        }
        // What moves with the pointer has to be there at once.
        let more = match scene {
            Scene::Around(..) => usize::MAX,
            _ if self.blocks.len() > IN_A_LAYER && now < self.placed + FIRST_LAYER => 0,
            _ if self.grown > Duration::ZERO && now < self.grown + NEXT_LAYER => self.layers,
            _ => {
                self.grown = now;
                self.layers + LAYERS_AT_ONCE
            }
        };
        self.layers = more.min(self.cast.len().div_ceil(IN_A_LAYER));
        let key = match scene {
            Scene::Far(scale) => (0, 0, scale.to_bits()),
            Scene::Whole => (0, 0, 0),
            Scene::Around(at, pixels) => (at.x, at.y, pixels.into()),
        };
        let (blocks, cast, layers) = (&self.blocks, &self.cast, self.layers);
        let corner = place((bounds[2], bounds[3]));
        let first = self.sight.corner;
        let drawn = canvas.draw(|draw| {
            // The client lets the drawing move as far as there is something in it.
            draw.rect((0, 0), (corner.x.max(1) as u32, corner.y.max(1) as u32)).opacity(0);
            if layers == 0 && !cast.is_empty() {
                draw_waiting(draw, (first.x, first.y), size);
            }
            for (index, part) in cast.chunks(IN_A_LAYER).take(layers).enumerate() {
                draw.layer((self.number, key, index), |draw| {
                    for (block, has_picture) in part {
                        let block = &blocks[*block];
                        match &block.picture {
                            Some(Picture { class, look, middle }) if *has_picture => {
                                draw.furni(class, *look, place(*middle));
                            }
                            _ => block.draw(draw, place),
                        }
                    }
                });
            }
        });
        let touch = drawn.sight(&mut self.sight).zoom(MOST_PIXELS).drag_to_move().follow_wheel().touched();
        if let Some(CanvasTouch { gesture: Gesture::Wheel(steps), at, .. }) = touch {
            self.wheel(steps, at, bounds, size);
        }
    }

    fn wheel(&mut self, steps: i32, at: Point, bounds: Bounds, size: (i32, i32)) {
        let (before, corner) = (self.scale(bounds, size) * f64::from(self.pixels.max(1)), self.sight.corner);
        let whole = fits(bounds, size);
        // How far the pointer is from the corner, in the pixels of the window.
        let away = |at: i32, corner: i32| (at - corner) * self.pixels.max(1) as i32;
        let away = (away(at.x, corner.x), away(at.y, corner.y));
        let old_scale = self.scale(bounds, size);
        let is_far = self.pixels == 1 && steps < 0;
        if self.pixels > 0 && !(is_far && whole < 1.0) {
            self.pixels = self.pixels.saturating_add_signed(steps.signum()).clamp(1, MOST_PIXELS);
        } else {
            self.zoom = (before / whole * ZOOM_STEP.powi(steps)).clamp(1.0, CLOSEST);
            self.pixels = u32::from(steps > 0 && self.zoom * whole >= NEARLY_WHOLE);
        }
        self.sight.zoom = self.pixels.max(1);
        if self.pixels == 0 && self.zoom <= 1.0 {
            return self.centre(bounds, size);
        }
        let by = self.scale(bounds, size) / old_scale;
        let kept = |at: i32, away: i32| (f64::from(at) * by).round() as i32 - away / self.pixels.max(1) as i32;
        self.sight.corner = Point { x: kept(at.x, away.0), y: kept(at.y, away.1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Location, Preset, PresetFurni};
    use crate::look::Kind;
    use crate::script::tests::finish;

    const SIZE: (i32, i32) = (310, 376);

    fn preset(places: &[(i32, i32, f64)]) -> Preset {
        let one = |&(x, y, z): &(i32, i32, f64)| PresetFurni {
            class_name: "chair".into(),
            location: Location { x, y, z },
            ..PresetFurni::default()
        };
        Preset { furni: places.iter().map(one).collect(), ..Preset::default() }
    }

    fn preview(places: &[(i32, i32, f64)]) -> Preview {
        let mut preview = Preview::default();
        let _client = plugins::testing::Client::with(crate::Presets::default());
        let model = Model::of(&preset(places));
        preview.show(finish(|hand| async move { blocks(&hand, &model, &Kinds::default()).await }));
        preview
    }

    #[test]
    fn the_whole_preset_is_seen_in_the_middle_at_first() {
        let mut large = preview(&[(0, 0, 0.0), (60, 60, 9.0)]);
        large.pixels = 0;
        let bounds = large.bounds.unwrap();
        large.centre(bounds, SIZE);
        let scale = large.scale(bounds, SIZE);
        assert!((bounds[2] - bounds[0]) * scale <= 294.0 && (bounds[3] - bounds[1]) * scale <= 360.1);
        assert!(large.sight.corner.x <= -8 && large.sight.corner.y <= -7);
        let small = preview(&[(0, 0, 0.0)]);
        assert!((small.scale(small.bounds.unwrap(), SIZE) - 1.0).abs() < 1e-9, "a small one does not grow");
    }

    #[test]
    fn what_is_on_another_one_begins_where_that_one_ends() {
        let blocks = preview(&[(0, 0, 1.5), (0, 0, 0.0), (0, 0, 0.0), (1, 0, 0.0)]).blocks;
        let tops: Vec<_> = blocks.iter().map(|block| (block.corner.2, block.size.2)).collect();
        assert_eq!(tops, [(0.0, 1.5), (1.5, USUAL_TOP), (0.0, USUAL_TOP)]);
    }

    #[test]
    fn what_stands_on_a_large_rug_is_in_front_of_it() {
        let mut preset = preset(&[(0, 0, 0.0), (0, 0, 0.0), (1, 1, 0.0)]);
        preset.furni[0].class_name = "rug".into();
        let size = |class: &str, size| Kind { class: class.into(), name: class.into(), size, is_lent: true, colour: None };
        let kinds = Kinds::new([size("rug", (2, 2)), size("chair", (1, 1))]);
        let shape = |height| Some(FurniShape { height, directions: Vec::new() });
        let mut client = plugins::testing::Client::with(crate::Presets::default());
        client.when(|| Furniture.shape("rug"), shape(0.0));
        client.when(|| Furniture.shape("chair"), shape(1.0));
        let model = Model::of(&preset);
        let blocks = finish(|hand| async move { blocks(&hand, &model, &kinds).await });
        let drawn: Vec<_> = blocks.iter().map(|block| (block.size.0, block.corner.0)).collect();
        assert_eq!(drawn, [(2.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    }

    #[test]
    fn the_wheel_comes_closer_to_what_is_under_the_pointer() {
        let mut preview = preview(&[(0, 0, 0.0), (60, 60, 9.0)]);
        let bounds = preview.bounds.unwrap();
        preview.pixels = 0;
        preview.centre(bounds, SIZE);
        let (at, before) = (Point { x: 40, y: 90 }, preview.sight.corner);
        preview.wheel(2, at, bounds, SIZE);
        let by = preview.zoom;
        let now = Point { x: (40.0 * by).round() as i32, y: (90.0 * by).round() as i32 };
        assert_eq!(now - preview.sight.corner, at - before);
        preview.wheel(-9, at, bounds, SIZE);
        assert_eq!((preview.zoom, preview.sight.corner), (1.0, before));
    }

    #[test]
    fn a_few_furni_have_their_pictures_and_far_away_they_are_blocks() {
        let mut preview = preview(&[(0, 0, 0.0), (60, 60, 9.0)]);
        let bounds = preview.bounds.unwrap();
        preview.centre(bounds, SIZE);
        assert_eq!((preview.pixels, preview.scale(bounds, SIZE)), (1, 1.0));
        let at = Point { x: 500, y: 700 };
        let away = at - preview.sight.corner;
        preview.wheel(1, at, bounds, SIZE);
        let now = at - preview.sight.corner;
        assert_eq!((preview.pixels, preview.sight.zoom), (2, 2));
        assert!((now.x * 2 - away.x).abs() < 2 && (now.y * 2 - away.y).abs() < 2);
        preview.wheel(-1, at, bounds, SIZE);
        preview.wheel(-1, at, bounds, SIZE);
        assert!(preview.pixels == 0 && (0.7..0.9).contains(&preview.scale(bounds, SIZE)));
        preview.wheel(1, at, bounds, SIZE);
        assert_eq!(preview.pixels, 1);
    }

    #[test]
    fn of_many_furni_only_those_that_are_near_have_pictures() {
        let places: Vec<_> = (0..4_000).map(|index| (index % 40, index / 40 % 50, f64::from(index / 2_000))).collect();
        let mut preview = preview(&places);
        let bounds = preview.bounds.unwrap();
        preview.centre(bounds, SIZE);
        assert_eq!(preview.pixels, 0);
        let far = preview.cast_of(Scene::Far(0.1), SIZE, |_| Point::default());
        assert!(far.len() == MOST_BLOCKS && far.iter().all(|(_, has_picture)| !has_picture));
        while preview.pixels == 0 {
            preview.wheel(1, Point { x: 100, y: 100 }, bounds, SIZE);
        }
        let place = |(x, y): (f64, f64)| Point { x: (x - bounds[0]) as i32, y: (y - bounds[1]) as i32 };
        let near = preview.cast_of(preview.scene_now(1.0), SIZE, place);
        let pictures = near.iter().filter(|(_, has_picture)| *has_picture).count();
        assert!(near.len() < 800 && pictures == near.len().min(MOST_PICTURES), "{} {pictures}", near.len());
        assert!(near.is_sorted());
    }

    #[test]
    fn what_is_inside_of_a_pile_is_hidden() {
        let places: Vec<_> = (0..1_000).map(|index| (index % 10, index / 10 % 10, f64::from(index / 100))).collect();
        let preview = preview(&places);
        assert_eq!(preview.blocks.iter().filter(|block| block.is_hidden).count(), 9 * 9 * 9);
    }
}
