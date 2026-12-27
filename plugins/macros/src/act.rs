use plugins::prelude::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Choice)]
pub enum Act {
    #[default]
    #[label("As usual")]
    Usual,
    #[label("Normal, no walking")]
    Still,
    #[label("Left click")]
    Click,
    #[label("Click, no walking")]
    Stay,
    #[label("Double click")]
    Double,
    #[label("Double click, no walking")]
    DoubleStay,
    #[label("Only use the furni")]
    Use,
    #[label("Walk there")]
    Walk,
    #[label("Look there")]
    Look,
    #[label("Turn the furni")]
    Turn,
    #[label("Pick the furni up")]
    PickUp,
    #[label("Nothing")]
    Nothing,
}

impl Act {
    pub fn uses(self) -> bool {
        matches!(self, Self::Double | Self::DoubleStay | Self::Use)
    }

    /// What needs a furni goes back to `other` over anything else.
    pub fn over(self, target: &Target, other: Self) -> Self {
        let needs_furni = matches!(self, Self::Double | Self::Use | Self::Turn | Self::PickUp);
        if target.furni().is_some() {
            self
        } else if self == Self::DoubleStay {
            Self::Stay
        } else if needs_furni {
            other
        } else {
            self
        }
    }
}

/// What the client itself does with a left click.
pub fn natural(target: &Target, held: Held) -> Act {
    let is_movable = target.furni().is_some() && Room.can_build();
    match (held.ctrl, held.shift, held.alt) {
        (true, false, false) if is_movable => Act::PickUp,
        (false, true, false) if is_movable => Act::Turn,
        _ => Act::Click,
    }
}

pub fn click_on(target: &Target, tile: Option<Tile>, walks: bool) {
    match target {
        Target::User(user) => Avatar.click(user.index),
        Target::Bot(bot) => Avatar.click(bot.index),
        Target::Pet(pet) => Avatar.click(pet.index),
        Target::Tile(tile) => tile.click(),
        Target::Furni(furni) => {
            furni.click();
            let class = &furni.class;
            let takes_the_step = class.can_walk || class.can_sit || class.can_lie;
            if let Some(tile) = tile.filter(|_| walks && !takes_the_step) {
                Me.walk(tile);
            }
        }
        Target::Nothing | Target::Wall | Target::Window => {}
    }
}
