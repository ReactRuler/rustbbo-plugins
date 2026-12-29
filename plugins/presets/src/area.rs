/// Some tiles of the room in a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub length: i32,
}

impl Area {
    /// The one between two corners, whichever they are.
    pub fn between(one: (i32, i32), other: (i32, i32)) -> Self {
        let (width, length) = ((one.0 - other.0).abs() + 1, (one.1 - other.1).abs() + 1);
        Self { x: one.0.min(other.0), y: one.1.min(other.1), width, length }
    }

    pub fn has(self, (x, y): (i32, i32)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.length).contains(&y)
    }

    pub fn tiles(self) -> impl Iterator<Item = (i32, i32)> {
        let Self { x, y, width, length } = self;
        (x..x + width).flat_map(move |x| (y..y + length).map(move |y| (x, y)))
    }
}
