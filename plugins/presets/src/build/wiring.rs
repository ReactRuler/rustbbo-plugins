use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::builder::{Builder, is_stackable};
use crate::accents::repaired;
use crate::format::{Binding, WiredBox};
use crate::look::Place;
use crate::script::{Order, Saved, Weight};
use crate::wired::{Extra, Named, WiredKind, WiredSettings};

const PATIENCE_MS: f64 = 5_000.0;
const SAVE_PATIENCE_MS: f64 = 2_500.0;
const SLOWER_MS: f64 = 50.0;
const SLOWEST_MS: f64 = 600.0;
/// The trigger of a context menu is refused while its items have no settings, so they go before the triggers.
const MENU_ITEM: &str = "wf_xtra_context_menu_item";
const ATTEMPTS: usize = 3;
const MOST_SILENT: usize = 3;
const NO_VARIABLE: &str = "0";
/// The variables of the hotel itself begin so, and are the same in every room.
const FIXED_SIGNS: [char; 2] = ['-', '~'];
/// After the variables, which the others use. The add-ons go twice: some need what is saved after them.
const ORDER: [WiredKind; 6] =
    [WiredKind::Condition, WiredKind::Action, WiredKind::Trigger, WiredKind::Addon, WiredKind::Selector, WiredKind::Addon];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Saved,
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

    async fn save(&mut self, kind: WiredKind, settings: &WiredSettings, last: &mut HashMap<WiredKind, f64>) -> Answer {
        for attempt in 1..=ATTEMPTS {
            let pause = f64::from(self.plan.pace.wired) + self.slower_ms;
            let waited = last.get(&kind).map(|saved| self.hand.now() - saved);
            if let Some(waited) = waited.filter(|waited| *waited < pause) {
                self.hand.sleep(pause - waited).await;
            }
            self.hand.heard(|heard| heard.saved = None);
            self.hand.send(Order::SaveWired(kind, settings.clone()));
            last.insert(kind, self.hand.now());
            match self.hand.hear(SAVE_PATIENCE_MS, |heard| heard.saved.take()).await {
                Some(Saved::Well) => return Answer::Saved,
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

    pub async fn set_up_wired(&mut self) {
        let preset = self.plan.preset.clone();
        if preset.wired.count() == 0 || !self.plan.sets_wired {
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
        self.counts.wired = steps.len() - addons.len();
        self.slower_ms = 0.0;
        self.note(Weight::Title, format!("Setting up {} wired", self.counts.wired));
        let (all, mut variables) = (steps.len(), Variables::default());
        let (mut last, mut unsaved, mut silent) = (HashMap::new(), BTreeSet::new(), 0);
        for (index, &(kind, id, wired)) in steps.iter().enumerate() {
            let number = index + 1;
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
            let settings = self.settings(kind, wired, id, &variables);
            let answer = self.save(kind, &settings, &mut last).await;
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
            let is_last_variable = kind == WiredKind::Variable && steps.get(number).is_none_or(|(next, ..)| *next != kind);
            if is_last_variable {
                self.learn_variables(&mut variables).await;
            }
        }
        self.counts.unsaved = unsaved.len();
    }
}
