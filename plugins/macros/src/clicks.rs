use plugins::prelude::*;

use crate::act::Act;

#[saved]
pub struct Rules {
    pub alone: Act,
    pub ctrl: Act,
    pub shift: Act,
    pub alt: Act,
}

impl Rules {
    pub fn of(&self, held: Held) -> Act {
        match (held.ctrl, held.shift, held.alt) {
            (false, false, false) => self.alone,
            (true, false, false) => self.ctrl,
            (false, true, false) => self.shift,
            (false, false, true) => self.alt,
            _ => Act::Usual,
        }
    }

    fn draw(&mut self, ui: &mut Ui, title: &str) {
        ui.group(title, |ui| {
            ui.grid(2, |ui| {
                ui.choice("On its own", &mut self.alone);
                ui.choice("With Ctrl", &mut self.ctrl);
                ui.choice("With Shift", &mut self.shift);
                ui.choice("With Alt", &mut self.alt);
            });
        });
    }
}

#[part]
pub struct Clicks {
    #[default(Rules { ctrl: Act::Still, ..Rules::default() })]
    pub left: Rules,
    pub right: Rules,
    pub double: Rules,
    pub never_walks: bool,
    pub never_turns: bool,
    pub goes_through: bool,
    #[skip]
    facing: Option<Direction>,
}

#[events]
impl Events for Clicks {
    fn settings_changed(&mut self) {
        if self.goes_through {
            Things::Users.click_through();
        } else {
            Things::Users.clean();
        }
        self.dress_me();
    }
}

impl Clicks {
    fn dress_me(&self) {
        Things::Me.clean();
        if self.goes_through {
            Things::Me.click_through();
        }
        if let Some(direction) = self.facing {
            Things::Me.pretend_direction(direction);
        }
    }

    /// The hotel turns the head to whoever talks: without a direction, it is seen as the hotel says.
    fn face(&mut self, direction: Option<Direction>) {
        if self.facing != direction {
            self.facing = direction;
            self.dress_me();
        }
    }

    pub fn keep_facing(&mut self) {
        let spot = Me
            .user()
            .filter(|_| self.never_turns)
            .and_then(|me| me.spot());
        self.face(
            spot.filter(|spot| spot.pose != Pose::Walk)
                .map(|spot| spot.direction),
        );
    }

    pub fn step_away(&mut self) {
        self.face(None);
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        ui.row(|ui| {
            if ui
                .button("Left = double click")
                .tip("One click uses the furni")
                .clicked()
            {
                self.left.alone = Act::Double;
            }
            if ui
                .button("Right = left click")
                .tip("The right button clicks as the left one")
                .clicked()
            {
                self.right.alone = Act::Click;
            }
            if ui.button("All as usual").clicked() {
                (self.left, self.right, self.double) = Default::default();
            }
        });
        self.left.draw(ui, "Left button");
        self.right.draw(ui, "Right button");
        self.double.draw(ui, "Double click");
        ui.toggle("Never walk", &mut self.never_walks)
            .tip("Also stops the steps of your macros");
        ui.toggle("Never turn to look", &mut self.never_turns)
            .tip("When somebody talks, the others still see your head turn");
        ui.toggle("Click through people", &mut self.goes_through);
        ui.text("In rooms where you can build, Alt goes on moving the furni.")
            .small();
    }
}
