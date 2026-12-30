//! A preset, and the text other tools for presets write and read: JSON.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};

use crate::accents::{repair, repaired};
use crate::dialogs::{are_whole, is_dialog};
use crate::labels::{Label, is_label};
use crate::script::Hand;
use crate::walls::Hung;
use crate::wired::WiredKind;

const WIDEST: i32 = 256;
const HIGHEST: f64 = 10_000.0;
/// In pixels, from where the preset begins.
const FURTHEST_ON_A_WALL: i32 = 1 << 20;
/// How much of a text is read or written before the client goes on with its own work.
const AT_ONCE: usize = 3 << 10;
/// How many furni are checked before a rest.
const CHECKED_AT_ONCE: usize = 100;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preset {
    pub furni: Vec<PresetFurni>,
    pub wired: Wireds,
    pub bindings: Vec<Binding>,
    pub ads_backgrounds: Vec<AdsBackground>,
    pub recolorables: Vec<Recolorable>,
    pub dialogs: Vec<Dialog>,
    pub labels: Vec<Labelled>,
    pub walls: Vec<Hung>,
    /// The tile of the room where it was saved from. The areas of the wired are counted from the corner of that room.
    pub origin: Option<Spot>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetFurni {
    pub id: i32,
    #[serde(default)]
    pub name: String,
    pub class_name: String,
    pub location: Location,
    pub rotation: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub x: i32,
    pub y: i32,
    pub z: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wireds {
    pub conditions: Vec<WiredBox>,
    pub effects: Vec<WiredBox>,
    pub triggers: Vec<WiredBox>,
    pub addons: Vec<WiredBox>,
    pub selectors: Vec<WiredBox>,
    pub variables: Vec<WiredBox>,
    /// The number each variable had in the room it was saved in, by its name.
    pub variables_map: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WiredBox {
    pub wired_id: i32,
    pub options: Vec<i32>,
    pub config: String,
    pub items: Vec<i32>,
    pub second_items: Vec<i32>,
    pub furni_sources: Vec<i32>,
    pub user_sources: Vec<i32>,
    pub variable_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantifier: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inverse: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variable_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
}

/// How a furni has to be while the settings of a wired are saved: the wired remembers it so.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    pub furni_id: i32,
    pub wired_id: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Spot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AdsBackground {
    pub furni_id: i32,
    pub image_url: String,
    pub offset_x: String,
    pub offset_y: String,
    pub offset_z: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Recolorable {
    pub furni_id: i32,
    pub red: String,
    pub green: String,
    pub blue: String,
}

/// A window that the wired show, with its settings as they travel.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Dialog {
    pub furni_id: i32,
    pub settings: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Labelled {
    pub furni_id: i32,
    pub label: Label,
}

impl Wireds {
    pub fn of(&self, kind: WiredKind) -> &[WiredBox] {
        match kind {
            WiredKind::Trigger => &self.triggers,
            WiredKind::Action => &self.effects,
            WiredKind::Condition => &self.conditions,
            WiredKind::Addon => &self.addons,
            WiredKind::Selector => &self.selectors,
            WiredKind::Variable => &self.variables,
        }
    }

    pub fn of_mut(&mut self, kind: WiredKind) -> &mut Vec<WiredBox> {
        match kind {
            WiredKind::Trigger => &mut self.triggers,
            WiredKind::Action => &mut self.effects,
            WiredKind::Condition => &mut self.conditions,
            WiredKind::Addon => &mut self.addons,
            WiredKind::Selector => &mut self.selectors,
            WiredKind::Variable => &mut self.variables,
        }
    }

    pub fn count(&self) -> usize {
        WiredKind::ALL.map(|kind| self.of(kind).len()).iter().sum()
    }
}

impl Preset {
    pub fn size(&self) -> (i32, i32) {
        let furthest = |of: fn(&Location) -> i32| {
            let ends = self.furni.iter().map(|furni| of(&furni.location) + 1);
            ends.max().unwrap_or(0)
        };
        (furthest(|at| at.x), furthest(|at| at.y))
    }

    /// The wired, the windows that they show and the labels.
    pub fn count_wired(&self) -> usize {
        self.wired.count() + self.dialogs.len() + self.labels.len()
    }

    pub fn colour_of(&self, furni_id: i32) -> Option<[u8; 3]> {
        let mut colours = self.recolorables.iter();
        let colour = colours.find(|colour| colour.furni_id == furni_id)?;
        let part = |text: &str| text.trim().parse::<u8>().ok();
        Some([part(&colour.red)?, part(&colour.green)?, part(&colour.blue)?])
    }

    /// What was written by hand or by another tool can have two furni with the same number, or the settings of a wired that is
    /// not one.
    fn checked(mut self) -> Result<Self, ReadError> {
        let is_near = |furni: &PresetFurni| {
            let Location { x, y, z } = furni.location;
            (0..WIDEST).contains(&x) && (0..WIDEST).contains(&y) && z.abs() < HIGHEST
        };
        if let Some(furni) = self.furni.iter().find(|furni| !is_near(furni)) {
            return Err(ReadError::TooFar(furni.class_name.clone()));
        }
        let is_far = |hung: &&Hung| [hung.along, hung.depth, hung.height].iter().any(|far| far.unsigned_abs() > FURTHEST_ON_A_WALL as u32);
        if let Some(hung) = self.walls.iter().find(is_far) {
            return Err(ReadError::TooFar(hung.class_name.clone()));
        }
        self.repair_texts();
        let ids = self.furni.iter().map(|furni| furni.id);
        let mut free = ids.max().unwrap_or_default();
        let mut seen = HashSet::new();
        for furni in &mut self.furni {
            if !seen.insert(furni.id) {
                free = free.saturating_add(1);
                furni.id = free;
            }
        }
        let kind_of = |furni: &PresetFurni| Some((furni.id, WiredKind::of(&furni.class_name)?));
        let kinds: HashMap<i32, WiredKind> = self.furni.iter().filter_map(kind_of).collect();
        for kind in WiredKind::ALL {
            let is_one = |wired: &WiredBox| kinds.get(&wired.wired_id) == Some(&kind);
            self.wired.of_mut(kind).retain(is_one);
        }
        let those = |is_one: fn(&str) -> bool| {
            let furni = self.furni.iter().filter(|furni| is_one(&furni.class_name));
            furni.map(|furni| furni.id).collect::<HashSet<_>>()
        };
        let (shown, written) = (those(is_dialog), those(is_label));
        self.dialogs.retain(|dialog| shown.contains(&dialog.furni_id) && are_whole(&dialog.settings));
        self.labels.retain(|label| written.contains(&label.furni_id));
        Ok(self)
    }
}

impl Preset {
    fn repair_texts(&mut self) {
        self.furni.iter_mut().for_each(|furni| repair(&mut furni.name));
        for kind in WiredKind::ALL {
            self.wired.of_mut(kind).iter_mut().for_each(|wired| repair(&mut wired.config));
        }
        let known = std::mem::take(&mut self.wired.variables_map);
        self.wired.variables_map = known.into_iter().map(|(name, id)| (repaired(&name), id)).collect();
    }

    /// The name of one of its variables, or its number when it has none.
    pub fn variable_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.wired.variables_map.iter().find(|(_, known)| *known == id).map_or(id, |(name, _)| name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    NotAPreset,
    TooFar(String),
}

/// Reads a long text little by little, because a plugin that works too long in one go is paused.
struct Reader<'a> {
    hand: &'a Hand,
    text: &'a str,
    at: usize,
    rested: usize,
}

impl Reader<'_> {
    /// What comes after the blanks.
    fn next(&mut self) -> Option<u8> {
        let left = self.text.as_bytes().get(self.at..)?;
        let blanks = left.iter().position(|byte| !byte.is_ascii_whitespace())?;
        self.at += blanks;
        Some(left[blanks])
    }

    fn take(&mut self, wanted: u8) -> Result<(), ReadError> {
        let is_there = self.next() == Some(wanted);
        self.at += 1;
        is_there.then_some(()).ok_or(ReadError::NotAPreset)
    }

    /// Whether there is another one before the end of a list or an object.
    fn goes_on(&mut self, end: u8, is_first: bool) -> Result<bool, ReadError> {
        match self.next() {
            Some(byte) if byte == end => {
                self.at += 1;
                Ok(false)
            }
            Some(b',') if !is_first => {
                self.at += 1;
                Ok(true)
            }
            Some(_) if is_first => Ok(true),
            _ => Err(ReadError::NotAPreset),
        }
    }

    fn read<T: DeserializeOwned>(&mut self) -> Result<T, ReadError> {
        let left = self.text.get(self.at..).ok_or(ReadError::NotAPreset)?;
        let mut values = serde_json::Deserializer::from_str(left).into_iter();
        let value = values.next().and_then(Result::ok).ok_or(ReadError::NotAPreset)?;
        self.at += values.byte_offset();
        Ok(value)
    }

    fn key(&mut self) -> Result<String, ReadError> {
        let key = self.read()?;
        self.take(b':')?;
        Ok(key)
    }

    async fn list<T: DeserializeOwned>(&mut self) -> Result<Vec<T>, ReadError> {
        let mut all = Vec::new();
        self.take(b'[')?;
        while self.goes_on(b']', all.is_empty())? {
            all.push(self.read()?);
            if self.at - self.rested > AT_ONCE {
                self.rested = self.at;
                self.hand.rest().await;
            }
        }
        Ok(all)
    }

    async fn wired(&mut self) -> Result<Wireds, ReadError> {
        let (mut wired, mut is_first) = (Wireds::default(), true);
        self.take(b'{')?;
        while self.goes_on(b'}', std::mem::take(&mut is_first))? {
            match self.key()?.as_str() {
                "conditions" => wired.conditions = self.list().await?,
                "effects" => wired.effects = self.list().await?,
                "triggers" => wired.triggers = self.list().await?,
                "addons" => wired.addons = self.list().await?,
                "selectors" => wired.selectors = self.list().await?,
                "variables" => wired.variables = self.list().await?,
                "variables_map" => wired.variables_map = self.read()?,
                _ => _ = self.read::<IgnoredAny>()?,
            }
        }
        Ok(wired)
    }

    async fn preset(&mut self) -> Result<Preset, ReadError> {
        let (mut preset, mut is_first) = (Preset::default(), true);
        self.take(b'{')?;
        while self.goes_on(b'}', std::mem::take(&mut is_first))? {
            match self.key()?.as_str() {
                "furni" => preset.furni = self.list().await?,
                "wired" => preset.wired = self.wired().await?,
                "bindings" => preset.bindings = self.list().await?,
                "adsBackgrounds" => preset.ads_backgrounds = self.list().await?,
                "recolorables" => preset.recolorables = self.list().await?,
                "dialogs" => preset.dialogs = self.list().await?,
                "labels" => preset.labels = self.list().await?,
                "wallItems" => preset.walls = self.list().await?,
                "origin" => preset.origin = self.read()?,
                _ => _ = self.read::<IgnoredAny>()?,
            }
        }
        if preset.furni.is_empty() && preset.walls.is_empty() {
            return Err(ReadError::NotAPreset);
        }
        let pieces = preset.furni.len() / CHECKED_AT_ONCE;
        self.hand.rest_after(pieces).await;
        let checked = preset.checked();
        self.hand.rest_after(pieces).await;
        checked
    }
}

pub async fn read(hand: Hand, text: String) -> Result<Preset, ReadError> {
    Reader { hand: &hand, text: &text, at: 0, rested: 0 }.preset().await
}

struct Writer<'a> {
    hand: &'a Hand,
    text: String,
    rested: usize,
}

impl Writer<'_> {
    fn put(&mut self, value: &impl Serialize) {
        self.text += &serde_json::to_string(value).unwrap_or_default();
    }

    async fn list<T: Serialize>(&mut self, key: &str, all: &[T]) {
        self.text += &format!("\"{key}\":[");
        for (index, one) in all.iter().enumerate() {
            self.text += if index > 0 { ",\n" } else { "\n" };
            self.put(one);
            if self.text.len() - self.rested > AT_ONCE {
                self.rested = self.text.len();
                self.hand.rest().await;
            }
        }
        self.text += "]";
    }
}

pub async fn write(hand: Hand, preset: &Preset) -> String {
    let mut writer = Writer { hand: &hand, text: "{".into(), rested: 0 };
    writer.list("furni", &preset.furni).await;
    writer.text += ",\"wired\":{";
    for (key, kind) in [
        ("conditions", WiredKind::Condition),
        ("effects", WiredKind::Action),
        ("triggers", WiredKind::Trigger),
        ("addons", WiredKind::Addon),
        ("selectors", WiredKind::Selector),
        ("variables", WiredKind::Variable),
    ] {
        writer.list(key, preset.wired.of(kind)).await;
        writer.text += ",";
    }
    writer.text += "\"variables_map\":";
    writer.put(&preset.wired.variables_map);
    writer.text += "},";
    writer.list("bindings", &preset.bindings).await;
    writer.text += ",";
    writer.list("adsBackgrounds", &preset.ads_backgrounds).await;
    if !preset.recolorables.is_empty() {
        writer.text += ",";
        writer.list("recolorables", &preset.recolorables).await;
    }
    if !preset.dialogs.is_empty() {
        writer.text += ",";
        writer.list("dialogs", &preset.dialogs).await;
    }
    if !preset.labels.is_empty() {
        writer.text += ",";
        writer.list("labels", &preset.labels).await;
    }
    if !preset.walls.is_empty() {
        writer.text += ",";
        writer.list("wallItems", &preset.walls).await;
    }
    if let Some(origin) = &preset.origin {
        writer.text += ",\"origin\":";
        writer.put(origin);
    }
    writer.text += "}";
    writer.text
}

#[cfg(test)]
pub mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::script::tests::finish;

    pub fn read_now(text: &str) -> Result<Preset, ReadError> {
        let text = text.to_owned();
        finish(|hand| read(hand, text))
    }

    pub fn write_now(preset: &Preset) -> String {
        let preset = Rc::new(preset.clone());
        finish(|hand| async move { write(hand, &preset).await })
    }

    const SMALL: &str = r#"{ "version": {"a": [1, "}"]}, "furni": [
        {"id": 1, "name": "c[0]", "className": "chair", "location": {"x": 0, "y": 2, "z": 0.5}, "rotation": 2, "state": "1"},
        {"id": 1, "className": "wf_trg_enter_room", "location": {"x": 3, "y": 0, "z": 0}, "rotation": 0}],
        "wired": {"triggers": [{"wiredId": 2, "config": "a \"b\", [c"}, {"wiredId": 1}], "variables_map": {"x": "9"}}}"#;

    #[test]
    fn a_text_of_another_tool_is_read_and_put_in_order() {
        let preset = read_now(SMALL).unwrap();
        assert_eq!((preset.furni[1].id, preset.size()), (2, (4, 3)), "the second one with the same number has another");
        assert_eq!(preset.wired.triggers.len(), 1, "a chair has no settings of a wired");
        assert_eq!(preset.wired.triggers[0].config, "a \"b\", [c");
        assert_eq!(preset.wired.variables_map["x"], "9");
        assert_eq!(read_now(&write_now(&preset)).unwrap(), preset);
    }

    #[test]
    fn what_is_not_a_preset_is_refused_wherever_it_is_cut() {
        for cut in (0..SMALL.len()).filter(|cut| SMALL.is_char_boundary(*cut)) {
            assert_eq!(read_now(&SMALL[..cut]), Err(ReadError::NotAPreset), "{cut}");
        }
        for text in ["[]", "{}", "hello", "{\"furni\": []}", "{\"furni\": 3}", "{\"furni\" [}", "\"\\"] {
            assert_eq!(read_now(text), Err(ReadError::NotAPreset), "{text}");
        }
        let far = SMALL.replace("\"x\": 3", "\"x\": 3000");
        assert_eq!(read_now(&far), Err(ReadError::TooFar("wf_trg_enter_room".into())));
    }

    #[test]
    fn a_long_preset_is_read_and_written_little_by_little() {
        let one = |id| PresetFurni { id, class_name: "chair".into(), name: "c".repeat(200), ..PresetFurni::default() };
        let preset = Preset { furni: (1..2_000).map(one).collect(), ..Preset::default() };
        let text = write_now(&preset);
        assert!(text.len() > 8 * AT_ONCE);
        assert_eq!(read_now(&text).unwrap(), preset);
    }
}
