//! What moves the furni that go on the walls: the pointer or some arrows, which also push them to where the room has no floor, and how
//! high they are.

use plugins::prelude::*;

use crate::hangings::scale;

const SIDE: i32 = 100;
const MIDDLE: i32 = SIDE / 2;
/// Each arrow is a button, this far from the middle, this large, and with this shape in it.
const AWAY: i32 = 34;
const BUTTON: i32 = 32;
const POINT: i32 = 8;
const HALF: i32 = 10;
const BLUE: Color = Color::of(0x41_8d_b0);
const EDGE: Color = Color::of(0x1c_4a_60);
/// A step of an arrow, in pixels of the usual size: a tile to the side, and half of one up or down.
const STEP: (i32, i32) = (32, 16);
const ARROWS: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
const KEYS: [Key; 4] = [Key::Left, Key::Right, Key::Up, Key::Down];
/// An arrow that is held for so long steps again, and then each time that this passes.
const HELD: Duration = Duration::from_millis(400);
const AGAIN: Duration = Duration::from_millis(200);
const MOST_STEPS: i32 = 100;
/// In hundredths of the height of a tile.
const HEIGHT_STEP: i32 = 10;
const HIGHEST: i32 = 4_000;

/// What the player chose in the small window. It stays for the next preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Controls {
    /// Whether the arrows move them, and not the pointer.
    pub uses_arrows: bool,
    /// As they are written.
    pub steps: String,
    pub altitude: String,
}

impl Default for Controls {
    fn default() -> Self {
        Self { uses_arrows: false, steps: "1".into(), altitude: "0".into() }
    }
}

impl Controls {
    /// How many steps each click is.
    pub fn steps(&self) -> i32 {
        self.steps.trim().parse().map_or(1, |steps: i32| steps.clamp(1, MOST_STEPS))
    }

    /// How much higher they go, in hundredths of the height of a tile. While it is not a number yet it is nothing.
    pub fn up(&self) -> i32 {
        let written = self.altitude.trim().replace(',', ".").parse::<f64>().ok().filter(|up| up.is_finite());
        ((written.unwrap_or_default() * 100.0).round() as i32).clamp(-HIGHEST, HIGHEST)
    }

    /// So many clicks higher.
    pub fn rise(&mut self, clicks: i32) {
        let up = (self.up() + clicks * self.steps() * HEIGHT_STEP).clamp(-HIGHEST, HIGHEST);
        self.altitude = (f64::from(up) / 100.0).to_string();
    }
}

/// So many steps of an arrow, in pixels.
fn step(arrow: usize, steps: i32) -> (i32, i32) {
    let (x, y) = ARROWS[arrow % ARROWS.len()];
    (x * STEP.0 * steps, y * STEP.1 * steps)
}

/// The same with the arrows of the keyboard.
pub fn step_of(key: Key, steps: i32) -> Option<(i32, i32)> {
    KEYS.iter().position(|arrow| *arrow == key).map(|arrow| step(arrow, steps))
}

fn plus(one: (i32, i32), other: (i32, i32)) -> (i32, i32) {
    (one.0 + other.0, one.1 + other.1)
}

/// The arrows while the button is down.
#[derive(Default)]
pub struct Pad {
    /// The arrow that is held, and when it steps again.
    held: Option<(usize, Duration)>,
    /// How far they were pushed when the button went down.
    before: (i32, i32),
}

impl Pad {
    /// How far they are pushed after this, when it changes. An arrow steps at once, and what begins in another place drags them.
    pub fn touch(&mut self, touch: &CanvasTouch, push: (i32, i32), now: Duration, steps: i32) -> Option<(i32, i32)> {
        match touch.gesture {
            Gesture::Pressed => {
                self.before = push;
                let arrow = touch.id? as usize;
                self.held = Some((arrow, now + HELD));
                Some(plus(push, step(arrow, steps)))
            }
            Gesture::Dragged | Gesture::Released if self.held.is_some_and(|(arrow, _)| touch.over == Some(arrow as u32)) => {
                self.held = self.held.filter(|_| touch.gesture == Gesture::Dragged);
                None
            }
            Gesture::Dragged => {
                self.held = None;
                let pixels = |moved: i32| (f64::from(moved) / scale()).round() as i32;
                Some(plus(self.before, (pixels(touch.at.x - touch.from.x), pixels(touch.at.y - touch.from.y))))
            }
            Gesture::Released | Gesture::Clicked => {
                self.held = None;
                None
            }
            _ => None,
        }
    }

    /// The arrow that is still held steps again.
    pub fn go_on(&mut self, push: (i32, i32), now: Duration, steps: i32) -> Option<(i32, i32)> {
        let (arrow, next) = self.held.as_mut().filter(|(_, next)| now >= *next)?;
        *next = now + AGAIN;
        Some(plus(push, step(*arrow, steps)))
    }
}

pub fn draw(draw: &mut Sketch) {
    // Dragging can begin anywhere.
    draw.rect((0, 0), (SIDE as u32, SIDE as u32)).opacity(0);
    for (number, (x, y)) in (0..).zip(ARROWS) {
        let middle = (MIDDLE + x * AWAY, MIDDLE + y * AWAY);
        let corner = (middle.0 - BUTTON / 2, middle.1 - BUTTON / 2);
        draw.rect(corner, (BUTTON as u32, BUTTON as u32)).color(BLUE).border(EDGE).round(5).id(number);
        let at = |out: i32, side: i32| (middle.0 + x * out + y * side, middle.1 + y * out + x * side);
        draw.polygon([at(POINT, 0), at(-POINT / 2, HALF), at(-POINT / 2, -HALF)]).color(Color::WHITE).id(number);
    }
    draw.circle((MIDDLE, MIDDLE), 10).color(Color::WHITE).border(EDGE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_a_number_or_nothing() {
        let with = |steps: &str, altitude: &str| Controls { steps: steps.into(), altitude: altitude.into(), ..Controls::default() };
        let read = |controls: Controls| (controls.steps(), controls.up());
        assert_eq!(read(Controls::default()), (1, 0));
        assert_eq!(read(with(" 5", "1.25")), (5, 125));
        assert_eq!(read(with("0", "-0,5")), (1, -50));
        assert_eq!(read(with("many", "-")), (1, 0));
        assert_eq!(read(with("9999", "inf")), (100, 0));
        let mut controls = with("3", "0.5");
        controls.rise(1);
        assert_eq!(controls.altitude, "0.8");
        controls.rise(-3);
        assert_eq!(controls.altitude, "-0.1");
    }

    #[test]
    fn an_arrow_steps_at_once_and_again_while_it_is_held() {
        let touch = |gesture, id: Option<u32>, over: Option<u32>| {
            let at = Point::from((5, 5));
            CanvasTouch { over, ..CanvasTouch::passing(gesture, at, id, Held::default()) }
        };
        let (mut pad, ms) = (Pad::default(), Duration::from_millis);
        assert_eq!(pad.touch(&touch(Gesture::Pressed, Some(1), Some(1)), (10, 0), ms(0), 2), Some((74, 0)));
        assert_eq!(pad.go_on((74, 0), ms(300), 2), None);
        assert_eq!(pad.touch(&touch(Gesture::Dragged, Some(1), Some(1)), (74, 0), ms(350), 2), None, "the hand shakes");
        assert_eq!(pad.go_on((74, 0), ms(400), 2), Some((138, 0)));
        assert_eq!(pad.go_on((138, 0), ms(500), 2), None, "not too fast");
        assert_eq!(pad.touch(&touch(Gesture::Clicked, Some(1), Some(1)), (138, 0), ms(500), 2), None);
        assert_eq!(pad.go_on((138, 0), ms(5_000), 2), None);
        assert_eq!(pad.touch(&touch(Gesture::Pressed, None, None), (138, 0), ms(6_000), 2), None, "the middle only drags");
        assert_eq!(pad.go_on((138, 0), ms(9_000), 2), None);
        assert_eq!((step_of(Key::Up, 3), step_of(Key::Enter, 3)), (Some((0, -48)), None));
    }
}
