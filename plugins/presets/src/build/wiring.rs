use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::builder::{Builder, is_stackable};
use crate::accents::repaired;
use crate::dialogs;
use crate::format::{Binding, WiredBox};
use crate::labels::Label;
use crate::look::Place;
use crate::script::{Heard, Order, Saved, Weight};
use crate::wired::{Extra, Named, WiredKind, WiredSettings};

const PATIENCE_MS: f64 = 5_000.0;
const SAVE_PATIENCE_MS: f64 = 2_500.0;
const SLOWER_MS: f64 = 50.0;
const SLOWEST_MS: f64 = 600.0;
/// The trigger of a context menu is refused while its items have no settings, so they go before the triggers.
const MENU_ITEM: &str = "wf_xtra_context_menu_item";
const ATTEMPTS: usize = 3;
const MOST_SILENT: usize = 3;
/// How many identifiers are tried for a scene.
const MOST_NAMES: usize = 50;
const NO_VARIABLE: &str = "0";
/// The variables of the hotel itself begin so, and are the same in every room.
const FIXED_SIGNS: [char; 2] = ['-', '~'];
/// After the variables, which the others use. The add-ons go twice: some need what is saved after them.
const ORDER: [WiredKind; 6] =
    [WiredKind::Condition, WiredKind::Action, WiredKind::Trigger, WiredKind::Addon, WiredKind::Selector, WiredKind::Addon];

/// What is set up apart from the wired.
enum Aside {
    Dialog(Vec<u8>),
    Label(Label),
}

/// When each kind of wired was last saved, and with nothing the rest.
type Last = HashMap<Option<WiredKind>, f64>;

/// The scenes of the preset that have another identifier in this room.
type Scenes = HashMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Saved,
    Taken,
    Refused,
    Silence,
}

/// The variables of this room for those of the preset.
#[derive(Default)]
struct Variables {
    real: HashMap<String, String>,
    are_known: bool,
}

fn is_fixed(id: &str) -> bool {
    id == NO_VARIABLE || id.starts_with(FIXED_SIGNS)
}

impl Variables {
    fn learn(&mut self, known: &BTreeMap<String, String>, found: &[Named]) {
        // Of several with the same name, the last one.
        let ids: HashMap<_, &str> = found.iter().map(|variable| (repaired(&variable.name), variable.id.as_str())).collect();
        for (name, id) in known {
            if let Some(real) = ids.get(name.as_str()) {
                self.real.insert(id.clone(), (*real).to_owned());
            }
        }
    }

    fn lacks(&self, id: &str) -> bool {
        !is_fixed(id) && !self.real.contains_key(id)
    }

    fn real(&self, id: &str) -> String {
        if is_fixed(id) { id } else { self.real.get(id).map_or(id, String::as_str) }.to_owned()
    }
}

/// A variable that stands for one of another room, which keeps its number.
fn is_reference(kind: WiredKind, wired: &WiredBox) -> bool {
    kind == WiredKind::Variable && wired.variable_ids.len() == 1
}

fn extra(kind: WiredKind, wired: &WiredBox) -> Extra {
    match kind {
        WiredKind::Action => Extra::Delay(wired.delay.unwrap_or_default()),
        WiredKind::Condition => Extra::Quantifier(wired.quantifier.unwrap_or_default()),
        WiredKind::Selector => Extra::Selector { filter: wired.filter.unwrap_or_default(), inverse: wired.inverse.unwrap_or_default() },
        WiredKind::Trigger | WiredKind::Addon | WiredKind::Variable => Extra::None,
    }
}

impl Builder {
    fn settings(&self, kind: WiredKind, wired: &WiredBox, id: i32, variables: &Variables) -> WiredSettings {
        let furni = |ids: &[i32]| ids.iter().filter_map(|id| self.real.get(id).copied()).collect();
        let variable_ids = if is_reference(kind, wired) {
            wired.variable_ids.clone()
        } else {
            wired.variable_ids.iter().map(|id| variables.real(id)).collect()
        };
        WiredSettings {
            id,
            options: wired.options.clone(),
            config: wired.config.clone(),
            items: furni(&wired.items),
            second_items: furni(&wired.second_items),
            furni_sources: wired.furni_sources.clone(),
            user_sources: wired.user_sources.clone(),
            variable_ids,
            extra: extra(kind, wired),
        }
    }

    async fn learn_variables(&self, variables: &mut Variables) {
        let known = &self.plan.preset.wired.variables_map;
        if let Some(found) = self.hand.ask_variables(PATIENCE_MS).await {
            variables.learn(known, &found);
            variables.are_known = true;
            let (found, all) = (variables.real.len(), known.len());
            self.note(Weight::Line, format!("The room has {found} of the {all} variables of the preset"));
        } else {
            self.note(Weight::Trouble, "The hotel does not send the variables of the room");
        }
    }

    /// Puts the furni as a wired has to remember them, and gives back where they were.
    async fn pose(&mut self, bindings: &[Binding]) -> Vec<(i32, Place, bool)> {
        let mut back = Vec::new();
        for binding in bindings {
            let Some(&id) = self.real.get(&binding.furni_id) else { continue };
            self.refresh_one(id).await;
            self.set_state(id, binding.state.as_deref()).await;
            let is_moved = binding.location.is_some() || binding.rotation.is_some() || binding.altitude.is_some();
            let Some(furni) = self.seen(id).filter(|_| is_moved) else { continue };
            let (home, is_stacked) = (furni.place, is_stackable(&furni.class) || binding.altitude.is_some());
            let (root_x, root_y) = self.plan.root;
            let (x, y) = binding.location.map_or((home.x, home.y), |spot| (spot.x + root_x, spot.y + root_y));
            let pose = Place { x, y, direction: binding.rotation.unwrap_or(home.direction) };
            if is_stacked {
                self.put_stacked(id, pose, binding.altitude.map(|height| height + self.base * 100)).await;
            } else {
                self.put(id, pose).await;
            }
            back.push((id, home, is_stacked));
        }
        back
    }

    async fn save(&mut self, kind: Option<WiredKind>, order: Order, last: &mut Last) -> Answer {
        self.save_until(kind, order, last, |heard| heard.saved.take()).await
    }

    /// The hotel hears each kind of wired at its own pace, and the rest at another.
    async fn save_until(
        &mut self,
        kind: Option<WiredKind>,
        order: Order,
        last: &mut Last,
        answer: impl Fn(&mut Heard) -> Option<Saved>,
    ) -> Answer {
        for attempt in 1..=ATTEMPTS {
            let pause = f64::from(self.plan.pace.wired) + self.slower_ms;
            let waited = last.get(&kind).map(|saved| self.hand.now() - saved);
            if let Some(waited) = waited.filter(|waited| *waited < pause) {
                self.hand.sleep(pause - waited).await;
            }
            self.hand.heard(&answer);
            self.hand.send(order.clone());
            last.insert(kind, self.hand.now());
            match self.hand.hear(SAVE_PATIENCE_MS, &answer).await {
                Some(Saved::Well) => return Answer::Saved,
                Some(Saved::Taken) => return Answer::Taken,
                Some(Saved::Refused(why)) => {
                    self.note(Weight::Trouble, format!("The hotel refuses its settings: {why}"));
                    return Answer::Refused;
                }
                None => {
                    self.note(Weight::Trouble, format!("No answer, attempt {attempt} of {ATTEMPTS}"));
                    self.slower_ms = (self.slower_ms + SLOWER_MS).min(SLOWEST_MS);
                }
            }
        }
        Answer::Silence
    }

    /// Two scenes of a room cannot have the same identifier, so a copy of the preset gets another one.
    async fn save_dialog(&mut self, id: i32, settings: &[u8], last: &mut Last, scenes: &mut Scenes) -> Answer {
        let answer = self.save(None, Order::SaveDialog { id, settings: settings.to_vec() }, last).await;
        let Some(name) = dialogs::scene(settings).filter(|_| answer == Answer::Taken) else { return answer };
        let preset = self.plan.preset.clone();
        let own: HashSet<String> = preset.dialogs.iter().filter_map(|dialog| dialogs::scene(&dialog.settings)).collect();
        for other in dialogs::others(&name).filter(|other| !own.contains(other)).take(MOST_NAMES) {
            let Some(settings) = dialogs::renamed(settings, &other) else { break };
            let answer = self.save(None, Order::SaveDialog { id, settings }, last).await;
            if answer == Answer::Taken {
                continue;
            }
            if answer == Answer::Saved {
                self.note(Weight::Line, format!("The room already has a scene window {name}: this one is {other}"));
                scenes.insert(name.clone(), other);
            }
            return answer;
        }
        self.note(Weight::Trouble, format!("The room has too many scene windows {name}"));
        Answer::Refused
    }

    /// The hotel says nothing about a label but what it is like now, to everybody in the room.
    async fn save_label(&mut self, id: i32, label: &Label, last: &mut Last) -> Answer {
        let now = RefCell::new(None);
        let answer = |heard: &mut Heard| {
            *now.borrow_mut() = Some(heard.labels.remove(&id)?);
            Some(Saved::Well)
        };
        let text = Order::SaveLabelText { id, text: label.text.clone() };
        let written = self.save_until(None, text, last, answer).await;
        if written != Answer::Saved || now.borrow().as_ref().is_some_and(|now| label.looks_like(now)) {
            return written;
        }
        self.save_until(None, Order::SaveLabelLook { id, label: label.clone() }, last, answer).await
    }

    /// The windows go before the wired, which can wait for what is answered in them. It gives back how many are not saved.
    async fn set_up_asides(&mut self, asides: &[(i32, Aside)], all: usize, scenes: &mut Scenes) -> usize {
        let (mut last, mut unsaved, mut silent) = (HashMap::new(), 0, 0);
        for (number, (id, aside)) in (1..).zip(asides) {
            self.hand.say(format!("Setting up the wired: {number} of {all}"));
            let title = self.title(self.seen(*id).map_or("wired", |furni| &furni.class), *id);
            self.note(Weight::Line, format!("Wired {number} of {all}, 0 furni chosen: {title}"));
            let answer = match aside {
                Aside::Dialog(settings) => self.save_dialog(*id, settings, &mut last, scenes).await,
                Aside::Label(label) => self.save_label(*id, label, &mut last).await,
            };
            if answer == Answer::Saved {
                self.note(Weight::Detail, "saved");
            } else {
                unsaved += 1;
            }
            silent = if answer == Answer::Silence { silent + 1 } else { 0 };
            if silent == MOST_SILENT {
                return unsaved + asides.len() - number;
            }
        }
        unsaved
    }

    pub async fn set_up_wired(&mut self) {
        let preset = self.plan.preset.clone();
        if preset.count_wired() == 0 || !self.plan.sets_wired {
            return self.note(Weight::Title, "The wired are not set up: there are none, or the settings say so");
        }
        if !self.plan.may_wire {
            self.counts.skips_wired = true;
            return self.note(Weight::Trouble, "The wired are not set up: you may not change the wired of this room.");
        }
        let boxes = |kind: WiredKind| {
            let all = preset.wired.of(kind).iter();
            all.filter_map(|wired| Some((kind, *self.real.get(&wired.wired_id)?, wired))).collect::<Vec<_>>()
        };
        let menus: HashSet<i32> = preset.furni.iter().filter(|furni| furni.class_name == MENU_ITEM).map(|furni| furni.id).collect();
        let is_menu = |(_, _, wired): &(WiredKind, i32, &WiredBox)| menus.contains(&wired.wired_id);
        let (items, addons): (Vec<_>, Vec<_>) = boxes(WiredKind::Addon).into_iter().partition(is_menu);
        let of = |kind| if kind == WiredKind::Addon { addons.clone() } else { boxes(kind) };
        let steps: Vec<(WiredKind, i32, &WiredBox)> =
            of(WiredKind::Variable).into_iter().chain(items).chain(ORDER.into_iter().flat_map(of)).collect();
        let dialogs = preset.dialogs.iter().map(|dialog| (dialog.furni_id, Aside::Dialog(dialog.settings.clone())));
        let labels = preset.labels.iter().map(|label| (label.furni_id, Aside::Label(label.label.clone())));
        let asides: Vec<_> = dialogs.chain(labels).filter_map(|(id, aside)| Some((*self.real.get(&id)?, aside))).collect();
        self.counts.wired = asides.len() + steps.len() - addons.len();
        self.slower_ms = 0.0;
        self.note(Weight::Title, format!("Setting up {} wired", self.counts.wired));
        let (all, mut variables, mut scenes) = (asides.len() + steps.len(), Variables::default(), Scenes::new());
        let unsaved_asides = self.set_up_asides(&asides, all, &mut scenes).await;
        let (mut last, mut unsaved, mut silent) = (HashMap::new(), BTreeSet::new(), 0);
        for (index, &(kind, id, wired)) in steps.iter().enumerate() {
            let number = asides.len() + index + 1;
            self.hand.say(format!("Setting up the wired: {number} of {all}"));
            let bindings: Vec<_> = preset.bindings.iter().filter(|binding| binding.wired_id == wired.wired_id).cloned().collect();
            let class = self.seen(id).map_or("wired", |furni| &furni.class);
            let title = self.title(class, id);
            self.note(Weight::Line, format!("Wired {number} of {all}, {} furni chosen: {title}", wired.items.len()));
            if !bindings.is_empty() {
                self.note(Weight::Detail, format!("{} furni are placed for it first", bindings.len()));
            }
            let back = self.pose(&bindings).await;
            let is_reference = is_reference(kind, wired);
            if !variables.are_known && !is_reference && wired.variable_ids.iter().any(|id| variables.lacks(id)) {
                self.learn_variables(&mut variables).await;
            }
            let mut settings = self.settings(kind, wired, id, &variables);
            settings.config = dialogs::follow_scenes(self.seen(id).map_or("", |furni| &furni.class), &wired.config, &scenes);
            let answer = self.save(Some(kind), Order::SaveWired(kind, settings), &mut last).await;
            let lacking = wired.variable_ids.iter().filter(|id| !is_reference && variables.lacks(id));
            let missing: Vec<&str> = lacking.map(|id| preset.variable_name(id)).collect();
            if !missing.is_empty() {
                self.counts.lacks.extend(missing.iter().map(|&name| name.to_owned()));
                let names = missing.join(", ");
                self.note(Weight::Trouble, format!("It uses variables that are not in the room: {names}"));
            }
            if answer == Answer::Saved {
                self.note(Weight::Detail, "saved");
            }
            if answer == Answer::Saved && missing.is_empty() {
                unsaved.remove(&id);
            } else {
                unsaved.insert(id);
            }
            silent = if answer == Answer::Silence { silent + 1 } else { 0 };
            for (id, place, is_stacked) in back {
                if is_stacked {
                    self.put_stacked(id, place, None).await;
                } else {
                    self.put(id, place).await;
                }
            }
            if silent == MOST_SILENT {
                self.note(Weight::Trouble, "The hotel does not answer about the wired: the rest of them are left out");
                unsaved.extend(steps.iter().skip(index).map(|(_, id, _)| *id));
                break;
            }
            let is_last_variable = kind == WiredKind::Variable && steps.get(index + 1).is_none_or(|(next, ..)| *next != kind);
            if is_last_variable {
                self.learn_variables(&mut variables).await;
            }
        }
        self.counts.unsaved = unsaved_asides + unsaved.len();
    }
}
