use super::builder::{Builder, is_stackable};
use crate::format::PresetFurni;
use crate::look::{Place, RoomFurni};
use crate::script::{Order, Weight};

/// How many lines of the log are written before the client goes on.
const LINES_AT_ONCE: usize = 40;
const AFTER_STATE_MS: f64 = 60.0;
const SETTLING_MS: f64 = 700.0;
const TURN_MS: f64 = 1_000.0;
const MOST_TURNS: usize = 20;
const HEIGHT_SLACK: f64 = 0.02;
const TRIGGER: &str = "wf_trg_";

fn wanted_state(state: Option<&str>) -> Option<i32> {
    state?.trim().parse().ok()
}

/// How a furni is or should be, as the log says it: its tile, its height, its direction and its state.
fn told(place: Place, height: f64, state: Option<&str>) -> (String, String, i32, String) {
    let Place { x, y, direction } = place;
    (format!("{x}, {y}"), format!("{height:.2}"), direction, state.unwrap_or("-").to_owned())
}

impl Builder {
    pub async fn set_state(&mut self, id: i32, state: Option<&str>) {
        let Some(state) = wanted_state(state) else { return };
        let known = self.states.get(&id).copied().or_else(|| self.seen(id)?.state);
        if known.unwrap_or_default() == state {
            return;
        }
        if self.plan.may_wire {
            self.hand.send(Order::SetState { id, state });
            self.states.insert(id, state);
            self.hand.sleep(self.plan.pace.moving.into()).await;
        } else if known.is_some() {
            self.turn_by_hand(id, state).await;
        }
    }

    /// Without rights over the wired, a furni is used until it has the state, away from the others.
    async fn turn_by_hand(&mut self, id: i32, state: i32) {
        let (x, y) = self.yard.aside;
        self.put(id, Place { x, y, direction: 0 }).await;
        for _ in 0..MOST_TURNS {
            self.refresh_one(id).await;
            let before = self.seen(id).and_then(|furni| furni.state);
            if before.is_none() || before == Some(state) {
                break;
            }
            self.hand.send(Order::Use(id));
            self.hand.sleep(self.plan.pace.moving.into()).await;
            let end = self.hand.now() + TURN_MS;
            while self.hand.now() < end && self.seen(id).and_then(|furni| furni.state) == before {
                self.hand.sleep(AFTER_STATE_MS).await;
                self.refresh_one(id).await;
            }
            if self.seen(id).and_then(|furni| furni.state) == before {
                break;
            }
        }
    }

    fn wanted(&self, furni: &PresetFurni) -> (String, String, i32, String) {
        let height = f64::from(self.altitude(furni.location.z)) / 100.0;
        told(self.target(furni), height, furni.state.as_deref())
    }

    async fn settle(&mut self, id: i32, furni: &PresetFurni) {
        let title = self.title(&furni.class_name, id);
        let (tile, height, direction, state) = self.wanted(furni);
        self.note(Weight::Line, format!("Moving to {tile} at height {height}, direction {direction}, state {state}: {title}"));
        self.set_state(id, furni.state.as_deref()).await;
        self.put_stacked(id, self.target(furni), Some(self.altitude(furni.location.z))).await;
    }

    fn warn_of(&self, id: i32, furni: &PresetFurni) {
        let Some(seen) = self.seen(id) else { return };
        let state = seen.state.map(|state| state.to_string());
        let (tile, height, direction, state) = told(seen.place, seen.z, state.as_deref());
        let (its_tile, its_height, its_direction, its_state) = self.wanted(furni);
        let title = self.title(&furni.class_name, id);
        self.note(
            Weight::Trouble,
            format!(
                "Not in its place: {tile} at height {height}, direction {direction}, state {state}. It should be {its_tile} at height {its_height}, direction {its_direction}, state {its_state}: {title}"
            ),
        );
    }

    fn is_wrong(&self, furni: &PresetFurni, seen: &RoomFurni) -> bool {
        let state = wanted_state(furni.state.as_deref()).zip(seen.state);
        let has_other_state = self.plan.may_wire && state.is_some_and(|(wanted, shown)| wanted != shown);
        seen.place != self.target(furni) || self.is_uneven(furni, seen) || has_other_state
    }

    fn is_uneven(&self, furni: &PresetFurni, seen: &RoomFurni) -> bool {
        let height = f64::from(self.altitude(furni.location.z)) / 100.0;
        (seen.z - height).abs() > HEIGHT_SLACK
    }

    async fn warn_of_all(&self, wrong: &[(i32, &PresetFurni)]) {
        for some in wrong.chunks(LINES_AT_ONCE) {
            some.iter().for_each(|(id, furni)| self.warn_of(*id, furni));
            if some.len() == LINES_AT_ONCE {
                self.hand.rest().await;
            }
        }
    }

    pub async fn move_all(&mut self) {
        let preset = self.plan.preset.clone();
        let stackable = preset.furni.iter().filter(|furni| is_stackable(&furni.class_name));
        let (triggers, others): (Vec<_>, Vec<_>) = stackable.partition(|furni| furni.class_name.starts_with(TRIGGER));
        let real = |furni: &PresetFurni| self.real.get(&furni.id).copied();
        let known: Vec<(i32, &PresetFurni)> = others.into_iter().chain(triggers).filter_map(|furni| Some((real(furni)?, furni))).collect();
        let count = known.len();
        self.refresh().await;
        self.note(Weight::Title, format!("Moving {count} furni to their places"));
        for (index, (id, furni)) in known.iter().enumerate() {
            self.hand.say(format!("Moving the furni to their places: {} of {count}", index + 1));
            self.settle(*id, furni).await;
        }
        for check in 1..=self.plan.checks {
            self.hand.sleep(SETTLING_MS).await;
            self.refresh().await;
            let is_wrong = |(id, furni): &&(i32, &PresetFurni)| self.seen(*id).is_some_and(|seen| self.is_wrong(furni, seen));
            let wrong: Vec<_> = known.iter().filter(is_wrong).copied().collect();
            let count = wrong.len();
            self.note(Weight::Title, format!("Check {check}: {count} furni are not as they should"));
            self.warn_of_all(&wrong).await;
            if wrong.is_empty() {
                break;
            }
            self.forget_orders();
            self.is_checking = true;
            for (index, (id, furni)) in wrong.iter().enumerate() {
                self.hand.say(format!("Checking the places: {} of {count}", index + 1));
                self.settle(*id, furni).await;
            }
        }
        self.return_tiles().await;
        self.hand.sleep(SETTLING_MS).await;
        self.refresh().await;
        let is_elsewhere = |(id, furni): &&(i32, &PresetFurni)| self.seen(*id).is_some_and(|seen| seen.place != self.target(furni));
        let elsewhere: Vec<_> = known.iter().filter(is_elsewhere).copied().collect();
        self.warn_of_all(&elsewhere).await;
        let is_uneven = |(id, furni): &&(i32, &PresetFurni)| {
            self.seen(*id).is_some_and(|seen| seen.place == self.target(furni) && self.is_uneven(furni, seen))
        };
        let uneven: Vec<_> = known.iter().filter(is_uneven).copied().collect();
        self.warn_of_all(&uneven).await;
        (self.counts.misplaced, self.counts.uneven) = (elsewhere.len(), uneven.len());
    }
}
