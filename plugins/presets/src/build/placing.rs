use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use super::builder::{Builder, is_stackable};
use crate::format::PresetFurni;
use crate::look::{Dress, Place, recolorable};
use crate::script::{Order, Weight};
use crate::stock::{Source, Supply, supply};

/// How long one that was just asked for can take to leave the inventory.
const LEAVES_MS: f64 = 2_000.0;
const LOOK_AGAIN_MS: f64 = 60.0;
const LAST_ONES_MS: f64 = 4_000.0;
const FULL_MS: f64 = 1_500.0;
const MOST_REFUSED: usize = 20;
const AFTER_LENT_MS: f64 = 230.0;
const AFTER_OWNED_MS: f64 = 150.0;
const TRIGGER: &str = "wf_trg_";
const CALM_MS: f64 = 1_000.0;
const SLOWER_MS: f64 = 50.0;
const SLOWEST_MS: f64 = 500.0;
/// How many times what the hotel did not place is asked for again.
const ROUNDS: usize = 3;
/// With this many asked for and none in the room, the hotel does not give that block.
const SURELY_REFUSED: usize = 3;
const PAINTED_AT_ONCE: usize = 50;
const PAINTING_MS: f64 = 700.0;

/// The furni of the preset that were asked for, by their tile and their class, until the hotel puts them there.
type Expected = HashMap<(i32, i32, String), VecDeque<i32>>;

impl Builder {
    fn meet(&mut self, expected: &mut Expected) {
        let added = self.hand.heard(|heard| std::mem::take(&mut heard.added));
        for added in added {
            let key = (added.at.0, added.at.1, added.class);
            if let Some(number) = expected.get_mut(&key).and_then(VecDeque::pop_front) {
                self.real.insert(number, added.id);
                self.refused = 0;
                self.note(Weight::Detail, format!("in the room: {}", self.title(&key.2, added.id)));
            }
        }
        for why in self.hand.heard(|heard| std::mem::take(&mut heard.refusals)) {
            self.note(Weight::Trouble, format!("The hotel refuses it: {why}"));
            self.refused += 1;
        }
        self.counts.is_full = self.hand.heard(|heard| heard.is_full);
    }

    async fn calm_down(&mut self) {
        if self.hand.heard(|heard| std::mem::take(&mut heard.is_too_fast)) {
            self.slower_ms = (self.slower_ms + SLOWER_MS).min(SLOWEST_MS);
            self.hand.sleep(CALM_MS).await;
        }
    }

    async fn meet_the_last(&mut self, expected: &mut Expected) {
        let end = self.hand.now() + if self.takes_no_more() { FULL_MS } else { LAST_ONES_MS };
        while expected.values().any(|waiting| !waiting.is_empty()) && self.hand.now() < end {
            let left = end - self.hand.now();
            self.hand.hear(left, |heard| (!heard.added.is_empty()).then_some(())).await;
            self.meet(expected);
        }
    }

    /// What never left the inventory can be placed again.
    fn take_back(&mut self) {
        let gone: HashSet<i32> = self.hand.heard(|heard| std::mem::take(&mut heard.gone)).into_iter().collect();
        for (class, item) in std::mem::take(&mut self.sent) {
            if !gone.contains(&item) {
                self.plan.shelf.entry(class).or_default().push_back(item);
            }
        }
    }

    fn drop_place(&self, furni: &PresetFurni) -> Place {
        if !is_stackable(&furni.class_name) {
            return self.target(furni);
        }
        let (x, y) = if furni.class_name.starts_with(TRIGGER) { self.yard.triggers } else { self.yard.pile };
        Place { x, y, direction: 0 }
    }

    /// The blocks that the hotel does not give are placed from now on as the ones that can be painted.
    fn swap_refused(&mut self, lost: &HashSet<i32>, is_asked_twice: bool) {
        let preset = self.plan.preset.clone();
        let mut classes: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
        for furni in &preset.furni {
            let (count, has_come) = classes.entry(&furni.class_name).or_default();
            *count += usize::from(lost.contains(&furni.id));
            *has_come |= self.real.contains_key(&furni.id);
        }
        for (class, (count, has_come)) in classes {
            let is_refused = count > 0 && (is_asked_twice || (count >= SURELY_REFUSED && !has_come));
            if !is_refused || !self.plan.source.uses_club() || self.swaps.contains_key(class) {
                continue;
            }
            let other = recolorable(class).and_then(|class| self.kind(&class)).filter(|kind| kind.is_lent);
            let colour = self.kind(class).filter(|kind| kind.is_lent).and_then(|kind| kind.colour);
            let Some(swap) = other.map(|kind| kind.class.clone()).zip(colour) else { continue };
            self.note(Weight::Trouble, format!("The hotel does not give it, so the recolourable one is used: {}", self.name(class)));
            self.swaps.insert(class.to_owned(), swap);
        }
    }

    async fn place_again(&mut self, expected: &mut Expected) -> Result<(), String> {
        let preset = self.plan.preset.clone();
        for round in 0..ROUNDS {
            let lost: HashSet<i32> = std::mem::take(expected).into_values().flatten().collect();
            if lost.is_empty() {
                break;
            }
            self.take_back();
            let count = lost.len();
            self.note(Weight::Title, format!("Trying again {count} furni that the hotel did not place"));
            self.swap_refused(&lost, round > 0);
            // Perhaps the others were asked for too fast.
            if preset.furni.iter().any(|furni| lost.contains(&furni.id) && !self.swaps.contains_key(&furni.class_name)) {
                self.slower_ms = SLOWEST_MS;
            }
            for furni in preset.furni.iter().filter(|furni| lost.contains(&furni.id)) {
                self.drop_one(furni, self.drop_place(furni), expected).await?;
            }
            self.meet_the_last(expected).await;
            if self.takes_no_more() {
                break;
            }
        }
        Ok(())
    }

    fn takes_no_more(&self) -> bool {
        self.counts.is_full || self.counts.is_refused
    }

    /// Puts on the shelf the next furni of this class of a large inventory.
    async fn fetch(&mut self, class: &str) {
        let is_lent = self.kind(class).is_some_and(|kind| kind.is_lent);
        let is_wanted = match self.plan.source {
            Source::InventoryFirst | Source::OnlyInventory => true,
            Source::ClubFirst => !is_lent,
            Source::OnlyClub => false,
        };
        if !self.plan.asks_inventory || !is_wanted || self.plan.shelf.get(class).is_some_and(|items| !items.is_empty()) {
            return;
        }
        let end = self.hand.now() + LEAVES_MS;
        while let Some(item) = self.hand.first_owned(class).await {
            // Until the hotel takes away the one before, that one is still the first.
            if self.hand.now() >= end || !self.sent.iter().any(|(_, sent)| *sent == item) {
                self.plan.shelf.entry(class.to_owned()).or_default().push_back(item);
                break;
            }
            self.hand.sleep(LOOK_AGAIN_MS).await;
        }
    }

    async fn drop_one(&mut self, furni: &PresetFurni, place: Place, expected: &mut Expected) -> Result<(), String> {
        let class = furni.class_name.as_str();
        let (kind, name) = (self.kind(class).cloned(), self.name(class));
        self.fetch(class).await;
        let source = self.plan.source;
        let supplied = kind.and_then(|kind| {
            let found = supply(source, kind.is_lent, self.plan.shelf.get_mut(class))?;
            Some((kind.class, found))
        });
        let Some((kind, found)) = supplied else {
            self.note(Weight::Trouble, format!("Missing, there is none left: {name}"));
            let is_allowed = self.plan.skips_missing;
            return if is_allowed { Ok(()) } else { Err(format!("Stopped: there is no \"{name}\" left to place.")) };
        };
        let Place { x, y, .. } = place;
        let mut asked = class.to_owned();
        match found {
            Supply::Owned(item) => {
                self.note(Weight::Line, format!("Dropping from the inventory at {x}, {y}: {name}"));
                self.hand.send(Order::PlaceOwned { item, place });
                self.sent.push((class.to_owned(), item));
            }
            Supply::Lent => {
                self.note(Weight::Line, format!("Dropping from Builders Club at {x}, {y}: {name}"));
                let (kind, colour) = match self.swaps.get(class) {
                    Some((other, colour)) => (other.clone(), Some(*colour)),
                    None => (kind, self.plan.preset.colour_of(furni.id)),
                };
                self.colours.extend(colour.map(|colour| (furni.id, colour)));
                asked = kind.to_string();
                self.hand.send(Order::PlaceLent { class: kind, place, colour });
            }
        }
        expected.entry((x, y, asked)).or_default().push_back(furni.id);
        let usual = if matches!(found, Supply::Lent) { AFTER_LENT_MS } else { AFTER_OWNED_MS };
        self.hand.sleep(self.plan.pace.placing.map_or(usual, f64::from) + self.slower_ms).await;
        self.meet(expected);
        self.calm_down().await;
        Ok(())
    }

    pub async fn place_all(&mut self) -> Result<(), String> {
        let preset = self.plan.preset.clone();
        let mut expected = Expected::default();
        let (loose, fixed): (Vec<_>, Vec<_>) = preset.furni.iter().partition(|furni| is_stackable(&furni.class_name));
        let count = preset.furni.len();
        self.note(Weight::Title, format!("Placing {count} furni. {} of them go straight to their place", fixed.len()));
        for (index, furni) in fixed.iter().enumerate() {
            if self.takes_no_more() {
                break;
            }
            self.hand.say(format!("Placing the furni: {} of {count}", index + 1));
            self.drop_one(furni, self.drop_place(furni), &mut expected).await?;
        }
        let (x, y) = self.yard.pile;
        self.put_tile(0, Place { x, y, direction: 0 }).await;
        self.refused = 0;
        for (index, furni) in loose.iter().enumerate() {
            if self.takes_no_more() {
                break;
            }
            let done = fixed.len() + index + 1;
            self.hand.say(format!("Placing the furni: {done} of {count}"));
            self.drop_one(furni, self.drop_place(furni), &mut expected).await?;
            self.counts.is_refused = self.refused >= MOST_REFUSED;
        }
        self.meet_the_last(&mut expected).await;
        if !self.takes_no_more() {
            self.place_again(&mut expected).await?;
        }
        let is_swapped = |furni: &&PresetFurni| self.swaps.contains_key(&furni.class_name) && self.colours.contains_key(&furni.id);
        self.counts.swapped = preset.furni.iter().filter(is_swapped).filter(|furni| self.real.contains_key(&furni.id)).count();
        self.finish_placing(expected.values().map(VecDeque::len).sum())?;
        self.refresh().await;
        Ok(())
    }

    fn finish_placing(&self, lost: usize) -> Result<(), String> {
        let (placed, count) = (self.real.len(), self.plan.preset.furni.len());
        self.note(Weight::Line, format!("{placed} of {count} furni are in the room"));
        if self.takes_no_more() {
            let (told, stopped) = if self.counts.is_full {
                (
                    "The room is full, no more furni are placed",
                    format!("Stopped: the room is full. {placed} of {count} furni were placed and stay in the room."),
                )
            } else {
                (
                    "The hotel keeps refusing the furni, no more are placed",
                    format!("Stopped: the hotel keeps refusing the furni. {placed} of {count} furni were placed and stay in the room."),
                )
            };
            self.note(Weight::Trouble, told);
            if !self.plan.skips_missing {
                return Err(stopped);
            }
        }
        if lost > 0 {
            self.note(Weight::Trouble, format!("{lost} furni were asked for and never came"));
            if !self.plan.skips_missing {
                return Err(format!("Stopped: the hotel did not place {lost} furni. Those already placed stay in the room."));
            }
        }
        Ok(())
    }

    /// The furni of the room that do not have their colour.
    async fn unpainted(&self, painted: &[(i32, [u8; 3])]) -> Vec<(i32, [u8; 3])> {
        let mut unpainted = Vec::new();
        for some in painted.chunks(PAINTED_AT_ONCE) {
            let dress = self.hand.look_at_dress(some.iter().map(|(id, _)| *id).collect()).await;
            unpainted.extend(some.iter().filter(|(id, colour)| dress.get(id) != Some(&Dress::Colour(*colour))));
        }
        unpainted
    }

    /// The client leaves out the colour of a block when it does not have its pictures yet, so it is painted later.
    pub async fn paint_all(&mut self) {
        let mut painted: Vec<_> = self.colours.iter().filter_map(|(furni, colour)| Some((*self.real.get(furni)?, *colour))).collect();
        painted.sort_unstable();
        let unpainted = self.unpainted(&painted).await;
        if unpainted.is_empty() {
            return;
        }
        self.note(Weight::Line, format!("Painting {} blocks", unpainted.len()));
        self.hand.say("Painting the blocks");
        for (id, colour) in &unpainted {
            self.hand.send(Order::Paint { id: *id, colour: *colour });
            self.hand.sleep(self.plan.pace.moving.into()).await;
        }
        self.hand.sleep(PAINTING_MS).await;
        let left = self.unpainted(&unpainted).await.len();
        if left > 0 {
            self.note(Weight::Trouble, format!("{left} blocks have another colour"));
        }
    }

    pub async fn set_backgrounds(&self) {
        for ads in &self.plan.preset.ads_backgrounds {
            let Some(&id) = self.real.get(&ads.furni_id) else { continue };
            self.hand.say("Setting the backgrounds");
            self.note(Weight::Line, format!("Setting the background {id}"));
            let values = [("imageUrl", &ads.image_url), ("offsetX", &ads.offset_x), ("offsetY", &ads.offset_y), ("offsetZ", &ads.offset_z)];
            let values = values.map(|(key, value)| (key.to_owned(), value.clone())).to_vec();
            self.hand.send(Order::SetBackground { id, values });
            self.hand.sleep(self.plan.pace.moving.into()).await;
        }
    }
}
