use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::task::Poll;

use plugins::prelude::*;

mod accents;
mod area;
mod build;
mod capture;
mod files;
mod format;
mod journal;
mod letters;
mod library;
mod list;
mod look;
mod orders;
mod pack;
mod picking;
mod preview;
mod script;
mod settings;
mod stock;
mod waiting;
mod window;
mod wired;

use area::Area;
use build::{Plan, Report, build};
use capture::{Capture, Captured, capture};
use format::{Preset, ReadError};
use journal::Journal;
use library::{Library, Row, split, tidy, within};
use look::{Eyes, Kinds, recolorable};
use orders::carry_out;
use pack::{Model, pack, unpack};
use picking::{Goal, Outline, Picking};
use preview::{Block, Preview, blocks};
use script::{Added, Job, Note, Order, Saved, Weight};
use settings::Options;
use stock::{Need, needs, shelf};
use window::{Lists, Picker, Side, title_of};
use wired::{WiredKind, WiredSettings, read_variables};

const TICK: Duration = Duration::from_millis(50);
/// Nothing is read or built faster than this, and each step costs time that the client counts.
const SLOW_TICK: Duration = Duration::from_millis(100);
/// To go over the text of a file is work, and to understand it comes right after.
const TEXT_AT_ONCE: usize = 100_000;
/// For each so many furni of a preset there is a rest before it is kept.
const KEPT_AT_ONCE: usize = 100;
/// When the page was asleep for longer, the hotel had no time to answer either.
const LONGEST_TICK: Duration = Duration::from_secs(1);
const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// The last wired that were opened can still arrive for a moment.
const HUSH: Duration = Duration::from_secs(2);
const UNREAD: &str = "The list of your presets cannot be read. Their files stay as they are, and new presets are kept apart.";
/// The hotel has its own words for this question.
const CLUB_QUESTION: &str = "room.confirm.hide_room";
const CLUB_WORDS: &str = "While somebody else is here, furni of the Builders Club hide the room from others. Place them?";
/// The hotel hears ten messages of a plugin each second, and thirty after a pause. The rest would be lost.
const MESSAGES_A_SECOND: f64 = 9.5;
const MOST_AT_ONCE: f64 = 24.0;
/// The window for choosing a tile was closed when it has not been drawn for so long.
const CLOSED: Duration = Duration::from_millis(900);
const PLACEMENT: &str = "placement";
const FLOOR: i32 = 0;
const FRAME: Color = Color::of(0x41_8d_b0);

const BUSY: &str = "Something is still being done. Stop it first.";
const NO_ROOM: &str = "Go to a room first.";
const STOPPED: &str = "Stopped.";

/// A preset with all that the window says of it.
struct Opened {
    model: Model,
    kinds: Kinds,
    blocks: Vec<Block>,
}

/// A preset ready to be kept, and how long its text is.
struct Kept {
    packed: Vec<u8>,
    length: u64,
}

/// What some work ends with.
enum Outcome {
    Built(Result<Report, String>),
    /// With the length of its text.
    Captured(String, Result<(Captured, Kept), String>),
    /// One of the files that were left for it, with its length.
    Read(String, Result<(Preset, Kept), ReadError>),
    Opened(String, Option<Box<Opened>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Task {
    Building,
    Capturing,
    /// Reading a file, which has nothing to do with the room.
    Reading,
}

struct Work {
    task: Task,
    job: Job<Outcome>,
    clock_ms: f64,
    /// What waits until the hotel can hear more.
    waiting: VecDeque<Order>,
}

/// A furni of the Builders Club that waits until the player says yes: its page, its offer, its colour and its place.
type Waiting = (i32, i32, String, i32, i32, i32);

/// Whether the player lets the Builders Club hide the room.
#[derive(Default)]
enum Club {
    #[default]
    Unasked,
    Asked(String, Vec<Waiting>),
    Allowed,
}

/// The preset that is open in the window.
struct Chosen {
    name: String,
    model: Model,
    kinds: Kinds,
    needs: Vec<Need>,
    is_counted: bool,
}

#[plugin]
struct Presets {
    settings: Options,
    /// The tile where the furni are dropped in each room.
    drops: BTreeMap<i32, (i32, i32)>,
    open: BTreeSet<String>,
    #[skip]
    library: Library,
    #[skip]
    words: String,
    #[skip]
    new_name: String,
    #[skip]
    folder_name: String,
    /// Whether the name of a new folder is being written.
    #[skip]
    names_folder: bool,
    /// What the list shows.
    #[skip]
    rows: Vec<Row>,
    #[skip]
    lists: Lists,
    #[skip]
    preview: Preview,
    #[skip]
    side: Side,
    /// The question about deleting a preset, and which one.
    #[skip]
    deletes: Option<(String, String)>,
    #[skip]
    messages: f64,
    #[skip]
    refilled: Duration,
    #[skip]
    picker_drawn: Duration,
    #[skip]
    chosen: Option<Chosen>,
    /// The name of the one that is being read to show it.
    #[skip]
    opening: Option<String>,
    #[skip]
    said: Vec<String>,
    #[skip]
    journal: Journal,
    #[skip]
    eyes: Eyes,
    #[skip]
    work: Option<Work>,
    #[skip]
    timer: Timer,
    #[skip]
    ticked: Duration,
    #[skip]
    hushed: Duration,
    #[skip]
    club: Club,
    #[skip]
    picking: Option<Picking>,
    #[skip]
    pointer: Timer,
}

#[events]
impl Events for Presets {
    fn started(&mut self) {
        self.library = Library::open();
        self.messages = MOST_AT_ONCE;
        let titled = |file: String| title_of(&file).map(|title| (file, title));
        self.library.left = Storage.names().into_iter().filter_map(titled).collect();
        self.sort();
        let count = self.library.entries.len() + self.library.left.len();
        self.say(if self.library.is_unread { UNREAD.to_owned() } else { format!("{count} presets") });
    }

    fn settings_changed(&mut self) {
        self.count_again();
    }

    fn inventory_loaded(&mut self, loaded: &InventoryLoaded) {
        if loaded.part == Belongings::Furni {
            self.count_again();
        }
    }

    fn room_entered(&mut self) {
        self.count_again();
    }

    fn room_left(&mut self) {
        self.leave_picking();
        if let Some(mut work) = self.work.take_if(|work| work.is_in_room()) {
            // There is nothing to put back in another room.
            work.job.take_farewell();
            self.end_work(&work, vec!["Stopped: you left the room.".into()], true);
        }
    }

    fn click(&mut self, click: &mut Click) {
        if self.picking.is_none() || click.target == Target::Window {
            return;
        }
        click.cancel();
        let under = match &click.target {
            Target::Tile(tile) => Some(*tile),
            target => target.furni().and_then(|furni| furni.tile),
        };
        if let Some(tile) = click.tile.or(under) {
            self.pick(tile);
        }
    }

    fn right_click(&mut self, click: &mut RightClick) {
        if self.picking.is_some() && click.target != Target::Window {
            click.cancel();
            self.stop_picking();
        }
    }

    fn key_pressed(&mut self, press: &mut KeyPress) {
        if self.picking.is_some() && press.key == Key::Escape {
            press.cancel();
            self.stop_picking();
        }
    }

    fn furni_added(&mut self, added: &FurniAdded) {
        let Some(work) = self.work.as_ref().filter(|work| work.is_building()) else { return };
        let furni = &added.furni;
        if let Some(tile) = furni.tile.filter(|_| !furni.id.on_wall) {
            let added = Added { id: furni.id.number, class: furni.class.code.clone(), at: (tile.x, tile.y) };
            work.job.heard(|heard| heard.added.push_back(added));
        }
    }

    fn furni_gone(&mut self, gone: &FurniGone) {
        if let Some(work) = self.work.as_ref().filter(|work| work.is_building()) {
            work.job.heard(|heard| heard.gone.push(gone.furni.id));
        }
    }

    #[packets(
        Incoming::WiredFurniTrigger,
        Incoming::WiredFurniCondition,
        Incoming::WiredFurniAction,
        Incoming::WiredFurniAddon,
        Incoming::WiredFurniSelector,
        Incoming::WiredFurniVariable,
        Incoming::WiredSaveSuccess,
        Incoming::WiredValidationError,
        Incoming::WiredAllVariablesDiffs,
        Incoming::NotificationDialog,
        Incoming::BuildersClubPlacementWarning
    )]
    fn packet_in(&mut self, packet: &mut PacketIn) {
        if packet.name == Incoming::BuildersClubPlacementWarning {
            return self.hear_club(packet);
        }
        let kind = WiredKind::shown_by(packet.name);
        let Some(work) = self.work.as_ref().filter(|work| work.is_in_room()) else {
            if kind.is_some() && Clock.open_for() < self.hushed {
                packet.cancel();
            }
            return;
        };
        let is_for_us = match packet.name {
            _ if let Some(kind) = kind => {
                if let Some(settings) = WiredSettings::read(kind, packet.fields()) {
                    work.job.heard(|heard| heard.wired.insert(settings.id, (kind, settings)));
                }
                true
            }
            Incoming::WiredSaveSuccess => work.hear_saved(Saved::Well),
            Incoming::WiredValidationError => {
                let key = packet.read::<String>().unwrap_or_default();
                work.hear_saved(Saved::Refused(Hotel.text(&key).unwrap_or(key)))
            }
            Incoming::WiredAllVariablesDiffs => {
                if let Some((variables, is_last)) = read_variables(packet.fields()) {
                    work.job.heard(|heard| {
                        heard.variables.extend(variables);
                        heard.has_all_variables = is_last;
                    });
                }
                false
            }
            Incoming::NotificationDialog => work.is_building() && work.hear_dialog(packet),
            _ => false,
        };
        if is_for_us {
            packet.cancel();
        }
    }

    fn answered(&mut self, answer: &Answered) {
        if let Some((_, name)) = self.deletes.take_if(|(question, _)| *question == answer.question) {
            if answer.is_yes {
                self.delete(&name);
            }
            return;
        }
        let Club::Asked(question, waiting) = &mut self.club else { return };
        if *question != answer.question {
            return;
        }
        let waiting = std::mem::take(waiting);
        if answer.is_yes {
            self.club = Club::Allowed;
            self.messages -= waiting.len() as f64;
            waiting.into_iter().for_each(place_anyway);
        } else {
            self.stop();
        }
    }
}

fn place_anyway((page, offer, colour, x, y, direction): Waiting) {
    Outgoing::BuildersClubPlaceRoomItem.send((page, offer, colour, x, y, direction, true));
}

impl Work {
    fn is_building(&self) -> bool {
        self.task == Task::Building
    }

    fn is_in_room(&self) -> bool {
        self.task != Task::Reading
    }

    fn hear_saved(&self, saved: Saved) -> bool {
        self.job.heard(|heard| heard.saved = Some(saved));
        true
    }

    fn hear_dialog(&self, packet: &PacketIn) -> bool {
        let Some((kind, parameters)) = packet.read::<(String, Vec<(String, String)>)>() else { return false };
        if !kind.contains(PLACEMENT) {
            return false;
        }
        let told = parameters.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>();
        self.job.heard(|heard| heard.refuse(format!("{kind} {}", told.join(" "))));
        true
    }
}

impl Presets {
    /// The hotel asks about each furni of the Builders Club, and the player only once.
    fn hear_club(&mut self, packet: &mut PacketIn) {
        if !self.work.as_ref().is_some_and(|work| work.is_building()) {
            return;
        }
        let Some((FLOOR, waiting)) = packet.read::<(i32, Waiting)>() else { return };
        packet.cancel();
        match &mut self.club {
            Club::Allowed => {
                self.messages -= 1.0;
                place_anyway(waiting);
            }
            Club::Asked(_, all) => all.push(waiting),
            Club::Unasked => {
                let question = Hotel.text(CLUB_QUESTION).unwrap_or_else(|| CLUB_WORDS.into());
                Windows.confirm(&question);
                self.club = Club::Asked(question, vec![waiting]);
            }
        }
    }

    fn count_again(&mut self) {
        if let Some(chosen) = &mut self.chosen {
            chosen.is_counted = false;
        }
    }

    /// Tells it in the window.
    fn say(&mut self, line: impl Into<String>) {
        self.said = vec![line.into()];
    }

    /// Tells it also in a corner, because the window can be closed.
    fn tell(&mut self, lines: Vec<String>) {
        let told: Vec<String> = lines.iter().map(|line| Hotel.translate(line)).collect();
        Notifications.show(told.join(" "));
        self.said = lines;
    }

    fn sort(&mut self) {
        self.rows = self.library.rows(&self.open, &self.words);
    }

    fn choose(&mut self, name: &str) {
        self.names_folder = false;
        self.lists.show_needs_from_the_top();
        self.chosen = None;
        self.preview.clear();
        let (name, shelved) = (name.to_owned(), self.library.shelved(name));
        self.opening = Some(name.clone());
        let said = std::mem::take(&mut self.said);
        self.begin(Task::Reading, |hand| async move {
            hand.say(format!("Reading \"{name}\""));
            let packed = match shelved {
                Some(shelved) => shelved.take(&hand).await,
                None => None,
            };
            let model = match &packed {
                Some(packed) => Model::unpack(&hand, packed).await,
                None => None,
            };
            let Some(model) = model else { return Outcome::Opened(name, None) };
            let mut kinds = Kinds::default();
            kinds.learn_all(&hand, model.classes.iter().map(|(class, _)| &**class)).await;
            let blocks = blocks(&hand, &model, &kinds).await;
            Outcome::Opened(name, Some(Box::new(Opened { model, kinds, blocks })))
        });
        self.said = said;
        self.go_on();
    }

    fn move_to(&mut self, folder: &str) {
        let Some(from) = self.chosen.as_ref().map(|chosen| chosen.name.clone()) else { return };
        let written = within(folder, split(&from).1);
        let Some(to) = tidy(&written) else {
            return self.say("This name does not work: leave nothing empty between two /, and make it shorter.");
        };
        if to == from {
            return;
        }
        if !self.library.rename(&from, &to) {
            return self.say(format!("There is already a preset called \"{to}\"."));
        }
        let to = self.library.entry(&to).map_or(to, |entry| entry.name.clone());
        if let Some(chosen) = &mut self.chosen {
            chosen.name.clone_from(&to);
        }
        self.unfold(&to);
        let (folder, title) = split(&to);
        self.say(if folder.is_empty() {
            format!("\"{title}\" is moved out of its folder.")
        } else {
            format!("\"{title}\" is moved to the folder \"{folder}\".")
        });
    }

    fn ask_to_delete(&mut self) {
        if let Some(chosen) = &self.chosen {
            let question = Hotel.translate(format!("Do you want to delete \"{}\"? It does not come back.", chosen.name));
            Windows.confirm(&question);
            self.deletes = Some((question, chosen.name.clone()));
        }
    }

    fn delete(&mut self, name: &str) {
        if self.chosen.as_ref().is_some_and(|chosen| chosen.name == name) {
            self.chosen = None;
            self.preview.clear();
        }
        self.library.delete(name);
        self.library.delete_folder(split(name).0);
        self.sort();
        self.say(format!("\"{name}\" is deleted."));
    }

    /// Opens its folders.
    fn unfold(&mut self, name: &str) {
        self.open.extend(library::parents(split(name).0).map(str::to_owned));
        self.sort();
    }

    /// Asks for the inventory too, the first time.
    fn count_needs(&mut self) {
        let Some(chosen) = self.chosen.as_mut().filter(|chosen| !chosen.is_counted) else { return };
        chosen.is_counted = true;
        let source = self.settings.source;
        let kinds = if source.needs_inventory() { Inventory.kinds() } else { Vec::new() };
        let owned: HashMap<String, u32> = kinds.into_iter().map(|kind| (kind.class.code, kind.count)).collect();
        chosen.needs = needs(&chosen.model, &chosen.kinds, &owned, source);
    }

    fn missing(&self) -> usize {
        self.chosen.iter().flat_map(|chosen| &chosen.needs).map(|need| need.missing).sum()
    }

    fn trouble(&self) -> Option<&'static str> {
        if self.work.is_some() || self.picking.is_some() {
            Some(BUSY)
        } else if Room.info().is_none() {
            Some(NO_ROOM)
        } else {
            None
        }
    }

    fn build_trouble(&mut self) -> Option<&'static str> {
        if let Some(trouble) = self.trouble() {
            return Some(trouble);
        }
        if self.chosen.is_none() {
            return Some("Choose a preset first.");
        }
        if !Room.can_build() {
            return Some("You need the rights of the room to build in it.");
        }
        self.count_needs();
        if self.settings.source.needs_inventory() && !Inventory.is_loaded(Belongings::Furni) {
            return Some("Your inventory is still loading. Try again in a moment.");
        }
        let is_whole = self.missing() == 0 || self.settings.skips_missing;
        (!is_whole).then_some("Some furni are missing. They are the ones in red.")
    }

    fn drop_tile(&self) -> Option<(i32, i32)> {
        self.drops.get(&Room.info()?.id).copied()
    }

    fn pick_drop(&mut self) {
        match self.trouble() {
            Some(trouble) => self.say(trouble),
            None => self.begin_picking(Goal::Drop, Outline::default()),
        }
    }

    fn set_drop(&mut self, tile: Option<(i32, i32)>) {
        let Some(room) = Room.info() else { return };
        match tile {
            Some((x, y)) => {
                self.drops.insert(room.id, (x, y));
                self.say(format!("In this room the furni of a preset drop at {x}, {y}."));
            }
            None => {
                self.drops.remove(&room.id);
                self.say("In this room the furni of a preset drop on the first free floor.");
            }
        }
    }

    fn begin_picking(&mut self, goal: Goal, outline: Outline) {
        self.said.clear();
        self.picking = Some(Picking::new(goal, outline, self.eyes.floor()));
        self.pointer.every(LOOK_AGAIN, |plugin: &mut Self| {
            if Clock.open_for() > plugin.picker_drawn + CLOSED {
                return plugin.stop_picking();
            }
            if let Some(picking) = &mut plugin.picking {
                picking.follow(Pointer.tile());
            }
        });
        self.picker_drawn = Clock.open_for() + CLOSED;
        Self::PANEL.close();
        Self::PICKER.open();
    }

    fn leave_picking(&mut self) -> Option<Picking> {
        self.pointer.stop();
        self.picking.take().inspect(|picking| {
            picking.clear();
            Self::PICKER.close();
        })
    }

    fn stop_picking(&mut self) {
        if self.leave_picking().is_some() {
            self.say("Nothing was chosen.");
            Self::PANEL.open();
        }
    }

    fn pick(&mut self, tile: Tile) {
        let Some(area) = self.picking.as_mut().and_then(|picking| picking.click(tile)) else { return };
        let Some(picking) = self.leave_picking() else { return };
        match picking.goal {
            Goal::Root => self.begin_building((area.x, area.y)),
            Goal::Corners(name) => self.begin_capture(name, area),
            Goal::Drop => {
                self.set_drop(Some((area.x, area.y)));
                Self::PANEL.open();
            }
        }
    }

    fn begin<W: Future<Output = Outcome> + 'static>(&mut self, task: Task, work: impl FnOnce(script::Hand) -> W) {
        self.said.clear();
        self.club = Club::Unasked;
        self.ticked = Clock.open_for();
        let tick = if task == Task::Capturing { TICK } else { SLOW_TICK };
        self.work = Some(Work { task, job: Job::new(work), clock_ms: 0.0, waiting: VecDeque::new() });
        self.timer.automate(tick, Self::go_on);
    }

    fn begin_building(&mut self, root: (i32, i32)) {
        let Some(chosen) = &self.chosen else { return };
        let (name, shelved) = (chosen.name.clone(), self.library.shelved(&chosen.name));
        let mut kinds = chosen.kinds.clone();
        self.journal = Journal::default();
        self.lists.show_new_log();
        let room = Room.info().map_or(0, |room| room.id);
        let (furni, wired) = self.library.entry(&name).map_or((0, 0), |entry| (entry.furni, entry.wired));
        let mut first = vec![(Weight::Title, format!("Building in the room {room}: {furni} furni, {wired} wired. {name}"))];
        for need in chosen.needs.iter().filter(|need| need.missing > 0) {
            let Need { class, name, wanted, missing } = need;
            first.push((Weight::Trouble, format!("{missing} of {wanted} are missing: {name} ({class})")));
        }
        for (weight, text) in first {
            self.journal.add(&Note { weight, text });
        }
        let settings = &self.settings;
        let (source, root, drop) = (settings.source, root, self.drop_tile());
        let (skips_missing, sets_wired) = (settings.skips_missing, settings.sets_wired);
        let (tile, pace, checks) = (settings.tile, settings.pace(), settings.checks);
        self.side = Side::Log;
        self.begin(Task::Building, |hand| async move {
            hand.say(format!("Reading \"{name}\""));
            let packed = match shelved {
                Some(shelved) => shelved.take(&hand).await,
                None => None,
            };
            let preset = match &packed {
                Some(packed) => unpack(&hand, packed).await,
                None => None,
            };
            let Some(preset) = preset else { return Outcome::Built(Err(format!("\"{name}\" cannot be read."))) };
            hand.rest().await;
            kinds.learn_all(&hand, build::STACKING_TILES).await;
            if source.uses_club() {
                let classes: BTreeSet<_> = preset.furni.iter().filter_map(|furni| recolorable(&furni.class_name)).collect();
                kinds.learn_all(&hand, classes.iter().map(String::as_str)).await;
            }
            let look = hand.look().await;
            hand.rest().await;
            kinds.learn_all(&hand, look.furni.values().map(|furni| &*furni.class)).await;
            hand.rest().await;
            let shelf = if source.needs_inventory() { shelf() } else { Some(HashMap::new()) };
            let (asks_inventory, shelf) = (shelf.is_none(), shelf.unwrap_or_default());
            hand.rest().await;
            let (preset, kinds, may_wire) = (Rc::new(preset), Rc::new(kinds), Wired.can_edit());
            let plan =
                Plan { preset, kinds, shelf, asks_inventory, source, root, drop, skips_missing, may_wire, sets_wired, tile, pace, checks };
            Outcome::Built(build(hand, plan).await)
        });
        Self::PANEL.open();
    }

    fn begin_capture(&mut self, name: String, area: Area) {
        let order = Capture { area, may_read_wired: Wired.can_edit() };
        self.begin(Task::Capturing, |hand| async {
            let packer = hand.clone();
            let captured = match capture(hand.clone(), order).await {
                Ok(captured) => {
                    let length = format::write(hand, &captured.preset).await.len() as u64;
                    let packed = pack(&packer, &captured.preset).await;
                    packer.rest_after(captured.preset.furni.len() / KEPT_AT_ONCE).await;
                    Ok((captured, Kept { packed, length }))
                }
                Err(why) => Err(why),
            };
            Outcome::Captured(name, captured)
        });
        Self::PANEL.open();
    }

    /// The name for a new preset, when it can be saved.
    fn name_to_save(&mut self) -> Option<String> {
        let Some(name) = tidy(&self.new_name) else {
            self.say(if self.new_name.trim().is_empty() {
                "Write the name of the new preset first."
            } else {
                "This name does not work: leave nothing empty between two /, and make it shorter."
            });
            return None;
        };
        let chosen = self.chosen.as_ref().map(|chosen| chosen.name.as_str());
        Some(self.library.destination(&name, chosen))
    }

    fn save_room(&mut self, is_whole: bool) {
        if let Some(trouble) = self.trouble() {
            return self.say(trouble);
        }
        let (Some(name), Some(room)) = (self.name_to_save(), Room.info()) else { return };
        if is_whole {
            self.begin_capture(name, Area { x: 0, y: 0, width: room.width, length: room.length });
        } else {
            self.begin_picking(Goal::Corners(name), Outline::default());
        }
    }

    /// Reads one of the files that were left for it, to keep it with the others and show it.
    fn read_left(&mut self, file: String, title: &str) {
        self.names_folder = false;
        self.lists.show_needs_from_the_top();
        self.chosen = None;
        self.preview.clear();
        self.opening = Some(title.to_owned());
        let line = format!("Reading \"{title}\"");
        self.begin(Task::Reading, |hand| async move {
            hand.say(line);
            let bytes = files::read(&file).unwrap_or_default();
            let length = bytes.len() as u64;
            hand.rest_after(bytes.len() / TEXT_AT_ONCE).await;
            let text = String::from_utf8(bytes).unwrap_or_else(|why| String::from_utf8_lossy(why.as_bytes()).into_owned());
            hand.rest().await;
            let read = match format::read(hand.clone(), text).await {
                Ok(preset) => {
                    let packed = pack(&hand, &preset).await;
                    hand.rest_after(preset.furni.len() / KEPT_AT_ONCE).await;
                    Ok((preset, Kept { packed, length }))
                }
                Err(why) => Err(why),
            };
            Outcome::Read(file, read)
        });
    }

    /// Sends what the hotel can hear now. It says whether nothing is left.
    fn send_waiting(&mut self) -> bool {
        let now = Clock.open_for();
        let passed = now.saturating_sub(std::mem::replace(&mut self.refilled, now));
        self.messages = (self.messages + passed.as_secs_f64() * MESSAGES_A_SECOND).min(MOST_AT_ONCE);
        let Some(work) = &mut self.work else { return true };
        while self.messages >= 1.0
            && let Some(order) = work.waiting.pop_front()
        {
            self.messages -= 1.0;
            carry_out(order);
        }
        work.waiting.is_empty()
    }

    fn go_on(&mut self) {
        let now = Clock.open_for();
        let passed = now.saturating_sub(std::mem::replace(&mut self.ticked, now)).min(LONGEST_TICK);
        if matches!(self.club, Club::Asked(..)) || self.lists.are_moving(now) {
            return;
        }
        // The time of the work stands still while the hotel cannot hear more, or it would think that nobody answers.
        if !self.send_waiting() {
            return;
        }
        let Some(work) = &mut self.work else { return self.timer.stop() };
        work.clock_ms += passed.as_secs_f64() * 1_000.0;
        let eyes = &mut self.eyes;
        let done = work.job.step(work.clock_ms, |wish| eyes.look(wish));
        for note in work.job.take_notes().iter().filter(|_| work.is_building()) {
            self.journal.add(note);
        }
        work.waiting.extend(work.job.take_orders());
        self.send_waiting();
        if let Poll::Ready(outcome) = done
            && let Some(work) = self.work.take()
        {
            self.finish(work, outcome);
        }
    }

    fn finish(&mut self, mut work: Work, outcome: Outcome) {
        match outcome {
            Outcome::Built(Ok(report)) => self.end_work(&work, report.told(), false),
            Outcome::Built(Err(why)) => {
                self.say_farewell(&mut work);
                self.end_work(&work, vec![why], true);
            }
            Outcome::Captured(name, Ok((captured, kept))) => {
                let lines = if captured.skips_wired && self.library.entry(&name).is_some() {
                    vec![format!("\"{name}\" stays as it was: you may not see the settings of the wired here.")]
                } else {
                    let mut lines = self.keep(&name, &captured.preset, kept);
                    if captured.skips_wired {
                        lines.push("The wired are saved without their settings: you may not see them here.".into());
                    }
                    lines
                };
                self.end_work(&work, lines, false);
            }
            Outcome::Opened(name, Some(opened)) => {
                let Opened { model, kinds, blocks } = *opened;
                self.preview.show(blocks);
                self.chosen = Some(Chosen { name, model, kinds, needs: Vec::new(), is_counted: false });
                let said = std::mem::take(&mut self.said);
                self.end_work(&work, said, false);
            }
            Outcome::Opened(name, None) => self.end_work(&work, vec![format!("\"{name}\" cannot be read.")], false),
            Outcome::Captured(_, Err(why)) => self.end_work(&work, vec![why], true),
            Outcome::Read(file, read) => {
                let line = match read {
                    Ok((preset, kept)) => return self.keep_left(&work, &file, &preset, kept),
                    Err(ReadError::NotAPreset) => format!("\"{file}\" is not a preset."),
                    Err(ReadError::TooFar(furni)) => format!("\"{furni}\" is too far away for any room."),
                };
                self.end_work(&work, vec![line], false);
            }
        }
    }

    /// The file goes away once it is with the others.
    fn keep_left(&mut self, work: &Work, file: &str, preset: &Preset, kept: Kept) {
        let name = self.library.free_name(&title_of(file).unwrap_or_default());
        if !self.library.write(&name, preset, kept.packed, kept.length) {
            return self.end_work(work, vec![no_room(&name)], false);
        }
        Storage.delete(file);
        self.library.left.retain(|(left, _)| left != file);
        self.sort();
        self.end_work(work, vec![format!("The preset \"{name}\" is saved.")], false);
        self.choose(&name);
    }

    /// Puts back what was moved, although the hotel could not hear more a moment ago.
    fn say_farewell(&mut self, work: &mut Work) {
        let farewell = work.job.take_farewell();
        self.messages -= farewell.len() as f64;
        farewell.into_iter().for_each(carry_out);
    }

    fn keep(&mut self, name: &str, preset: &Preset, kept: Kept) -> Vec<String> {
        if !self.library.write(name, preset, kept.packed, kept.length) {
            return vec![no_room(name)];
        }
        self.new_name.clear();
        self.show(name);
        vec![format!("The preset \"{name}\" is saved.")]
    }

    /// Chooses it, with its folders open.
    fn show(&mut self, name: &str) {
        self.words.clear();
        self.unfold(name);
        self.choose(name);
    }

    fn end_work(&mut self, work: &Work, lines: Vec<String>, is_trouble: bool) {
        self.work = None;
        self.opening = None;
        self.timer.stop();
        self.club = Club::Unasked;
        self.hushed = Clock.open_for() + HUSH;
        self.count_again();
        if work.is_building() {
            let weight = if is_trouble { Weight::Trouble } else { Weight::Title };
            for text in &lines {
                self.journal.add(&Note { weight, text: text.clone() });
            }
            self.journal.save();
        }
        if work.is_in_room() {
            self.tell(lines);
        } else {
            self.said = lines;
        }
    }

    fn stop(&mut self) {
        self.stop_picking();
        if let Some(mut work) = self.work.take() {
            self.say_farewell(&mut work);
            self.end_work(&work, vec![STOPPED.into()], true);
        }
    }
}

fn no_room(name: &str) -> String {
    format!("\"{name}\" is not saved: there is no more room. Delete other presets first.")
}

#[actions]
impl Presets {
    /// Opens your presets.
    #[window("Presets", width = 1032)]
    #[command("presets")]
    #[toolbar("icon.png", "Presets", active = self.work.is_some() || self.picking.is_some())]
    fn panel(&mut self, ui: &mut Ui) {
        ui.frame(FRAME);
        self.draw(ui);
    }

    /// The small window while a tile is chosen.
    #[window("Presets", width = 410)]
    fn picker(&mut self, ui: &mut Ui) {
        self.picker_drawn = Clock.open_for();
        ui.frame(FRAME);
        let help = self.picking.as_ref().map(Picking::help).unwrap_or_default();
        let stops = ui.view(|picker: &mut Picker| {
            picker.picker_text.text(help);
            picker.stop_button.clicked()
        });
        if stops {
            self.stop_picking();
        }
    }

    /// Builds the chosen preset, where you click or from a tile.
    #[command("ip")]
    fn build_chosen(&mut self, tile: Option<Tile>) {
        if let Some(trouble) = self.build_trouble() {
            self.say(trouble);
            return Self::PANEL.open();
        }
        if let Some(tile) = tile {
            return self.begin_building((tile.x, tile.y));
        }
        if let Some(chosen) = &self.chosen {
            let outline = Outline::of(&chosen.model, &chosen.kinds);
            self.begin_picking(Goal::Root, outline);
        }
    }

    /// Saves an area of the room as a preset with this name.
    #[command("ep")]
    fn save_area(&mut self, name: Option<String>) {
        if let Some(name) = name {
            self.new_name = name;
        }
        self.save_room(false);
        if self.picking.is_none() {
            Self::PANEL.open();
        }
    }

    /// Stops what the presets are doing.
    #[command("abort")]
    fn abort(&mut self) {
        self.stop();
    }

    #[overlay(if self.picking.is_some())]
    fn guide(&self, over: &mut Overlay) {
        if let Some(picking) = &self.picking {
            picking.draw(over);
        }
    }
}

#[cfg(test)]
mod tests;
