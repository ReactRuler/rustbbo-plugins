use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::rc::Rc;
use std::task::Poll;

use plugins::prelude::*;

mod accents;
mod area;
mod build;
mod capture;
mod dialogs;
mod files;
mod format;
mod hangings;
mod journal;
mod labels;
mod letters;
mod library;
mod list;
mod look;
mod orders;
mod pack;
mod pad;
mod picking;
mod preview;
mod script;
mod settings;
mod stock;
mod turning;
mod waiting;
mod walls;
mod window;
mod wired;

use area::Area;
use build::{Plan, Report, build};
use capture::{Capture, Captured, capture};
use format::{Preset, ReadError};
use hangings::{Hangings, picture, picture_size};
use journal::Journal;
use labels::Labels;
use library::{Library, Row, split, tidy, within};
use look::{Eyes, Kinds, recolorable};
use orders::carry_out;
use pack::{Model, pack, unpack};
use pad::{Controls, Pad};
use picking::{Goal, Outline, Picking};
use preview::{Block, Preview, blocks};
use script::{Added, Arrival, Carry, Clicked, Job, Note, Order, Saved, Weight};
use settings::Options;
use stock::{Need, Owned, Part, Supply, needs, shelf};
use turning::Turn;
use walls::{Aim, Ground, Hook, Hung, Lending, Walls, around};
use window::{Carrier, Lists, Picker, Side, What, title_of};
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
/// The size of the small picture of what goes on the walls.
const LOOK: (i32, i32) = (392, 176);
/// How far from the middle of the room they are first seen with the arrows.
const CLEAREST: i32 = 8;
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
/// The client takes a moment to show what goes with the pointer.
const TAKING: Duration = Duration::from_secs(1);
const PLACEMENT: &str = "placement";
const FLOOR: i32 = 0;
const WALL: i32 = 1;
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
type OnFloor = (i32, i32, String, i32, i32, i32);

enum Waiting {
    Floor(OnFloor),
    Wall(Lending),
}

/// What the player is hanging, and when it was last seen with the pointer.
struct Carrying {
    carry: Carry,
    /// Whether the client shows it with the pointer: only over a wall, or it would cover the buttons.
    is_held: bool,
    /// How the client calls it. With another one the player hangs something else.
    held_as: Option<String>,
    since: Duration,
    /// Where they would go with a click on the floor.
    hangings: Hangings,
    /// How they hang together, for the small picture.
    pose: Vec<(Hung, Hook)>,
    /// How that picture is seen, and how large it was.
    sight: Sight,
    pictured: (i32, i32),
    /// With the last tile that the pointer was over.
    aim: Aim,
    /// Whether they are seen there. Over a wall the client shows the one that is carried.
    is_aimed: bool,
    pad: Pad,
    wall_top: f64,
}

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
    /// The offers of the Builders Club for the walls, by the class of their furni. Only the client can look for them.
    offers: BTreeMap<String, i32>,
    /// How the preset that is chosen is turned.
    #[skip]
    turn: Turn,
    /// Whether it was turned after it was last shown in the room.
    #[skip]
    is_turned: bool,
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
    labels: Labels,
    #[skip]
    walls: Walls,
    #[skip]
    carrying: Option<Carrying>,
    #[skip]
    controls: Controls,
    #[skip]
    eyes: Eyes,
    #[skip]
    work: Option<Work>,
    #[skip]
    timer: Timer,
    /// What is still picked up after a build that was stopped.
    #[skip]
    leaving: VecDeque<Order>,
    #[skip]
    leaver: Timer,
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
        self.leaving.clear();
        self.leaver.stop();
        if let Some(mut work) = self.work.take_if(|work| work.is_in_room()) {
            // There is nothing to put back in another room.
            work.job.take_farewell();
            self.end_work(&work, vec!["Stopped: you left the room.".into()], true);
        }
    }

    fn click(&mut self, click: &mut Click) {
        if click.target == Target::Window {
            return;
        }
        if let Some(carrying) = self.carrying.as_ref().filter(|carrying| !carrying.carry.group.is_empty()) {
            // The player may be placing something else meanwhile.
            if carrying.is_held || Inventory.carried().is_none() {
                self.aim(click);
            }
            return;
        }
        if self.picking.is_none() {
            return;
        }
        click.cancel();
        if self.picking.as_ref().is_some_and(Picking::is_of_furni) {
            return self.choose_furni(click);
        }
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
        if press.key == Key::Escape && self.picking.is_some() {
            press.cancel();
            self.stop_picking();
        } else if press.key == Key::Escape && self.carrying.as_ref().is_some_and(|carrying| !carrying.is_held) {
            press.cancel();
            self.stop();
        } else if self.controls.uses_arrows
            && self.may_choose_floor()
            && let Some(carrying) = &mut self.carrying
            && let Some(step) = pad::step_of(press.key, self.controls.steps())
        {
            press.cancel();
            carrying.aim.push = (carrying.aim.push.0 + step.0, carrying.aim.push.1 + step.1);
        }
    }

    /// The wheel with Ctrl makes the room larger, and turns the preset while its place is chosen.
    fn zoom(&mut self, zoom: &mut ZoomChange) {
        if zoom.by_wheel && self.may_turn() {
            zoom.cancel();
            self.turn_picked(zoom.to as i32 > zoom.from as i32);
        }
    }

    fn furni_added(&mut self, added: &FurniAdded) {
        let Some(work) = self.work.as_ref().filter(|work| work.is_building()) else { return };
        let furni = &added.furni;
        if let Some(tile) = furni.tile.filter(|_| !furni.id.on_wall) {
            let added = Added { id: furni.id.number, class: furni.class.code.clone(), at: (tile.x, tile.y) };
            work.job.heard(|heard| heard.added.push_back(added));
        }
        if let Some(hanging) = self.walls.of(furni.id.number).filter(|_| furni.id.on_wall) {
            let is_yours = Me.user().is_some_and(|me| me.id == furni.owner_id);
            let (hook, text) = (hanging.hook, hanging.text.clone());
            let arrival = Arrival { id: furni.id.number, class: furni.class.code.clone(), hook, text, state: furni.state, is_yours };
            work.job.heard(|heard| heard.hung.push_back(arrival));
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
        Incoming::WiredUiConfiguration,
        Incoming::WiredUiSaveConfigurationResult,
        Incoming::RoomReady,
        Incoming::FloorHeightMap,
        Incoming::Items,
        Incoming::ItemAdd,
        Incoming::ItemUpdate,
        Incoming::ItemDataUpdate,
        Incoming::ItemRemove,
        Incoming::ItemRemoveMultiple,
        Incoming::FurnitureLabelsAndRegions,
        Incoming::FurnitureLabelsAndRegionsUpdate,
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
        match packet.name {
            Incoming::RoomReady => {
                self.walls.enter();
                return self.labels.enter();
            }
            Incoming::FloorHeightMap => return self.walls.hear_height(packet.fields()),
            Incoming::Items => return self.walls.hear_all(packet.fields()),
            Incoming::ItemAdd | Incoming::ItemUpdate => {
                let moved = self.walls.hear_one(packet.fields()).and_then(|id| Some((id, self.walls.of(id)?.hook)));
                if let Some(work) = self.work.as_ref().filter(|work| work.is_building()) {
                    work.job.heard(|heard| heard.moved.extend(moved));
                }
                return;
            }
            Incoming::ItemDataUpdate => return self.walls.hear_text(packet.fields()),
            Incoming::ItemRemove => {
                let id = packet.read::<String>().and_then(|id| id.trim().parse().ok());
                return id.into_iter().for_each(|id| self.walls.forget(id));
            }
            Incoming::ItemRemoveMultiple => {
                return packet.read::<Vec<i32>>().into_iter().flatten().for_each(|id| self.walls.forget(id));
            }
            Incoming::FurnitureLabelsAndRegions => return self.labels.hear_all(packet.fields()),
            Incoming::FurnitureLabelsAndRegionsUpdate => {
                let changes = self.labels.hear_changes(packet.fields());
                if let Some(work) = self.work.as_ref().filter(|work| work.is_building()) {
                    work.job.heard(|heard| heard.labels.extend(changes));
                }
                return;
            }
            _ => {}
        }
        let kind = WiredKind::shown_by(packet.name);
        let Some(work) = self.work.as_ref().filter(|work| work.is_in_room()) else {
            if (kind.is_some() || packet.name == Incoming::WiredUiConfiguration) && Clock.open_for() < self.hushed {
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
            Incoming::WiredUiConfiguration => {
                if let Some((id, settings)) = dialogs::read(packet.fields()) {
                    work.job.heard(|heard| heard.dialogs.insert(id, settings));
                }
                true
            }
            Incoming::WiredUiSaveConfigurationResult => {
                let (_furni, error) = packet.read::<(i32, i32)>().unwrap_or_default();
                let key = format!("wired.ui.error.{error}");
                work.hear_saved(match error {
                    0 => Saved::Well,
                    dialogs::TAKEN => Saved::Taken,
                    _ => Saved::Refused(Hotel.text(&key).unwrap_or(key)),
                })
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

    /// Only the client knows where on a wall the pointer is, and which offer of the Builders Club a furni is: both are in what it says
    /// when the player hangs something.
    #[packets(Outgoing::PlaceObject, Outgoing::BuildersClubPlaceWallItem)]
    fn packet_out(&mut self, packet: &mut PacketOut) {
        // While the client does not show it, the player hangs something else.
        let Some(Carrying { carry, .. }) = self.carrying.as_ref().filter(|carrying| carrying.is_held) else { return };
        // On a wall it goes where the player clicked, or higher when the small window says so.
        let up = if carry.group.is_empty() { 0 } else { self.controls.up() };
        let place = |clicked: Hook| carry.goes.unwrap_or(clicked.higher(up));
        if (packet.name == Outgoing::PlaceObject) != matches!(carry.what.from, Supply::Owned(_)) {
            return;
        }
        let (hook, offer) = if packet.name == Outgoing::PlaceObject {
            let Some(text) = packet.read::<String>() else { return };
            let Some((item, location)) = text.split_once(' ') else { return };
            if matches!(carry.what.from, Supply::Owned(ours) if item.parse() != Ok(ours)) {
                return;
            }
            let Some(hook) = Hook::read(location).map(place) else { return };
            if hook.written() != location {
                packet.write(format!("{item} {}", hook.written()));
            }
            (hook, None)
        } else {
            let Some((page, offer, extra, location, is_sure)) = packet.read::<(i32, i32, String, String, bool)>() else { return };
            let Some(hook) = Hook::read(&location).map(place) else { return };
            if hook.written() != location {
                packet.write((page, offer, extra, hook.written(), is_sure));
            }
            (hook, Some(offer))
        };
        let class = carry.what.class.to_string();
        if let Some(offer) = offer {
            self.offers.insert(class.clone(), offer);
        }
        if let Some(work) = &self.work {
            work.job.heard(|heard| {
                heard.offers.extend(offer.map(|offer| (class, offer)));
                heard.clicked = Some(Clicked::Hung(hook));
            });
        }
        // The client is still hanging it.
        if let Some(carrying) = &mut self.carrying {
            carrying.is_held = false;
        }
        self.leave_carried();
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

fn place_anyway(waiting: Waiting) {
    match waiting {
        Waiting::Floor((page, offer, colour, x, y, direction)) => {
            Outgoing::BuildersClubPlaceRoomItem.send((page, offer, colour, x, y, direction, true));
        }
        Waiting::Wall(lending) => walls::hang_anyway(lending),
    }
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
        let waiting = match packet.read::<i32>() {
            Some(FLOOR) => packet.read::<(i32, OnFloor)>().map(|(_, waiting)| Waiting::Floor(waiting)),
            Some(WALL) => packet.read::<(i32, Lending)>().map(|(_, waiting)| Waiting::Wall(waiting)),
            _ => None,
        };
        let Some(waiting) = waiting else { return };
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
        self.turn = Turn::None;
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
            kinds.learn_walls(&hand, model.walls.iter().map(|hung| hung.class_name.as_str())).await;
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
        let owned: Owned = kinds.into_iter().map(|kind| ((kind.class.code, kind.class.on_wall), kind.count)).collect();
        chosen.needs = needs(&chosen.model, &chosen.kinds, &owned, source, self.settings.part);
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
        if self.chosen.as_ref().is_some_and(|chosen| chosen.model.walls.is_empty()) && !self.settings.part.has_floor() {
            return Some("This preset has nothing on the walls.");
        }
        if self.chosen.as_ref().is_some_and(|chosen| chosen.model.furni.is_empty()) && !self.settings.part.has_walls() {
            return Some("This preset has nothing on the floor.");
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
        self.is_turned = false;
        let floor = self.eyes.floor();
        let wall_top = self.walls.top(floor.highest_floor());
        self.picking = Some(Picking::new(goal, outline, floor, wall_top));
        self.pointer.every(LOOK_AGAIN, |plugin: &mut Self| {
            if Clock.open_for() > plugin.picker_drawn + CLOSED {
                return plugin.stop_picking();
            }
            plugin.show_turned();
            if let Some(picking) = &mut plugin.picking {
                picking.follow(Pointer.tile());
            }
        });
        self.picker_drawn = Clock.open_for() + CLOSED;
        Self::PANEL.close();
        Self::PICKER.open();
    }

    /// Whether the player is choosing where a preset begins.
    fn is_placing(&self) -> bool {
        self.picking.as_ref().is_some_and(|picking| picking.goal == Goal::Root)
    }

    fn may_turn(&self) -> bool {
        self.is_placing() || self.may_choose_floor()
    }

    /// The preset is shown turned the next time that the pointer is looked at, so that a quick wheel turns it only once.
    fn turn_picked(&mut self, to_the_right: bool) {
        if let Some(carrying) = &mut self.carrying {
            // What hangs only looks to two sides.
            carrying.aim.is_turned = !carrying.aim.is_turned;
            return;
        }
        self.turn = if to_the_right { self.turn.next() } else { self.turn.previous() };
        self.is_turned = true;
    }

    fn show_turned(&mut self) {
        if std::mem::take(&mut self.is_turned) {
            let outline = self.outline();
            if let Some(picking) = &mut self.picking {
                picking.change(outline);
            }
        }
    }

    fn leave_picking(&mut self) -> Option<Picking> {
        self.pointer.stop();
        self.picking.take().map(|mut picking| {
            picking.clear();
            Self::PICKER.close();
            picking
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
            Goal::Corners(name) => self.begin_capture(name, area, None),
            Goal::Furni(_) => {}
            Goal::Drop => {
                self.set_drop(Some((area.x, area.y)));
                Self::PANEL.open();
            }
        }
    }

    /// One of the furni to save, or all those of a tile.
    fn choose_furni(&mut self, click: &Click) {
        let furni = click.target.furni();
        let tile = furni.and_then(|furni| furni.tile).or(click.tile);
        let some: Vec<FurniId> = match (furni, tile) {
            (_, Some(tile)) if click.held.shift => {
                Furniture.near(tile, 0).into_iter().filter(|furni| furni.tile == Some(tile)).map(|furni| furni.id).collect()
            }
            (Some(furni), _) => vec![furni.id],
            _ => return,
        };
        if let Some(picking) = &mut self.picking {
            picking.choose(&some);
        }
    }

    /// Saves the furni that were clicked.
    fn save_chosen(&mut self) {
        let Some(picking) = &self.picking else { return };
        let (Goal::Furni(name), only) = (picking.goal.clone(), picking.chosen().clone()) else { return };
        let of_floor = only.iter().filter(|id| !id.on_wall).filter_map(|id| Furniture.with_id(*id)?.tile).map(|tile| (tile.x, tile.y));
        let of_floor: Vec<_> = of_floor.collect();
        let of_walls = || only.iter().filter(|id| id.on_wall).filter_map(|id| Some(self.walls.of(id.number)?.hook.tile())).collect();
        let tiles = if of_floor.is_empty() { of_walls() } else { of_floor };
        self.leave_picking();
        match Area::around(&tiles) {
            Some(area) => self.begin_capture(name, area, Some(only)),
            None => {
                self.say("There are no furni there.");
                Self::PANEL.open();
            }
        }
    }

    /// What of the chosen preset is seen before it is built.
    fn outline(&self) -> Outline {
        let Some(Chosen { model, kinds, .. }) = &self.chosen else { return Outline::default() };
        let outline = Outline::of(&turning::model(model, kinds, self.turn), kinds);
        let part = self.settings.part;
        let walls = if part.has_walls() && !part.asks_for_walls() { model.walls.as_slice() } else { &[] };
        outline.with_walls(walls, self.turn.quarters(), model.size())
    }

    /// The player hangs it, with the small window open to say what it is.
    fn carry(&mut self, carry: Carry) {
        self.leave_carried();
        self.picker_drawn = Clock.open_for() + CLOSED;
        let is_turned = self.turn.quarters() % 2 == 1;
        let (since, wall_top) = (Clock.open_for(), self.walls.top(self.eyes.floor().highest_floor()));
        let aim = Aim { is_turned, ..Aim::default() };
        let is_alone = carry.group.is_empty();
        self.carrying = Some(Carrying {
            carry,
            is_held: false,
            held_as: None,
            since,
            pose: Vec::new(),
            sight: Sight::default(),
            pictured: LOOK,
            hangings: Hangings::default(),
            aim,
            is_aimed: false,
            pad: Pad::default(),
            wall_top,
        });
        if is_alone {
            self.hold(true);
        } else {
            if self.controls.uses_arrows {
                self.use_arrows();
            }
            self.pointer.every(LOOK_AGAIN, Self::follow_the_floor);
        }
        Self::PANEL.close();
        Self::PICKER.open();
    }

    fn may_choose_floor(&self) -> bool {
        self.carrying.as_ref().is_some_and(|carrying| !carrying.carry.group.is_empty())
    }

    /// Whether the client takes it with the pointer.
    fn hold(&mut self, is_held: bool) {
        let Some(carrying) = self.carrying.as_mut().filter(|carrying| carrying.is_held != is_held) else { return };
        if is_held && Inventory.carried().is_some() {
            return;
        }
        (carrying.is_held, carrying.since, carrying.held_as) = (is_held, Clock.open_for(), None);
        carry_out(if is_held { Order::Carry(carrying.carry.clone()) } else { Order::LeaveCarried });
    }

    /// Shows where they would go.
    fn follow_the_floor(&mut self) {
        let floor = self.eyes.floor();
        let tile = Pointer.tile().filter(|_| !self.controls.uses_arrows);
        let hangs = |target: Target| target == Target::Wall || target.furni().is_some_and(|furni| furni.id.on_wall);
        let is_on_wall = !self.controls.uses_arrows && tile.is_none() && hangs(Pointer.target());
        // When it is no longer carried, the player has just hung it and the client is about to say where.
        if is_on_wall || Inventory.carried().is_some() {
            self.hold(is_on_wall);
        }
        let Some(carrying) = &mut self.carrying else { return };
        carrying.aim.up = self.controls.up();
        match tile {
            Some(tile) => (carrying.aim.tile, carrying.is_aimed) = ((tile.x, tile.y), true),
            None if is_on_wall => carrying.is_aimed = false,
            None => {}
        }
        if let Some(push) = carrying.pad.go_on(carrying.aim.push, Clock.open_for(), self.controls.steps()) {
            carrying.aim.push = push;
        }
        let ground = Ground { look: &floor, wall_top: carrying.wall_top };
        let group = &carrying.carry.group;
        // The small picture shows them also before the pointer is over the floor.
        let aim = if carrying.is_aimed { carrying.aim } else { Aim { tile: floor.middle(), ..carrying.aim } };
        let hooks = around(group, aim, ground);
        let all: Vec<_> = hooks.into_iter().flatten().zip(group).map(|(hook, hung)| (hung.clone(), hook)).collect();
        carrying.hangings.show(if carrying.is_aimed { all.clone() } else { Vec::new() }, carrying.wall_top);
        carrying.pose = all;
    }

    /// The player clicked in the room. With the arrows it says where they begin, and they are built with the button.
    fn aim(&mut self, click: &mut Click) {
        let uses_arrows = self.controls.uses_arrows;
        let Some(carrying) = &mut self.carrying else { return };
        if let Some(tile) = click.tile {
            (carrying.aim.tile, carrying.is_aimed) = ((tile.x, tile.y), true);
            if uses_arrows {
                carrying.aim.push = (0, 0);
            }
        }
        let is_there = click.tile.is_some() || (carrying.is_aimed && click.target == Target::Nothing);
        // On a wall the client hangs the one that is carried.
        if !uses_arrows && !is_there && carrying.is_held {
            return;
        }
        click.cancel();
        if !uses_arrows && is_there {
            self.hang_around();
        }
    }

    /// They stay where they are seen until the arrows move them.
    fn use_arrows(&mut self) {
        self.controls.uses_arrows = true;
        let floor = self.eyes.floor();
        let Some(carrying) = &mut self.carrying else { return };
        if !carrying.is_aimed {
            // They are not seen anywhere yet.
            let near = Furniture.near(Tile::from(floor.middle()), CLEAREST + 3);
            let furni = near.into_iter().filter_map(|furni| furni.tile).map(|tile| (tile.x, tile.y)).collect();
            carrying.aim.tile = floor.clearest(&furni, CLEAREST);
        }
        carrying.is_aimed = true;
    }

    fn use_mouse(&mut self) {
        self.controls.uses_arrows = false;
        if let Some(carrying) = &mut self.carrying {
            carrying.aim.push = (0, 0);
        }
    }

    fn push_carried(&mut self, touch: &CanvasTouch) {
        self.use_arrows();
        let steps = self.controls.steps();
        let Some(carrying) = &mut self.carrying else { return };
        if let Some(push) = carrying.pad.touch(touch, carrying.aim.push, Clock.open_for(), steps) {
            carrying.aim.push = push;
        }
    }

    /// The player clicked, and not on a wall, so what is carried goes back.
    fn hang_around(&mut self) {
        let up = self.controls.up();
        if let Some(carrying) = &mut self.carrying {
            carrying.aim.up = up;
        }
        if let (Some(work), Some(carrying)) = (&self.work, &self.carrying) {
            work.job.heard(|heard| heard.clicked = Some(Clicked::Around(carrying.aim)));
        }
        self.leave_carried();
    }

    fn leave_carried(&mut self) {
        self.hold(false);
        let mut carrying = self.carrying.take();
        if let Some(carrying) = &mut carrying {
            self.pointer.stop();
            carrying.hangings.clear();
        }
        if carrying.is_some() {
            Self::PICKER.close();
            Self::PANEL.open();
        }
    }

    /// The player pressed Escape, closed the small window or took something else, or the client could not take it.
    fn look_at_carried(&mut self) {
        let (now, is_closed) = (Clock.open_for(), Clock.open_for() > self.picker_drawn + CLOSED);
        let Some(carrying) = &mut self.carrying else { return };
        let carried = Inventory.carried().map(|carried| carried.class().map(|class| class.code.clone()).unwrap_or_default());
        if is_closed || (carrying.is_held && carried.is_none() && now > carrying.since + TAKING) {
            self.leave_carried();
            if let Some(work) = &self.work {
                work.job.heard(|heard| heard.clicked = Some(Clicked::GivenUp));
            }
        } else if !carrying.is_held {
            let is_alone = carrying.carry.group.is_empty();
            self.hold(is_alone);
        } else if let Some(class) = carried {
            carrying.since = now;
            carrying.is_held = *carrying.held_as.get_or_insert_with(|| class.clone()) == class;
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
        if !self.walls.are_known && self.settings.part.has_walls() && !chosen.model.walls.is_empty() {
            let why = "What hangs on the walls may go too high or too low: the plugin was not here when you came in. Go out of the room and come back first.";
            first.push((Weight::Trouble, why.into()));
        }
        for (weight, text) in first {
            self.journal.add(&Note { weight, text });
        }
        let settings = &self.settings;
        let (source, root, drop) = (settings.source, root, self.drop_tile());
        let (skips_missing, sets_wired) = (settings.skips_missing, settings.sets_wired);
        let (tile, pace, checks) = (settings.tile, settings.pace(), settings.checks);
        let (part, turn, walls) = (settings.part, self.turn, self.walls.clone());
        let offers = self.offers.clone().into_iter().collect();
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
            // What only goes on the walls does not need the furni of the room.
            if part.has_floor() && !preset.furni.is_empty() {
                kinds.add(hand.look().await.kinds);
                hand.rest().await;
                kinds.learn_all(&hand, build::STACKING_TILES).await;
                if source.uses_club() {
                    let classes: BTreeSet<_> = preset.furni.iter().filter_map(|furni| recolorable(&furni.class_name)).collect();
                    kinds.learn_all(&hand, classes.iter().map(String::as_str)).await;
                }
                hand.rest().await;
            }
            let shelf = if source.needs_inventory() { shelf() } else { Some(HashMap::new()) };
            let (asks_inventory, shelf) = (shelf.is_none(), shelf.unwrap_or_default());
            hand.rest().await;
            let (preset, kinds, may_wire) = (Rc::new(preset), Rc::new(kinds), Wired.can_edit());
            let plan = Plan {
                preset,
                kinds,
                shelf,
                asks_inventory,
                source,
                root,
                drop,
                skips_missing,
                may_wire,
                sets_wired,
                tile,
                pace,
                checks,
                part,
                turn,
                walls,
                offers,
            };
            Outcome::Built(build(hand, plan).await)
        });
        Self::PANEL.open();
    }

    fn begin_capture(&mut self, name: String, area: Area, only: Option<BTreeSet<FurniId>>) {
        let has_walls = only.as_ref().map_or(self.settings.saves_walls, |only| only.iter().any(|id| id.on_wall));
        let walls = has_walls.then(|| self.walls.clone());
        let order = Capture { area, may_read_wired: Wired.can_edit(), labels: self.labels.clone(), walls, only };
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

    fn save_room(&mut self, what: What) {
        if let Some(trouble) = self.trouble() {
            return self.say(trouble);
        }
        let (Some(name), Some(room)) = (self.name_to_save(), Room.info()) else { return };
        match what {
            What::Room => self.begin_capture(name, Area { x: 0, y: 0, width: room.width, length: room.length }, None),
            What::Area => self.begin_picking(Goal::Corners(name), Outline::default()),
            What::Furni => self.begin_picking(Goal::Furni(name), Outline::default()),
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
    fn refill(&mut self) {
        let now = Clock.open_for();
        let passed = now.saturating_sub(std::mem::replace(&mut self.refilled, now));
        self.messages = (self.messages + passed.as_secs_f64() * MESSAGES_A_SECOND).min(MOST_AT_ONCE);
    }

    fn send_waiting(&mut self) -> bool {
        self.refill();
        let Some(work) = &mut self.work else { return true };
        let (mut carried, mut leaves) = (None, false);
        while self.messages >= 1.0
            && let Some(order) = work.waiting.pop_front()
        {
            self.messages -= 1.0;
            match order {
                Order::Carry(carry) => carried = Some(carry),
                Order::LeaveCarried => leaves = true,
                order => carry_out(order),
            }
        }
        let is_empty = work.waiting.is_empty();
        if leaves {
            self.leave_carried();
        }
        if let Some(carry) = carried {
            self.carry(carry);
        }
        is_empty
    }

    fn go_on(&mut self) {
        let now = Clock.open_for();
        let passed = now.saturating_sub(std::mem::replace(&mut self.ticked, now));
        if passed > LONGEST_TICK {
            // The client was not seen, so it drew nothing.
            self.picker_drawn = now + CLOSED;
        }
        let passed = passed.min(LONGEST_TICK);
        if matches!(self.club, Club::Asked(..)) || self.lists.are_moving(now) {
            return;
        }
        self.look_at_carried();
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
                let is_known = self.library.entry(&name).is_some();
                let lines = if captured.skips_wired && is_known {
                    vec![format!("\"{name}\" stays as it was: you may not see the settings of the wired here.")]
                } else if (captured.skips_walls || captured.untold > 0) && is_known {
                    vec![format!(
                        "\"{name}\" stays as it was: the hotel only tells what hangs on the walls and the texts of the labels when you come in. Go out of the room, come back and save it again."
                    )]
                } else {
                    let mut lines = self.keep(&name, &captured.preset, kept);
                    if captured.skips_wired {
                        lines.push("The wired are saved without their settings: you may not see them here.".into());
                    }
                    let Captured { unread, contracts, untold, skips_walls, notes, .. } = captured;
                    if unread > 0 {
                        lines.push(format!("Furni saved without their settings, because the hotel did not show them: {unread}."));
                    }
                    if contracts > 0 {
                        lines.push(format!("Contracts saved without their settings, because only you can set them up: {contracts}."));
                    }
                    if untold > 0 {
                        lines.push(format!("Labels saved without their text: {untold}. Go out of the room, come back and save it again."));
                    }
                    if skips_walls {
                        lines.push("What hangs on the walls is not saved. Go out of the room, come back and save it again.".into());
                    }
                    if notes > 0 {
                        lines.push(format!("Sticky notes are not saved: {notes}."));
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

    /// Puts back what was moved, and picks up what is not of the preset as fast as the hotel hears it.
    fn say_farewell(&mut self, work: &mut Work) {
        self.leaving.extend(work.job.take_farewell());
        self.leave_the_rest();
        if !self.leaving.is_empty() {
            self.leaver.automate(SLOW_TICK, Self::leave_the_rest);
        }
    }

    fn leave_the_rest(&mut self) {
        self.refill();
        while self.messages >= 1.0
            && let Some(order) = self.leaving.pop_front()
        {
            self.messages -= 1.0;
            carry_out(order);
        }
        if self.leaving.is_empty() {
            self.leaver.stop();
        }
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
        self.leave_carried();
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
    #[window("Presets", width = 452)]
    fn picker(&mut self, ui: &mut Ui) {
        self.picker_drawn = Clock.open_for();
        ui.frame(FRAME);
        let may_turn = self.may_turn();
        let by_wheel = |touch: Option<CanvasTouch>| match touch?.gesture {
            Gesture::Wheel(steps) => Some(steps > 0),
            _ => None,
        };
        let (stops, turns) = if self.may_choose_floor() {
            let help = if self.controls.uses_arrows {
                Hotel.translate("Click the floor to put them there, or move them with the arrows. Then press Build.")
            } else {
                self.carrying.as_ref().map(|carrying| Hotel.translate(&carrying.carry.help)).unwrap_or_default()
            };
            let (controls, carrying) = (&mut self.controls, &mut self.carrying);
            let (stops, turns, push, picks) = ui.view(|carrier: &mut Carrier| {
                carrier.carrier_text.text(help);
                carrier.mouse_button.active(!controls.uses_arrows);
                carrier.arrows_button.active(controls.uses_arrows);
                carrier.steps.input(&mut controls.steps);
                carrier.altitude.input(&mut controls.altitude);
                let clicks = i32::from(carrier.higher_button.clicked()) - i32::from(carrier.lower_button.clicked());
                if clicks != 0 {
                    controls.rise(clicks);
                    carrier.altitude.input(&mut controls.altitude);
                }
                let wheel = by_wheel(carrier.carrier_wheel.draw(|_| {}).follow_wheel().touched());
                if let Some(carrying) = carrying {
                    let size = picture_size(&carrying.pose, LOOK);
                    if size != carrying.pictured {
                        carrying.pictured = size;
                        carrying.sight.corner = ((size.0 - LOOK.0) / 2, (size.1 - LOOK.1) / 2).into();
                    }
                    carrier.carrier_look.draw(|draw| picture(draw, &carrying.pose, size)).sight(&mut carrying.sight).drag_to_move();
                }
                carrier.build_button.show(controls.uses_arrows);
                let push = carrier.carrier_pad.draw(pad::draw).touched();
                let turns = if carrier.turn_button.clicked() { Some(true) } else { wheel };
                (
                    carrier.stop_button.clicked(),
                    turns,
                    push,
                    (carrier.mouse_button.clicked(), carrier.arrows_button.clicked(), carrier.build_button.clicked()),
                )
            });
            match picks {
                (true, ..) => self.use_mouse(),
                (_, true, _) => self.use_arrows(),
                (.., true) => return self.hang_around(),
                _ => push.into_iter().for_each(|touch| self.push_carried(&touch)),
            }
            (stops, turns)
        } else {
            let carried = self.carrying.as_ref().map(|carrying| Hotel.translate(&carrying.carry.help));
            let help = carried.or_else(|| self.picking.as_ref().map(Picking::help)).unwrap_or_default();
            let chosen = self.picking.as_ref().filter(|picking| picking.is_of_furni()).map(|picking| picking.chosen().len());
            let (stops, turns, saves) = ui.view(|picker: &mut Picker| {
                picker.picker_text.text(help);
                picker.turn_button.show(may_turn);
                picker.save_button.show(chosen.is_some());
                picker.save_button.enable(chosen.is_some_and(|count| count > 0));
                let wheel = by_wheel(picker.picker_wheel.draw(|_| {}).follow_wheel().touched());
                let turns = if picker.turn_button.clicked() { Some(true) } else { wheel };
                (picker.stop_button.clicked(), turns.filter(|_| may_turn), picker.save_button.clicked())
            });
            if saves {
                return self.save_chosen();
            }
            (stops, turns)
        };
        if let Some(to_the_right) = turns {
            self.turn_picked(to_the_right);
        }
        if stops && self.carrying.is_some() {
            self.stop();
        } else if stops {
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
        let has_floor = self.chosen.as_ref().is_some_and(|chosen| !chosen.model.furni.is_empty());
        if has_floor && self.settings.part != Part::OnlyWalls {
            self.begin_picking(Goal::Root, self.outline());
        } else {
            self.begin_building((0, 0));
        }
    }

    /// Saves an area of the room as a preset with this name.
    #[command("ep")]
    fn save_area(&mut self, name: Option<String>) {
        if let Some(name) = name {
            self.new_name = name;
        }
        self.save_room(What::Area);
        if self.picking.is_none() {
            Self::PANEL.open();
        }
    }

    /// Stops what the presets are doing.
    #[command("abort")]
    fn abort(&mut self) {
        self.stop();
    }

    #[overlay(if self.picking.is_some() || self.carrying.is_some())]
    fn guide(&self, over: &mut Overlay) {
        if let Some(picking) = &self.picking {
            picking.draw(over);
        }
        if let Some(carrying) = &self.carrying {
            carrying.hangings.draw(over);
        }
    }
}

#[cfg(test)]
mod tests;
