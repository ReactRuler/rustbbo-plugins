use plugins::prelude::*;

mod act;
mod clicks;
mod steps;

use act::{Act, click_on, natural};
use clicks::Clicks;
use steps::{Goal, Macro, Step};

const SHORTEST_WAIT: u32 = 100;
const LONGEST_WAIT: u32 = 60_000;
const MOST_STEPS: usize = 200;
const MOST_MACROS: usize = 40;
const STILL: Duration = Duration::from_millis(300);
const LOOK_AGAIN: Duration = Duration::from_millis(150);

struct Run {
    name: String,
    index: usize,
    steps: Vec<Step>,
    next: usize,
    left: Option<u32>,
    pause: u32,
}

struct Recording {
    steps: Vec<Step>,
    last: Duration,
}

#[plugin]
struct Macros {
    #[part]
    clicks: Clicks,
    macros: Vec<Macro>,
    has_icon: bool,
    #[skip]
    still: Timer,
    /// The button "Move" of a furni may have been clicked: the next click leaves it, and stopping it would leave it hanging.
    #[skip]
    may_move: bool,
    #[skip]
    looked: Option<Tile>,
    #[skip]
    facing: Timer,
    #[skip]
    recording: Option<Recording>,
    #[skip]
    run: Option<Run>,
    #[skip]
    timer: Timer,
    #[skip]
    binding: Option<usize>,
    #[skip]
    open: Option<usize>,
}

/// The browser keeps these for itself: Ctrl and W would close the page.
fn is_of_the_browser(Shortcut { modifier, key }: Shortcut) -> bool {
    match modifier {
        None => matches!(key, Key::F5 | Key::F12),
        Some(Modifier::Ctrl) => matches!(
            key,
            Key::L | Key::N | Key::R | Key::T | Key::V | Key::W | Key::F5
        ),
        Some(_) => false,
    }
}

fn is_of_the_plugin(shortcut: Shortcut) -> bool {
    matches!(shortcut.key, Key::Escape | Key::F9) && shortcut.modifier.is_none()
}

/// With Shift or Ctrl held, the client turns these or picks them up.
fn can_be_turned(target: &Target) -> bool {
    matches!(target, Target::Furni(_) | Target::Bot(_) | Target::Pet(_))
}

#[events]
impl Events for Macros {
    fn click(&mut self, click: &mut Click) {
        if click.target == Target::Window {
            self.may_move = Furniture.selected().is_some() && Room.can_build();
            return;
        }
        self.still.stop();
        let held = click.held;
        let has_modifier = held.ctrl || held.shift || held.alt;
        let chosen = self.clicks.left.of(held);
        let elsewhere = if chosen == Act::Use && has_modifier {
            Act::Stay
        } else {
            Act::Usual
        };
        let act = chosen.over(&click.target, elsewhere);
        let is_replaced = has_modifier && !matches!(act, Act::Usual | Act::Still);
        let is_moving =
            (!is_replaced && std::mem::take(&mut self.may_move)) || (held.alt && Room.can_build());
        if (act == Act::Usual && self.recording.is_none())
            || is_moving
            || Inventory.carried().is_some()
        {
            return;
        }
        let done = match (act, natural(&click.target, click.held)) {
            (Act::Usual, usual) => usual,
            (Act::Still, Act::Click) => Act::Stay,
            (Act::Still, usual) => usual,
            _ => act,
        };
        self.record(&click.target, click.tile, done);
        match act {
            Act::Usual => {}
            Act::Still => self.stay(),
            Act::Stay if !has_modifier || !can_be_turned(&click.target) => self.stay(),
            _ => {
                click.cancel();
                self.act_on(act, &click.target, click.tile);
            }
        }
    }

    fn double_click(&mut self, click: &mut DoubleClick) {
        if click.target == Target::Window || Inventory.carried().is_some() {
            return;
        }
        let act = self
            .clicks
            .double
            .of(click.held)
            .over(&click.target, Act::Usual);
        if act != Act::Usual {
            click.cancel();
            self.record(&click.target, click.tile, act);
            self.act_on(act, &click.target, click.tile);
        } else if self
            .clicks
            .left
            .of(click.held)
            .over(&click.target, Act::Usual)
            .uses()
        {
            click.cancel();
        } else if click.target.furni().is_some() {
            self.record_use(&click.target, click.tile);
        }
    }

    fn right_click(&mut self, click: &mut RightClick) {
        if click.target == Target::Window {
            return;
        }
        let act = self.clicks.right.of(click.held);
        let act = act.over(
            &click.target,
            if act == Act::Double {
                Act::Click
            } else {
                Act::Usual
            },
        );
        if act == Act::Usual || Inventory.carried().is_some() {
            return;
        }
        click.cancel();
        self.record(&click.target, click.tile, act);
        self.act_on(act, &click.target, click.tile);
    }

    fn walk(&mut self, step: &mut Walk) {
        if self.clicks.never_walks || self.still.is_running() {
            self.still.stop();
            step.cancel();
        }
    }

    fn settings_changed(&mut self) {
        self.clicks.keep_facing();
        if !self.clicks.never_turns {
            self.facing.stop();
        } else if !self.facing.is_running() {
            self.facing
                .every(LOOK_AGAIN, |plugin: &mut Self| plugin.clicks.keep_facing());
        }
    }

    fn moved(&mut self) {
        self.clicks.step_away();
    }

    fn turn(&mut self, turn: &mut Turn) {
        if self.clicks.never_turns && self.looked.take() != Some(turn.tile) {
            turn.cancel();
        }
    }

    fn key_pressed(&mut self, press: &mut KeyPress) {
        if let Some(index) = self.binding {
            if !matches!(press.key, Key::Ctrl | Key::Alt | Key::Shift) {
                press.cancel();
                self.bind(index, press);
            }
            return;
        }
        if press.key == Key::Escape && self.run.is_some() {
            press.cancel();
            self.stop();
            return;
        }
        let Some(pressed) = press.shortcut() else {
            return;
        };
        if let Some(index) = self.macros.iter().position(|one| one.key == Some(pressed)) {
            press.cancel();
            self.toggle(index);
        }
    }

    fn room_left(&mut self) {
        self.stop();
        self.finish();
    }
}

impl Macros {
    fn stay(&mut self) {
        self.still.after(STILL, |_: &mut Self| {});
    }

    fn act_on(&mut self, act: Act, target: &Target, tile: Option<Tile>) {
        self.still.stop();
        let furni = target.furni();
        let place = if let Target::Tile(tile) = target {
            Some(*tile)
        } else {
            tile.or(furni.and_then(|furni| furni.tile))
        };
        match act {
            Act::Usual | Act::Click => click_on(target, tile, true),
            Act::Stay | Act::Still => {
                self.stay();
                click_on(target, tile, false);
            }
            Act::Double => {
                click_on(target, tile, true);
                if let Some(furni) = furni {
                    furni.use_it();
                }
            }
            Act::DoubleStay => {
                self.stay();
                click_on(target, tile, false);
                if let Some(furni) = furni {
                    furni.use_it();
                }
            }
            Act::Use => {
                if let Some(furni) = furni {
                    furni.use_it();
                }
            }
            Act::Walk => {
                if let Some(tile) = place {
                    Me.walk(tile);
                }
            }
            Act::Look => {
                if let Some(tile) = place {
                    self.looked = Some(tile);
                    Me.look_at(tile);
                }
            }
            Act::Turn => {
                if let Some(furni) = furni {
                    furni.turn();
                }
            }
            Act::PickUp => {
                if let Some(furni) = furni {
                    furni.pick_up();
                }
            }
            Act::Nothing => {}
        }
    }

    fn record(&mut self, target: &Target, tile: Option<Tile>, act: Act) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        if act == Act::Nothing {
            return;
        }
        let Some(mut step) = Step::on(target, tile, act) else {
            return;
        };
        let now = Clock.open_for();
        if !recording.steps.is_empty() {
            step.wait = (now.saturating_sub(recording.last).as_millis() as u32).min(LONGEST_WAIT);
        }
        recording.last = now;
        recording.steps.push(step);
        if recording.steps.len() >= MOST_STEPS {
            Chat.notice("The macro is full, so the recording has ended");
            self.finish();
        }
    }

    /// The second click of a double click was already recorded: it becomes the use.
    fn record_use(&mut self, target: &Target, tile: Option<Tile>) {
        let last = self
            .recording
            .as_mut()
            .and_then(|recording| recording.steps.last_mut());
        let id = target.furni().map(|furni| furni.id);
        match last {
            Some(step) if step.act == Act::Click && step.furni == id => step.act = Act::Use,
            _ => self.record(target, tile, Act::Use),
        }
    }

    fn finish(&mut self) {
        let Some(Recording { steps, .. }) = self.recording.take() else {
            return;
        };
        if steps.is_empty() {
            Chat.notice("Nothing was recorded: click something in the room");
            return;
        }
        self.add(steps);
        Self::PANEL.open();
    }

    fn add(&mut self, steps: Vec<Step>) {
        if self.macros.len() >= MOST_MACROS {
            Chat.notice("There are too many macros: remove one first");
            return;
        }
        let word = Hotel.translate("Macro");
        let name = (1..)
            .map(|number| format!("{word} {number}"))
            .find(|name| self.macros.iter().all(|one| one.name != *name));
        self.macros.push(Macro {
            name: name.unwrap_or_default(),
            steps,
            ..Macro::default()
        });
        self.open = Some(self.macros.len() - 1);
    }

    fn remove(&mut self, index: usize) {
        self.stop();
        self.macros.remove(index);
        (self.open, self.binding) = (None, None);
    }

    fn bind(&mut self, index: usize, press: &KeyPress) {
        let key = match (press.key, press.shortcut()) {
            (Key::Escape, _) => return self.binding = None,
            (Key::Delete | Key::Backspace, _) => None,
            (_, None) => {
                return Chat.notice("Use a key alone, or with only one of Ctrl, Alt and Shift");
            }
            (_, Some(chosen)) if is_of_the_browser(chosen) => {
                return Chat.notice("The browser uses that key: choose another one");
            }
            (_, Some(chosen)) if is_of_the_plugin(chosen) => {
                return Chat.notice("This plugin already uses that key: choose another one");
            }
            (_, chosen) => chosen,
        };
        self.binding = None;
        for one in self
            .macros
            .iter_mut()
            .filter(|one| key.is_some() && one.key == key)
        {
            one.key = None;
        }
        if let Some(one) = self.macros.get_mut(index) {
            one.key = key;
        }
    }

    fn is_playing(&self, index: usize) -> bool {
        self.run.as_ref().is_some_and(|run| run.index == index)
    }

    fn toggle(&mut self, index: usize) {
        if self.is_playing(index) {
            self.stop()
        } else {
            self.play(index)
        }
    }

    fn play(&mut self, index: usize) {
        self.stop();
        self.finish();
        let Some(one) = self.macros.get(index) else {
            return;
        };
        if one.steps.is_empty() {
            Chat.notice("This macro has no steps");
            return;
        }
        let left = (!one.is_endless).then_some(one.times.max(1));
        self.run = Some(Run {
            name: one.name.clone(),
            index,
            steps: one.steps.clone(),
            next: 0,
            left,
            pause: one.pause,
        });
        self.wait_for_next(self.macros[index].steps[0].wait);
    }

    fn stop(&mut self) {
        self.timer.stop();
        self.run = None;
    }

    fn wait_for_next(&mut self, wait: u32) {
        let wait = Duration::from_millis(wait.clamp(SHORTEST_WAIT, LONGEST_WAIT).into());
        self.timer.automate(wait, Self::do_next);
    }

    fn do_next(&mut self) {
        let Some(run) = &mut self.run else {
            return self.timer.stop();
        };
        let step = run.steps[run.next].clone();
        run.next += 1;
        let mut wait = run.steps.get(run.next).map(|next| next.wait);
        if wait.is_none() {
            run.next = 0;
            run.left = run.left.map(|left| left - 1);
            wait = (run.left != Some(0)).then(|| run.pause.max(run.steps[0].wait));
        }
        match wait {
            Some(wait) => self.wait_for_next(wait),
            None => self.stop(),
        }
        self.perform(&step);
    }

    fn perform(&mut self, step: &Step) {
        match step.goal {
            Goal::Words if step.name.trim().is_empty() => {}
            Goal::Words => Chat.run(&step.name),
            Goal::Page => step.page.open(),
            _ => match step.target() {
                Some((target, tile)) => self.act_on(step.act, &target, tile),
                None => {
                    self.stop();
                    Chat.notice(format!("The macro has stopped: {} is not here", step.name));
                }
            },
        }
    }

    fn draw_macros(&mut self, ui: &mut Ui) {
        ui.row(|ui| {
            let label = if self.recording.is_some() {
                "End the recording (F9)"
            } else {
                "Record clicks (F9)"
            };
            if ui.button(label).clicked() {
                self.record_clicks();
            }
            if ui
                .button("New macro")
                .tip("An empty one, for a phrase, a command or a window")
                .clicked()
            {
                self.add(vec![Step {
                    goal: Goal::Words,
                    ..Step::default()
                }]);
            }
        });
        if let Some(recording) = &self.recording {
            ui.text(format!(
                "Click in the room: {} recorded",
                recording.steps.len()
            ))
            .color(Color::RED);
        } else if self.macros.is_empty() {
            ui.text("Nothing yet. Record what you click in the room, and give it a key.");
        }
        let mut gone = None;
        ui.list(120, |ui| {
            for index in 0..self.macros.len() {
                ui.id(("macro", index), |ui| {
                    ui.row(|ui| self.draw_row(ui, index, &mut gone))
                });
            }
        });
        if let Some(index) = gone {
            self.remove(index);
        }
        if self.binding.is_some() {
            ui.text("Press the key. Escape leaves it as it was, and Delete takes it away.")
                .color(Color::RED);
        }
        if let Some(one) = self.open.and_then(|open| self.macros.get_mut(open)) {
            draw_editor(ui, one);
        }
        ui.text("Clicks on windows are not recorded. Repeating things by themselves may be against the rules of the hotel.").small();
    }

    fn draw_row(&mut self, ui: &mut Ui, index: usize, gone: &mut Option<usize>) {
        let is_playing = self.is_playing(index);
        let one = &self.macros[index];
        ui.text(&one.name).bold();
        let key = if self.binding == Some(index) {
            "Press a key…".into()
        } else {
            one.key.map_or("Choose key".into(), |key| key.to_string())
        };
        if ui.button(key).clicked() {
            self.binding = (self.binding != Some(index)).then_some(index);
        }
        if ui
            .button(if is_playing { "Stop" } else { "Play" })
            .clicked()
        {
            self.toggle(index);
        }
        if ui.link("Edit").clicked() {
            self.open = (self.open != Some(index)).then_some(index);
        }
        if ui.link("Delete").clicked() {
            *gone = Some(index);
        }
    }
}

fn draw_editor(ui: &mut Ui, one: &mut Macro) {
    ui.separator();
    ui.input("Name", &mut one.name).longest(30);
    ui.toggle("Repeat until I stop it", &mut one.is_endless);
    ui.grid(2, |ui| {
        ui.enabled(!one.is_endless, |ui| {
            ui.number("Times", &mut one.times, 1..=1000);
        });
        ui.number(
            "Pause between times (ms)",
            &mut one.pause,
            SHORTEST_WAIT..=LONGEST_WAIT,
        );
    });
    ui.title("Steps, and the milliseconds to wait before each one");
    let (mut up, mut gone) = (None, None);
    ui.list(170, |ui| {
        for (index, step) in one.steps.iter_mut().enumerate() {
            ui.id(("step", index), |ui| {
                ui.grid(2, |ui| {
                    match step.goal {
                        Goal::Words => {
                            ui.input("", &mut step.name)
                                .placeholder("A phrase or a :command")
                                .longest(100);
                        }
                        Goal::Page => {
                            ui.choice("", &mut step.page);
                        }
                        Goal::Pointer => {
                            ui.choice("", &mut step.act)
                                .tip("Done where the pointer is");
                        }
                        Goal::Tile | Goal::Furni | Goal::Person => {
                            ui.text(step.told());
                        }
                    }
                    ui.row(|ui| {
                        ui.number("", &mut step.wait, 0..=LONGEST_WAIT)
                            .tip("Milliseconds to wait before it");
                        if ui.link("Up").clicked() {
                            up = Some(index);
                        }
                        if ui.link("Remove").clicked() {
                            gone = Some(index);
                        }
                    });
                });
            });
        }
    });
    if let Some(index) = up.filter(|&index| index > 0) {
        one.steps.swap(index, index - 1);
    }
    if let Some(index) = gone {
        one.steps.remove(index);
    }
    ui.enabled(one.steps.len() < MOST_STEPS, |ui| {
        ui.row(|ui| {
            let mut add = |goal, act| {
                one.steps.push(Step {
                    goal,
                    act,
                    wait: 500,
                    ..Step::default()
                })
            };
            if ui
                .button("+ Phrase")
                .tip("A phrase, or a command such as :sit")
                .clicked()
            {
                add(Goal::Words, Act::Usual);
            }
            if ui
                .button("+ At the pointer")
                .tip("Clicks or uses what is under the pointer")
                .clicked()
            {
                add(Goal::Pointer, Act::Double);
            }
            if ui
                .button("+ Window")
                .tip("Opens a window of the client")
                .clicked()
            {
                add(Goal::Page, Act::Usual);
            }
        });
    });
}

#[actions]
impl Macros {
    /// Opens your macros and what your clicks do.
    #[window("Macros and clicks", width = 470)]
    #[command("macros")]
    #[toolbar("icon.png", "Macros and clicks", if self.has_icon, active = self.recording.is_some() || self.run.is_some())]
    fn panel(&mut self, ui: &mut Ui) {
        ui.tab("Macros", |ui| self.draw_macros(ui));
        ui.tab("Clicks", |ui| {
            self.clicks.draw(ui);
            ui.toggle("Show the icon in the bottom bar", &mut self.has_icon);
            ui.text("Without the icon, this window opens with :macros or from your plugins.")
                .small();
        });
    }

    /// Begins to record your clicks in the room, or ends it.
    #[key(Key::F9)]
    #[command("record")]
    fn record_clicks(&mut self) {
        if self.recording.is_some() {
            self.finish();
        } else {
            self.stop();
            self.binding = None;
            self.recording = Some(Recording {
                steps: Vec::new(),
                last: Clock.open_for(),
            });
        }
    }

    /// Plays a macro by its name, or stops it.
    #[command("macro")]
    fn play_named(&mut self, name: String) {
        match self
            .macros
            .iter()
            .position(|one| one.name.eq_ignore_ascii_case(name.trim()))
        {
            Some(index) => self.toggle(index),
            None => Chat.notice("There is no macro with that name"),
        }
    }

    /// Stops the macro that is running.
    #[command("stopmacro")]
    fn stop_macro(&mut self) {
        self.stop();
    }

    #[overlay(if self.recording.is_some() || self.run.is_some())]
    fn status(&self, over: &mut Overlay) {
        let text = match (&self.recording, &self.run) {
            (Some(recording), _) => {
                format!("Recording. Steps: {}. F9 ends it", recording.steps.len())
            }
            (None, Some(run)) => format!("{} is running. Escape stops it", run.name),
            (None, None) => return,
        };
        over.corner(Corner::TopLeft)
            .text(text)
            .color(Color::WHITE)
            .background(Color::RED);
    }
}

#[cfg(test)]
mod tests;
