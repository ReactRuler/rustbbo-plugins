use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::task::Poll;

use super::*;
use plugins::prelude::FurniId;

use crate::area::Area;
use crate::capture::{Capture, Captured, capture};
use crate::dialogs;
use crate::format::tests::{read_now, write_now};
use crate::labels::{self, Label, Labels};
use crate::look::{Dress, Kind, Place, RoomFurni, RoomLook};
use crate::pack::{pack_now, unpack};
use crate::script::{Added, Arrival, Carry, Clicked, Job, Note, Order, Saved, Weight, Wish};
use crate::stock::Supply;
use crate::walls::{Aim, Hook};
use crate::wired::{Extra, Named, WiredKind, WiredSettings};
use plugins::packets::Fields;

const STEP_MS: f64 = 50.0;
const TILE: &str = "tile_stackmagic2";
const AREA_SELECTOR: &str = "wf_slc_furni_area";
const CHAIR: &str = "chair";
const ROLLER: &str = "hc_rllr";
const TRIGGER: &str = "wf_trg_enter_room";
const SNAPSHOT: &str = "wf_act_match_to_sshot";
const VARIABLE: &str = "wf_var_room";
const BACKGROUND: &str = "ads_background";
const CONDITION: &str = "wf_cnd_has_var";
const PAINTED: &str = "recolorable_block";
const LAMP: &str = "wall_lamp";
const MIRROR: &str = "wall_mirror";
const PHOTO: &str = "photo";
const VIOLET_POLE: &str = "bc_stick*10";
const ANY_POLE: &str = "bc_stick_recolorable";
const VIOLET: [u8; 3] = [131, 90, 177];
const MENU: &str = "wf_xtra_context_menu_item";
const CLICK: &str = "wf_trg_click_context_menu";
const WAITS: &str = "wf_trg_ui_input";
const SCENE: &str = "wf_ui_cutscene_options";
const WARNING: &str = "wf_ui_warning";
const CONTRACT: &str = "wf_contract_payment";
const LABEL: &str = "wf_label";
const OLD_CONDITION: &str = "wf_proto_cnd_trggrer_on_frn";

fn kinds() -> Rc<Kinds> {
    let kind = |class: &str, size, is_lent| Kind {
        class: class.into(),
        name: class.into(),
        size,
        is_lent,
        colour: (class == VIOLET_POLE).then_some(VIOLET),
    };
    let lent = [CHAIR, ROLLER, TRIGGER, SNAPSHOT, VARIABLE, CONDITION, PAINTED, MENU, CLICK, VIOLET_POLE, ANY_POLE];
    let lent = lent.into_iter().chain([WAITS, SCENE, WARNING, CONTRACT, OLD_CONDITION, LABEL]);
    let lent = lent.map(|class| kind(class, (1, 1), true));
    Rc::new(
        Kinds::new(lent.chain([kind(TILE, (2, 2), false), kind(BACKGROUND, (1, 1), false), kind(AREA_SELECTOR, (1, 1), true)]))
            .with_walls([kind(LAMP, (1, 1), true), kind(MIRROR, (1, 1), true), kind(PHOTO, (1, 1), false)]),
    )
}

/// A hotel that does what it is asked for a little later, as the real one.
pub struct Hotel {
    kinds: Rc<Kinds>,
    stateful: HashSet<String>,
    pub look: RoomLook,
    boxes: Vec<(WiredKind, WiredSettings)>,
    /// The windows, with what they have.
    dialogs: HashMap<i32, Vec<u8>>,
    /// The classes that show nothing when they are opened.
    shows_no: Vec<&'static str>,
    labels: HashMap<i32, Label>,
    refuses_dialogs: bool,
    stock: Vec<(i32, &'static str)>,
    lent: Vec<(String, Option<[u8; 3]>)>,
    next_id: i32,
    height: f64,
    names: Vec<(String, String)>,
    saves: Vec<(f64, WiredKind)>,
    poses: Vec<(i32, RoomFurni)>,
    refuses_offers: bool,
    /// What the club says it lends and never does.
    gives_no: &'static str,
    /// Whether what it lends comes without its colour.
    forgets_colours: bool,
    /// How many times the stacking tile stays where it was, after this many moves.
    stuck_tile: (usize, usize),
    is_silent: bool,
    /// How many moves on the walls it forgets.
    deaf_moves: usize,
    /// How many times the look of a label was asked for.
    looks: usize,
    loses_moves_of: Option<i32>,
    dropped: HashSet<(i32, i32)>,
    room_for: usize,
    /// What the plugin heard of the walls, unless it does not save them.
    walls: Option<Walls>,
    /// What hangs in the room: its class, its place, its text and its state.
    on_wall: BTreeMap<i32, (String, Hook, String, i32)>,
    /// Yours for the walls, with their text.
    frames: Vec<(i32, &'static str, &'static str)>,
    /// Where the player clicks each time, and with nothing gives up.
    clicks: VecDeque<Option<&'static str>>,
    /// The tiles of the floor that the player clicks before that.
    floor_clicks: VecDeque<Aim>,
    carried: Vec<(String, bool)>,
    taken_down: Vec<i32>,
    facings: Facings,
    refusal: &'static str,
    too_fast_ms: f64,
    last_placed: f64,
    notes: Vec<Note>,
}

fn place(x: i32, y: i32, direction: i32) -> Place {
    Place { x, y, direction }
}

fn settings(id: i32, kind: WiredKind) -> WiredSettings {
    let extra = match kind {
        WiredKind::Action => Extra::Delay(0),
        WiredKind::Condition => Extra::Quantifier(0),
        WiredKind::Selector => Extra::Selector { filter: false, inverse: false },
        _ => Extra::None,
    };
    WiredSettings { id, extra, ..WiredSettings::default() }
}

impl Hotel {
    fn new(width: i32, length: i32, floor: i32) -> Self {
        Self::with(kinds(), [CHAIR.to_owned()].into(), (width, length), floor)
    }

    pub fn with(kinds: Rc<Kinds>, stateful: HashSet<String>, (width, length): (i32, i32), floor: i32) -> Self {
        let floors = vec![Some(floor); (width * length) as usize];
        let mut look = RoomLook { width, length, floor: floors.into(), ..RoomLook::default() };
        let tile = RoomFurni { class: TILE.into(), place: place(width - 2, length - 2, 0), z: f64::from(floor), state: None };
        look.furni.insert(1, tile);
        Self {
            kinds,
            stateful,
            look,
            boxes: Vec::new(),
            dialogs: HashMap::new(),
            labels: HashMap::new(),
            shows_no: Vec::new(),
            refuses_dialogs: false,
            stock: Vec::new(),
            lent: Vec::new(),
            next_id: 500,
            height: 0.0,
            names: Vec::new(),
            saves: Vec::new(),
            poses: Vec::new(),
            refuses_offers: false,
            gives_no: "",
            forgets_colours: false,
            stuck_tile: (0, 0),
            is_silent: false,
            deaf_moves: 0,
            looks: 0,
            loses_moves_of: None,
            dropped: HashSet::new(),
            room_for: usize::MAX,
            walls: Some(Walls::default()),
            on_wall: BTreeMap::new(),
            frames: Vec::new(),
            clicks: VecDeque::new(),
            floor_clicks: VecDeque::new(),
            carried: Vec::new(),
            taken_down: Vec::new(),
            facings: Facings::new(),
            refusal: "room.error.max_furniture",
            too_fast_ms: 0.0,
            last_placed: -1_000.0,
            notes: Vec::new(),
        }
    }

    fn seen(&self, wish: &Wish) -> RoomLook {
        let furni = |is_seen: &dyn Fn(i32, &RoomFurni) -> bool| {
            let all = self.look.furni.iter().filter(|(id, furni)| is_seen(**id, furni));
            RoomLook { furni: all.map(|(id, furni)| (*id, furni.clone())).collect(), ..RoomLook::default() }
        };
        match wish {
            Wish::Floor => RoomLook { furni: HashMap::new(), dress: HashMap::new(), ..self.look.clone() },
            Wish::Around((x, y), reach) => furni(&|_, furni| (furni.place.x - x).abs().max((furni.place.y - y).abs()) <= *reach),
            Wish::Furni(ids) => furni(&|id, _| ids.contains(&id)),
            Wish::Dress(ids) => {
                let dress = self.look.dress.iter().filter(|(id, _)| ids.contains(id));
                RoomLook { dress: dress.map(|(id, dress)| (*id, dress.clone())).collect(), ..RoomLook::default() }
            }
            Wish::ToHang(class) => {
                RoomLook { owned: self.frames.iter().find(|(_, own, _)| own == class).map(|(item, ..)| *item), ..RoomLook::default() }
            }
            Wish::OnWall(ids) => {
                let seen = self.on_wall.iter().filter(|(id, _)| ids.contains(id));
                RoomLook { on_wall: seen.map(|(id, (class, _, _, state))| (*id, (class.clone(), *state))).collect(), ..RoomLook::default() }
            }
            Wish::Facings(_) => RoomLook { facings: self.facings.clone(), ..RoomLook::default() },
            Wish::Owned(class) => {
                let owned = self.stock.iter().find(|(_, own)| own == class).map(|(item, _)| *item);
                RoomLook { owned, ..RoomLook::default() }
            }
        }
    }

    fn add(&mut self, id: i32, class: &str, at: Place, z: f64, state: Option<i32>) {
        self.look.furni.insert(id, RoomFurni { class: class.into(), place: at, z, state });
        if let Some(kind) = WiredKind::of(class) {
            self.boxes.push((kind, settings(id, kind)));
        }
    }

    fn has_scene(&self, id: i32, settings: &[u8]) -> bool {
        let scene = dialogs::scene(settings);
        scene.is_some() && self.dialogs.iter().any(|(other, settings)| *other != id && dialogs::scene(settings) == scene)
    }

    fn wired(&mut self, id: i32) -> &mut (WiredKind, WiredSettings) {
        self.boxes.iter_mut().find(|(_, wired)| wired.id == id).unwrap()
    }

    fn top(&self, id: i32, at: Place) -> f64 {
        let tile = self.look.furni[&1].place;
        let is_on_tile = (tile.x..tile.x + 2).contains(&at.x) && (tile.y..tile.y + 2).contains(&at.y);
        if is_on_tile && id != 1 { self.height } else { f64::from(self.look.height(at.x, at.y).unwrap()) }
    }

    fn put<T>(&mut self, job: &Job<T>, class: &str, at: Place) {
        if self.room_for == 0 {
            return job.heard(|heard| heard.refuse(format!("furni_placement_error {}", self.refusal)));
        }
        self.room_for -= 1;
        self.dropped.insert((at.x, at.y));
        self.next_id += 1;
        let (id, z) = (self.next_id, self.top(self.next_id, at));
        self.add(id, class, at, z, self.stateful.contains(class).then_some(0));
        job.heard(|heard| heard.added.push_back(Added { id, class: class.into(), at: (at.x, at.y) }));
    }

    /// Hangs one of yours, or one of the club.
    fn hang<T>(&mut self, job: &Job<T>, from: Supply, class: &str, hook: Hook) {
        let (class, text) = match from {
            Supply::Owned(item) => {
                let index = self.frames.iter().position(|(own, ..)| *own == item).unwrap();
                let (_, class, text) = self.frames.remove(index);
                (class, text)
            }
            Supply::Lent => (class, "0"),
        };
        self.next_id += 1;
        let id = self.next_id;
        self.on_wall.insert(id, (class.to_owned(), hook, text.to_owned(), 0));
        let arrival = Arrival { id, class: class.to_owned(), hook, text: text.to_owned(), state: 0, is_yours: true };
        job.heard(|heard| heard.hung.push_back(arrival));
    }

    fn click<T>(&mut self, job: &Job<T>, Carry { what, goes, group, .. }: Carry) {
        self.carried.push((what.class.to_string(), goes.is_some()));
        assert_eq!(group.is_empty(), goes.is_some());
        if !group.is_empty()
            && let Some(aim) = self.floor_clicks.pop_front()
        {
            return job.heard(|heard| heard.clicked = Some(Clicked::Around(aim)));
        }
        let Some(place) = self.clicks.pop_front().expect("the player is not asked again") else {
            return job.heard(|heard| heard.clicked = Some(Clicked::GivenUp));
        };
        let hook = goes.unwrap_or(Hook::read(place).unwrap());
        job.heard(|heard| {
            if what.from == Supply::Lent {
                heard.offers.insert(what.class.to_string(), 88);
            }
            heard.clicked = Some(Clicked::Hung(hook));
        });
        self.hang(job, what.from, &what.class, hook);
    }

    fn answer<T>(&mut self, now: f64, job: &Job<T>, order: Order) {
        if matches!(order, Order::PlaceOwned { .. } | Order::PlaceLent { .. }) {
            let passed = now - std::mem::replace(&mut self.last_placed, now);
            if passed < self.too_fast_ms {
                let why = "furni_placement_error message=${room.error.placements_too_fast}";
                return job.heard(|heard| heard.refuse(why.into()));
            }
        }
        match order {
            Order::PlaceOwned { item, place } => {
                let index = self.stock.iter().position(|(owned, _)| *owned == item).unwrap();
                let (_, class) = self.stock.remove(index);
                job.heard(|heard| heard.gone.push(item));
                self.put(job, class, place);
            }
            Order::PlaceLent { .. } if self.refuses_offers => {}
            Order::PlaceLent { class, .. } if &*class == self.gives_no => {}
            Order::PlaceLent { class, place, colour } => {
                assert!(self.kinds.of(&class).unwrap().is_lent);
                self.lent.push((class.to_string(), colour));
                self.put(job, &class, place);
                if let Some(colour) = colour.filter(|_| !self.forgets_colours) {
                    self.look.dress.insert(self.next_id, Dress::Colour(colour));
                }
            }
            Order::Paint { id, colour } => _ = self.look.dress.insert(id, Dress::Colour(colour)),
            Order::Move { id: 1, .. } if self.stuck_tile.0 == 0 && self.stuck_tile.1 > 0 => self.stuck_tile.1 -= 1,
            Order::Move { id, place } => {
                self.stuck_tile.0 = self.stuck_tile.0.saturating_sub(usize::from(id == 1));
                let is_floor = self.look.height(place.x, place.y).is_some();
                if is_floor && self.loses_moves_of.take_if(|lost| *lost == id).is_none() {
                    let z = self.top(id, place);
                    let furni = self.look.furni.get_mut(&id).unwrap();
                    (furni.place, furni.z) = (place, z);
                }
            }
            Order::Raise { id, centimeters } => {
                assert_eq!(id, 1);
                self.height = f64::from(centimeters) / 100.0;
            }
            Order::SetBackground { id, values } => {
                assert_eq!(values.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(), ["imageUrl", "offsetX", "offsetY", "offsetZ"]);
                let values = values.into_iter().map(|(_, value)| value).collect::<Vec<_>>();
                self.look.dress.insert(id, Dress::Background(values.try_into().unwrap()));
            }
            Order::SetState { id, state } => self.look.furni.get_mut(&id).unwrap().state = Some(state),
            Order::Use(id) => {
                let state = &mut self.look.furni.get_mut(&id).unwrap().state;
                *state = state.map(|state| (state + 1) % 3);
            }
            Order::HangOwned { item, hook } => self.hang(job, Supply::Owned(item), "", hook),
            Order::HangLent { offer, hook } => self.hang(job, Supply::Lent, if offer == 77 { LAMP } else { MIRROR }, hook),
            Order::MoveOnWall { .. } if self.deaf_moves > 0 => self.deaf_moves -= 1,
            Order::MoveOnWall { id, hook } => {
                self.on_wall.get_mut(&id).unwrap().1 = hook;
                job.heard(|heard| heard.moved.insert(id, hook));
            }
            Order::UseOnWall(id) => {
                let state = &mut self.on_wall.get_mut(&id).unwrap().3;
                *state = (*state + 1) % 3;
            }
            Order::TakeDown(id) => {
                assert!(self.on_wall.remove(&id).is_some());
                self.taken_down.push(id);
            }
            Order::Carry(carry) => self.click(job, carry),
            Order::LeaveCarried => panic!("the player is still there"),
            Order::OpenWired(id) | Order::OpenDialog(id) if self.shows_no.contains(&&*self.look.furni[&id].class) => {}
            Order::OpenDialog(id) => {
                let settings = self.dialogs[&id].clone();
                job.heard(|heard| heard.dialogs.insert(id, settings));
            }
            Order::SaveDialog { .. } if self.is_silent => {}
            Order::SaveDialog { .. } if self.refuses_dialogs => {
                job.heard(|heard| heard.saved = Some(Saved::Refused("There is already one".into())));
            }
            Order::SaveDialog { id, settings } if self.has_scene(id, &settings) => {
                job.heard(|heard| heard.saved = Some(Saved::Taken));
            }
            Order::SaveDialog { id, settings } => {
                assert!(self.saves.is_empty(), "the windows go before the wired");
                self.dialogs.insert(id, settings);
                job.heard(|heard| heard.saved = Some(Saved::Well));
            }
            Order::SaveLabelText { .. } | Order::SaveLabelLook { .. } if self.is_silent => {}
            Order::SaveLabelText { id, text } => {
                let label = Label { text, ..self.labels.get(&id).cloned().unwrap_or_default() };
                self.labels.insert(id, label.clone());
                job.heard(|heard| heard.labels.insert(id, label));
            }
            Order::SaveLabelLook { id, label } => {
                self.looks += 1;
                let label = Label { text: self.labels[&id].text.clone(), ..label };
                self.labels.insert(id, label.clone());
                job.heard(|heard| heard.labels.insert(id, label));
            }
            Order::OpenWired(id) => {
                let (kind, wired) = self.wired(id).clone();
                job.heard(|heard| heard.wired.insert(id, (kind, wired)));
            }
            Order::AskVariables => {
                let named = |(name, id): &(String, String)| Named { id: id.clone(), name: name.clone(), is_custom: true };
                let variables = self.names.iter().map(named).collect();
                job.heard(|heard| (heard.variables, heard.has_all_variables) = (variables, true));
            }
            Order::SaveWired(kind, wired) => self.save(now, job, kind, wired),
        }
    }

    fn save<T>(&mut self, now: f64, job: &Job<T>, kind: WiredKind, wired: WiredSettings) {
        self.saves.push((now, kind));
        if self.is_silent {
            return;
        }
        let class = self.look.furni[&wired.id].class.clone();
        let is_known = |id: &String| id == "0" || self.names.iter().any(|(_, known)| known == id);
        let lacks_variable = &*class == MENU && !wired.variable_ids.iter().all(is_known);
        let item = format!("{}\t", wired.config);
        let lacks_menu = &*class == CLICK && !self.boxes.iter().any(|(_, own)| own.config.starts_with(&item));
        if lacks_variable || lacks_menu {
            return job.heard(|heard| heard.saved = Some(Saved::Refused("invalid_item".into())));
        }
        self.poses.extend(wired.items.iter().map(|id| (*id, self.look.furni[id].clone())));
        if kind == WiredKind::Variable {
            self.names.push((wired.config.clone(), format!("9{}", wired.id)));
        }
        let own = self.wired(wired.id);
        assert_eq!(own.0, kind);
        own.1 = wired;
        job.heard(|heard| heard.saved = Some(Saved::Well));
    }

    fn run<T>(&mut self, mut job: Job<T>) -> T {
        let mut waiting: VecDeque<(f64, Order)> = VecDeque::new();
        for step in 0..10_000_000 {
            let now = f64::from(step) * STEP_MS;
            while let Some((_, order)) = waiting.pop_front_if(|(due, _)| *due <= now) {
                self.answer(now, &job, order);
            }
            let done = job.step(now, |wish| self.seen(wish));
            self.notes.extend(job.take_notes());
            waiting.extend(job.take_orders().into_iter().map(|order| (now + 90.0, order)));
            if let Poll::Ready(done) = done {
                return done;
            }
        }
        panic!("the work never ends");
    }

    fn capture_all(&mut self, area: Area) -> Result<Captured, String> {
        let order = Capture { area, may_read_wired: true, labels: heard(&self.labels), walls: self.walls.clone(), only: None };
        self.run(Job::new(|hand| capture(hand, order)))
    }

    fn capture_only(&mut self, area: Area, only: &[FurniId]) -> Preset {
        let (labels, walls) = (heard(&self.labels), self.walls.clone());
        let order = Capture { area, may_read_wired: true, labels, walls, only: Some(only.iter().copied().collect()) };
        self.run(Job::new(|hand| capture(hand, order))).unwrap().preset
    }

    pub fn capture(&mut self, area: Area) -> Preset {
        self.capture_all(area).unwrap().preset
    }

    pub fn build(&mut self, preset: &Preset, root: (i32, i32), change: impl FnOnce(&mut Plan)) -> Result<Report, String> {
        let mut shelf = Shelf::default();
        for (item, class) in &self.stock {
            shelf.entry((*class).to_owned()).or_default().push_back(*item);
        }
        let mut plan = Plan {
            preset: Rc::new(preset.clone()),
            kinds: self.kinds.clone(),
            shelf,
            asks_inventory: false,
            source: Source::InventoryFirst,
            root,
            drop: None,
            skips_missing: false,
            may_wire: true,
            sets_wired: true,
            tile: None,
            pace: Pace { placing: Some(230), moving: 100, wired: 300 },
            checks: 2,
            part: Part::Everything,
            turn: Turn::None,
            walls: self.walls.clone().unwrap_or_default(),
            offers: HashMap::from([(LAMP.to_owned(), 77)]),
        };
        change(&mut plan);
        self.run(Job::new(|hand| build(hand, plan)))
    }

    fn has_noted(&self, text: &str) -> usize {
        self.notes.iter().filter(|note| note.text.starts_with(text)).count()
    }

    fn chairs(&self) -> Vec<&RoomFurni> {
        self.look.furni.values().filter(|furni| &*furni.class == CHAIR).collect()
    }
}

const AREA: Area = Area { x: 1, y: 1, width: 4, length: 3 };

fn furnished() -> Hotel {
    let mut hotel = Hotel::new(12, 12, 1);
    hotel.add(10, CHAIR, place(1, 1, 2), 1.0, Some(2));
    hotel.add(11, CHAIR, place(1, 1, 4), 2.15, Some(1));
    hotel.add(12, ROLLER, place(2, 1, 6), 1.0, None);
    hotel.add(13, TRIGGER, place(4, 3, 0), 1.0, None);
    hotel.add(14, SNAPSHOT, place(4, 3, 0), 1.65, None);
    hotel.add(15, VARIABLE, place(4, 2, 0), 1.0, None);
    hotel.add(16, BACKGROUND, place(3, 1, 0), 4.5, None);
    hotel.add(17, CONDITION, place(4, 3, 0), 2.3, None);
    hotel.add(18, PAINTED, place(2, 3, 0), 1.0, None);
    hotel.add(30, CHAIR, place(8, 8, 0), 1.0, Some(0));
    let background = ["https://example.org/a.png", "3", "-4", "5"].map(str::to_owned);
    hotel.look.dress = HashMap::from([(16, Dress::Background(background)), (18, Dress::Colour([1, 20, 255]))]);
    hotel.names.push(("points".into(), "915".into()));
    let (_, variable) = hotel.wired(15);
    (variable.config, variable.options) = ("points".into(), vec![1, 0]);
    let (_, snapshot) = hotel.wired(14);
    (snapshot.items, snapshot.options) = (vec![11, 30], vec![1, 1, 1, 1]);
    snapshot.config = "11,0,6,2,2,350;30,0,0,8,8,100".into();
    hotel.wired(17).1.variable_ids = vec!["915".into(), "-110".into()];
    hotel
}

pub fn sorted(preset: &Preset) -> Vec<(String, String, i32, Option<String>)> {
    let others = preset.furni.iter().filter(|furni| furni.class_name != TILE);
    let told = others.map(|furni| {
        let at = furni.location;
        (furni.class_name.clone(), format!("{},{},{:.2}", at.x, at.y, at.z), furni.rotation, furni.state.clone())
    });
    let mut furni: Vec<_> = told.collect();
    furni.sort();
    furni
}

#[test]
fn an_area_becomes_a_preset() {
    let preset = furnished().capture(AREA);
    assert_eq!((preset.furni.len(), preset.wired.count(), preset.size()), (9, 4, (4, 3)));
    let snapshot = &preset.wired.effects[0];
    assert_eq!((snapshot.items.len(), snapshot.config.as_str(), snapshot.delay), (1, "", Some(0)));
    assert_eq!(preset.bindings.len(), 1, "the chair outside the area is not remembered");
    let binding = &preset.bindings[0];
    assert_eq!((binding.location.map(|tile| (tile.x, tile.y)), binding.altitude), (Some((1, 1)), Some(250)));
    assert_eq!(preset.wired.variables_map["points"], "915");
    assert_eq!(preset.wired.variables[0].variable_id.as_deref(), Some("915"));
    assert_eq!((preset.ads_backgrounds[0].offset_y.as_str(), preset.recolorables[0].green.as_str()), ("-4", "20"));
    assert_eq!(read_now(&write_now(&preset)).unwrap(), preset);
    let packed = pack_now(&preset);
    assert_eq!(crate::script::tests::finish(|hand| async move { unpack(&hand, &packed).await }).unwrap(), preset);
}

#[test]
fn a_preset_is_built_the_same_in_another_room() {
    let preset = furnished().capture(AREA);
    let mut hotel = Hotel::new(14, 14, 3);
    let home = hotel.look.furni[&1].place;
    hotel.stock = vec![(-70, BACKGROUND), (-71, CHAIR)];
    let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
    assert_eq!(report, Report { wanted: 9, placed: 9, wired: 4, ..Report::default() });
    assert!(hotel.stock.is_empty() && hotel.lent.contains(&(PAINTED.into(), Some([1, 20, 255]))));
    assert_eq!(hotel.look.furni[&1].place, home, "the stacking tile goes back");

    let pose = &hotel.poses[0].1;
    assert_eq!((pose.place, pose.state), (place(6, 7, 6), Some(0)));
    assert!((pose.z - 5.5).abs() < 0.01, "{}", pose.z);
    let saved = |kind| hotel.boxes.iter().find(|(own, _)| *own == kind).unwrap().1.clone();
    let variable = format!("9{}", saved(WiredKind::Variable).id);
    assert_eq!(saved(WiredKind::Condition).variable_ids, [variable, "-110".into()]);
    let order = [WiredKind::Variable, WiredKind::Condition, WiredKind::Action, WiredKind::Trigger];
    assert_eq!(hotel.saves.iter().map(|(_, kind)| *kind).collect::<Vec<_>>(), order);

    let again = hotel.capture(Area { x: 5, y: 6, width: 4, length: 3 });
    assert_eq!(sorted(&again), sorted(&preset));
    assert_eq!(again.ads_backgrounds[0].image_url, preset.ads_backgrounds[0].image_url);
}

#[test]
fn a_furni_that_did_not_move_is_moved_again() {
    let preset = furnished().capture(AREA);
    let mut hotel = Hotel::new(14, 14, 0);
    (hotel.stock, hotel.loses_moves_of) = (vec![(-70, BACKGROUND)], Some(503));
    let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
    assert_eq!((hotel.loses_moves_of, report.misplaced, report.placed), (None, 0, 9));
}

#[test]
fn without_rights_over_the_wired_the_states_are_turned_by_hand() {
    let preset = furnished().capture(AREA);
    let mut hotel = Hotel::new(14, 14, 0);
    hotel.stock = vec![(-70, BACKGROUND)];
    let report = hotel.build(&preset, (5, 6), |plan| plan.may_wire = false).unwrap();
    assert!(report.skips_wired && hotel.saves.is_empty() && report.misplaced == 0);
    let mut states: Vec<_> = hotel.chairs().iter().map(|furni| furni.state).collect();
    states.sort();
    assert_eq!(states, [Some(1), Some(2)]);
}

#[test]
fn a_hotel_that_does_not_answer_is_not_asked_about_every_wired() {
    let preset = furnished().capture(AREA);
    let mut hotel = Hotel::new(14, 14, 0);
    (hotel.is_silent, hotel.stock) = (true, vec![(-70, BACKGROUND)]);
    let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
    assert_eq!((report.placed, report.wired, report.unsaved, report.misplaced), (9, 4, 4, 0));
    assert_eq!(hotel.saves.len(), 9, "three times each of the first three");
    assert!(hotel.chairs().iter().all(|furni| furni.z < 3.0));
}

#[test]
fn what_is_missing_stops_the_preset_or_is_skipped() {
    let preset = furnished().capture(AREA);
    let error = Hotel::new(14, 14, 0).build(&preset, (5, 6), |_| {}).unwrap_err();
    assert!(error.contains(BACKGROUND), "{error}");
    let report = Hotel::new(14, 14, 0).build(&preset, (5, 6), |plan| plan.skips_missing = true).unwrap();
    assert_eq!((report.placed, report.wanted), (8, 9));
    let mut deaf = Hotel::new(14, 14, 0);
    (deaf.refuses_offers, deaf.stock) = (true, vec![(-70, BACKGROUND)]);
    assert!(deaf.build(&preset, (5, 6), |_| {}).unwrap_err().contains("did not place 8 furni"));
}

#[test]
fn a_preset_needs_a_stacking_tile_and_floor_under_it() {
    let preset = furnished().capture(AREA);
    let error = |hotel: &mut Hotel, root| hotel.build(&preset, root, |_| {}).unwrap_err();
    assert!(error(&mut Hotel::new(14, 14, 0), (12, 12)).contains("outside the floor"));
    assert!(error(&mut Hotel::new(14, 14, 0), (40, 40)).contains("no floor"));
    let mut bare = Hotel::new(14, 14, 0);
    bare.look.furni.clear();
    assert!(error(&mut bare, (1, 1)).contains("stacking tile"));
}

fn small_room() -> Hotel {
    let mut hotel = Hotel::new(12, 12, 0);
    hotel.stock.push((900, BACKGROUND));
    hotel
}

#[test]
fn the_furni_drop_where_the_player_chose_and_end_in_the_same_places() {
    let preset = furnished().capture(AREA);
    let built = |drop| {
        let mut hotel = small_room();
        let report = hotel.build(&preset, (2, 2), |plan| plan.drop = drop);
        let dropped = hotel.dropped.clone();
        (report.map(|report| (report, sorted(&hotel.capture(Area { x: 2, y: 2, ..AREA })))), dropped)
    };
    let (free, dropped) = built(None);
    assert!(dropped.contains(&(0, 0)) && !dropped.contains(&(8, 7)));
    let (chosen, chosen_dropped) = built(Some((8, 7)));
    assert_eq!(free.unwrap(), chosen.unwrap());
    assert!(chosen_dropped.contains(&(8, 7)) && !chosen_dropped.contains(&(0, 0)));
    let (nowhere, dropped) = built(Some((40, 40)));
    assert!(nowhere.unwrap_err().contains("Choose another tile") && dropped.is_empty());
}

#[test]
fn the_settings_of_the_player_are_followed() {
    let preset = furnished().capture(AREA);
    let built = |change: fn(&mut Plan)| {
        let mut hotel = small_room();
        (hotel.build(&preset, (2, 2), change), hotel)
    };
    let (usual, quick) = built(|_| {});
    let (slow, slow_hotel) = built(|plan| plan.pace = Pace { placing: Some(1_000), moving: 300, wired: 2_000 });
    assert_eq!(usual, slow);
    let end = |hotel: &Hotel| hotel.saves.last().unwrap().0;
    assert!(end(&slow_hotel) > end(&quick) + 5_000.0);
    assert_eq!(usual, built(|plan| plan.tile = Some((2, 2))).0);
    assert!(built(|plan| plan.tile = Some((4, 4))).0.unwrap_err().contains("4 x 4"));
    let (without, hotel) = built(|plan| plan.sets_wired = false);
    let without = without.unwrap();
    assert!(hotel.saves.is_empty() && !without.skips_wired && without.placed == 9 && without.wired == 0);
}

#[test]
fn a_full_room_ends_the_placing_and_the_rest_is_still_built() {
    let preset = furnished().capture(AREA);
    let built = |skips_missing| {
        let mut hotel = small_room();
        hotel.room_for = 4;
        (hotel.build(&preset, (2, 2), |plan| plan.skips_missing = skips_missing), hotel)
    };
    assert!(built(false).0.unwrap_err().contains("the room is full"));
    let (report, hotel) = built(true);
    let report = report.unwrap();
    assert!(report.is_full && report.placed == 4 && report.misplaced == 0);
    assert!(report.told().iter().any(|line| line.contains("The room is full")));
    let whole = "The hotel refuses it: furni_placement_error room.error.max_furniture";
    assert_eq!(hotel.has_noted(whole), hotel.has_noted("The hotel refuses it"));
    assert!(hotel.has_noted("The hotel refuses it") > 0);
    assert!(hotel.notes.iter().any(|note| note.weight == Weight::Title && note.text.starts_with("Moving")));
    assert!(hotel.has_noted("Dropping") < 8, "it does not go on asking");
}

#[test]
fn a_hotel_that_refuses_every_furni_is_not_asked_for_all_of_them() {
    let mut old = Hotel::new(12, 12, 0);
    for id in 100..200 {
        old.add(id, CHAIR, place(1 + id % 3, 1 + id % 2, 0), f64::from(id - 100) / 10.0, Some(0));
    }
    let preset = old.capture(AREA);
    assert_eq!(preset.furni.len(), 100);
    let mut hotel = Hotel::new(12, 12, 0);
    (hotel.room_for, hotel.refusal) = (30, "something.else");
    let report = hotel.build(&preset, (2, 2), |plan| plan.skips_missing = true).unwrap();
    assert!(report.is_refused && !report.is_full && report.placed == 30);
    assert!(report.told().iter().any(|line| line.contains("in a row")));
    assert!(hotel.has_noted("Dropping") < 60);
}

#[test]
fn furni_refused_for_going_too_fast_are_placed_again() {
    let preset = furnished().capture(AREA);
    for too_fast_ms in [240.0, 400.0] {
        let mut hotel = Hotel::new(14, 14, 0);
        hotel.stock = vec![(-70, BACKGROUND), (-71, CHAIR), (-72, CHAIR), (-73, VARIABLE)];
        hotel.too_fast_ms = too_fast_ms;
        let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
        assert_eq!((report.placed, report.unsaved, report.misplaced), (9, 0, 0), "{too_fast_ms}: {:#?}", hotel.notes);
        assert!(hotel.stock.is_empty(), "what was refused is still in the inventory and is used");
        assert!(hotel.notes.iter().any(|note| note.text.contains("too_fast")));
        assert_eq!(hotel.look.furni.len(), 10, "nothing is placed twice");
        assert_eq!(sorted(&hotel.capture(Area { x: 5, y: 6, ..AREA })), sorted(&preset));
    }
}

#[test]
fn a_wired_without_its_variable_is_told_and_not_counted() {
    let mut preset = furnished().capture(AREA);
    let variable = preset.wired.variables[0].wired_id;
    preset.furni.retain(|furni| furni.id != variable);
    let preset = read_now(&write_now(&preset)).unwrap();
    let mut hotel = small_room();
    let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved), (3, 1));
    assert!(report.told().iter().any(|line| line.contains("the wired that use them do not work: points.")));
    assert!(hotel.has_noted("It uses variables that are not in the room: points") > 0, "{:#?}", hotel.notes);
}

#[test]
fn a_garbled_preset_is_built_with_its_accents() {
    let garbled = |text: &str| text.bytes().map(char::from).collect::<String>();
    let mut preset = furnished().capture(AREA);
    preset.wired.variables[0].config = garbled("posición");
    let map = std::mem::take(&mut preset.wired.variables_map);
    preset.wired.variables_map = map.into_values().map(|id| (garbled("posición"), id)).collect();
    let preset = read_now(&write_now(&preset)).unwrap();
    let mut hotel = small_room();
    let report = hotel.build(&preset, (5, 6), |_| {}).unwrap();
    assert_eq!((report.unsaved, hotel.names[0].0.as_str()), (0, "posición"));
}

#[test]
fn a_menu_is_set_up_before_the_wired_that_wait_for_its_click() {
    let mut old = Hotel::new(12, 12, 0);
    for (id, class) in [(100, VARIABLE), (101, CLICK), (102, MENU)] {
        old.add(id, class, place(1, id - 99, 0), 0.0, None);
    }
    old.names = vec![("points".into(), "915".into())];
    old.wired(100).1.config = "points".into();
    old.wired(101).1.config = "wave".into();
    let menu = &mut old.wired(102).1;
    (menu.config, menu.variable_ids) = ("wave\tWave".into(), vec!["915".into(), "0".into()]);
    let mut preset = old.capture(AREA);
    let mut hotel = Hotel::new(12, 12, 0);
    let report = hotel.build(&preset, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved, report.lacks.len()), (3, 0, 0), "{:#?}", hotel.notes);

    preset.furni.retain(|furni| furni.class_name != VARIABLE);
    let preset = read_now(&write_now(&preset)).unwrap();
    let report = Hotel::new(12, 12, 0).build(&preset, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved, report.lacks), (2, 2, ["points".to_owned()].into()));
}

/// Two windows, a wired, an old one and a contract.
fn with_dialogs() -> Hotel {
    let mut hotel = Hotel::new(12, 12, 0);
    for (id, class) in [(200, SCENE), (201, WARNING), (202, CLICK), (203, OLD_CONDITION), (204, CONTRACT)] {
        hotel.add(id, class, place(id - 199, 1, 0), 0.0, None);
    }
    let [scene, _, warning, ..] = dialogs::tests::all();
    hotel.dialogs = HashMap::from([(200, scene), (201, warning)]);
    hotel.wired(203).1.config = "old".into();
    hotel
}

const ROW: Area = Area { x: 1, y: 1, width: 5, length: 1 };

#[test]
fn the_windows_of_the_wired_are_built_with_their_texts() {
    let mut old = with_dialogs();
    old.boxes.retain(|(_, wired)| wired.id != 202);
    old.look.furni.remove(&202);
    let captured = old.capture_all(ROW).unwrap();
    assert_eq!((captured.unread, captured.contracts, captured.preset.count_wired()), (0, 1, 3));
    let packed = pack_now(&captured.preset);
    let kept = crate::script::tests::finish(|hand| async move { unpack(&hand, &packed).await }).unwrap();
    assert_eq!(kept, captured.preset);
    assert_eq!(read_now(&write_now(&kept)).unwrap(), kept);

    let mut hotel = Hotel::new(12, 12, 0);
    let report = hotel.build(&kept, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved, report.contracts), (3, 0, 1), "{:#?}", hotel.notes);
    assert!(report.told().contains(&"Contracts to set up by hand: 1.".to_owned()));
    let built = |class: &str| {
        let (id, _) = hotel.look.furni.iter().find(|(_, furni)| &*furni.class == class).unwrap();
        hotel.dialogs[id].clone()
    };
    assert_eq!([built(SCENE), built(WARNING)], [old.dialogs[&200].clone(), old.dialogs[&201].clone()]);
    assert_eq!(hotel.boxes.iter().find(|(kind, _)| *kind == WiredKind::Condition).unwrap().1.config, "old");
}

#[test]
fn a_preset_without_windows_is_kept_as_always_and_a_broken_window_is_left_out() {
    let mut preset = furnished().capture(AREA);
    let before = pack_now(&preset);
    let chair = preset.furni.iter().find(|furni| furni.class_name == CHAIR).unwrap().id;
    preset.dialogs = vec![crate::format::Dialog { furni_id: chair, settings: dialogs::tests::all()[0].clone() }];
    assert!(pack_now(&preset).starts_with(&before), "the plugins of before read what they know");
    assert!(read_now(&write_now(&preset)).unwrap().dialogs.is_empty(), "a chair is not a window");
    let mut preset = with_dialogs().capture(ROW);
    preset.dialogs[0].settings.pop();
    assert_eq!(read_now(&write_now(&preset)).unwrap().dialogs.len(), 1);
}

#[test]
fn a_window_or_an_old_wired_that_shows_nothing_does_not_stop_the_saving() {
    let mut hotel = with_dialogs();
    hotel.shows_no = vec![WARNING, OLD_CONDITION];
    let captured = hotel.capture_all(ROW).unwrap();
    assert_eq!((captured.unread, captured.preset.furni.len(), captured.preset.count_wired()), (2, 5, 2));
    hotel.shows_no.push(CLICK);
    assert_eq!(hotel.capture_all(ROW), Err("Stopped: the hotel did not show 1 of the 4 wired.".into()));
}

#[test]
fn a_window_that_is_refused_is_told_and_not_counted() {
    let mut preset = with_dialogs().capture(ROW);
    preset.wired = Default::default();
    let mut hotel = Hotel::new(12, 12, 0);
    hotel.refuses_dialogs = true;
    let report = hotel.build(&preset, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved), (2, 2));
    assert_eq!(hotel.has_noted("The hotel refuses its settings: There is already one"), 2);
}

#[test]
fn a_second_copy_of_a_scene_gets_another_identifier_and_its_trigger_follows() {
    let mut old = with_dialogs();
    old.boxes.retain(|(_, wired)| wired.id != 202);
    old.look.furni.remove(&202);
    old.add(205, WAITS, place(5, 1, 0), 0.0, None);
    old.wired(205).1.config = "cutscene.scene.1\twarning.primary".into();
    let preset = old.capture(ROW);
    let mut hotel = Hotel::new(12, 12, 0);
    for (row, name) in [(2, "scene"), (4, "scene_2"), (6, "scene_3")] {
        hotel.saves.clear();
        let report = hotel.build(&preset, (2, row), |_| {}).unwrap();
        assert_eq!(report.unsaved, 0, "{:#?}", hotel.notes);
        let built = hotel.dialogs.values().filter_map(|settings| dialogs::scene(settings)).filter(|built| built == name);
        assert_eq!(built.count(), 1);
        let wanted = format!("cutscene.{name}.1\twarning.primary");
        assert_eq!(hotel.boxes.iter().filter(|(_, wired)| wired.config == wanted).count(), 1);
    }
    assert_eq!(hotel.has_noted("The room already has a scene window scene: this one is scene_3"), 1);
}

fn heard(labels: &HashMap<i32, Label>) -> Labels {
    let mut heard = Labels::default();
    let labels: Vec<_> = labels.iter().map(|(id, label)| (*id, label.clone())).collect();
    heard.hear_all(Fields::new(labels::tests::told(&labels)));
    heard
}

/// Three labels, the last one as it comes from the shop.
fn with_labels() -> Hotel {
    let mut hotel = with_dialogs();
    for (id, x) in [(210, 1), (211, 2), (212, 3)] {
        hotel.add(id, LABEL, place(x, 2, 0), 0.0, None);
    }
    let secret = Label { text: "only text".into(), ..Label::default() };
    hotel.labels = HashMap::from([(210, labels::tests::label("¡Sí!\rniño 100%", 7)), (211, secret)]);
    hotel
}

const ROWS: Area = Area { length: 2, ..ROW };

#[test]
fn the_labels_are_built_with_their_texts_and_colours() {
    let mut old = with_labels();
    old.boxes.retain(|(_, wired)| wired.id != 202);
    old.look.furni.remove(&202);
    let captured = old.capture_all(ROWS).unwrap();
    assert_eq!((captured.untold, captured.preset.labels.len(), captured.preset.count_wired()), (0, 2, 5));
    let packed = pack_now(&captured.preset);
    let kept = crate::script::tests::finish(|hand| async move { unpack(&hand, &packed).await }).unwrap();
    assert_eq!(kept, captured.preset);
    assert_eq!(read_now(&write_now(&kept)).unwrap(), kept);

    let mut hotel = Hotel::new(12, 12, 0);
    let report = hotel.build(&kept, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved, hotel.looks), (5, 0, 1), "{:#?}", hotel.notes);
    let built: HashMap<i32, &Label> = hotel.labels.iter().map(|(id, label)| (hotel.look.furni[id].place.x, label)).collect();
    assert_eq!(built, HashMap::from([(2, &old.labels[&210]), (3, &old.labels[&211])]));
}

#[test]
fn a_preset_with_labels_and_no_windows_is_kept() {
    let mut preset = with_labels().capture(ROWS);
    preset.dialogs.clear();
    let packed = pack_now(&preset);
    assert_eq!(crate::script::tests::finish(|hand| async move { unpack(&hand, &packed).await }).unwrap(), preset);
    preset.labels[0].furni_id = preset.furni.iter().find(|furni| furni.class_name != LABEL).unwrap().id;
    assert_eq!(read_now(&write_now(&preset)).unwrap().labels.len(), 1, "a wired is not a label");
}

#[test]
fn the_labels_that_were_not_heard_or_may_not_be_seen_are_told() {
    let mut hotel = with_labels();
    hotel.look.furni.retain(|_, furni| &*furni.class == LABEL);
    let mut capture_with = |may_read_wired, labels| {
        let order = Capture { area: ROWS, may_read_wired, labels, walls: None, only: None };
        let captured = hotel.run(Job::new(|hand| capture(hand, order))).unwrap();
        (captured.untold, captured.skips_wired, captured.preset.labels.len())
    };
    assert_eq!(capture_with(true, Labels::default()), (3, false, 0));
    let hidden = Label { visibility: 1, ..labels::tests::label("hidden", 7) };
    let labels = HashMap::from([(210, hidden), (211, labels::tests::label("open", 7))]);
    assert_eq!(capture_with(true, heard(&labels)), (0, false, 2));
    assert_eq!(capture_with(false, heard(&labels)), (0, true, 1));
}

#[test]
fn a_hotel_that_says_nothing_about_the_labels_does_not_stop_the_building() {
    let mut preset = with_labels().capture(ROWS);
    preset.dialogs.clear();
    preset.wired = Default::default();
    let mut hotel = Hotel::new(12, 12, 0);
    hotel.is_silent = true;
    let report = hotel.build(&preset, (2, 2), |_| {}).unwrap();
    assert_eq!((report.wired, report.unsaved), (2, 2));
}

#[test]
fn a_large_inventory_is_asked_for_each_furni() {
    let preset = furnished().capture(AREA);
    let mut hotel = Hotel::new(14, 14, 3);
    hotel.stock = vec![(-70, BACKGROUND), (-71, CHAIR), (-72, CHAIR), (-73, CHAIR)];
    let empty = |plan: &mut Plan| (plan.shelf, plan.asks_inventory) = (Shelf::default(), true);
    let report = hotel.build(&preset, (5, 6), empty).unwrap();
    assert_eq!((report.placed, hotel.stock.as_slice()), (9, [(-73, CHAIR)].as_slice()));
}

fn poles(count: i32) -> Preset {
    let mut old = Hotel::new(12, 12, 0);
    for n in 0..count {
        old.add(100 + n, VIOLET_POLE, place(1 + n % 4, 1, 0), f64::from(n), None);
    }
    old.add(200, CHAIR, place(2, 2, 0), 0.0, Some(0));
    old.capture(AREA)
}

#[test]
fn a_block_that_the_club_does_not_give_is_placed_as_the_one_that_can_be_painted() {
    for (count, forgets_colours) in [(1, false), (7, false), (7, true)] {
        let mut hotel = Hotel::new(14, 14, 0);
        (hotel.gives_no, hotel.forgets_colours) = (VIOLET_POLE, forgets_colours);
        let report = hotel.build(&poles(count), (5, 6), |_| {}).unwrap();
        let count = count as usize;
        assert_eq!(report, Report { wanted: count + 1, placed: count + 1, swapped: count, ..Report::default() }, "{:#?}", hotel.notes);
        let placed: Vec<_> = hotel.look.furni.iter().filter(|(_, furni)| &*furni.class == ANY_POLE).collect();
        assert_eq!(placed.len(), count);
        assert!(placed.iter().all(|(id, _)| hotel.look.dress.get(id) == Some(&Dress::Colour(VIOLET))));
        let heights: HashSet<i32> = placed.iter().map(|(_, furni)| furni.z.round() as i32).collect();
        assert_eq!(heights, (0..count as i32).collect());
        assert!(hotel.lent.iter().all(|(class, colour)| class != ANY_POLE || *colour == Some(VIOLET)));
        assert_eq!(hotel.has_noted("Painting"), usize::from(forgets_colours));
        assert!(report.told().iter().any(|line| line.contains("replaced by the recolourable ones")));
    }
}

#[test]
fn a_block_that_the_club_gives_is_not_replaced() {
    let mut hotel = Hotel::new(14, 14, 0);
    let report = hotel.build(&poles(7), (5, 6), |_| {}).unwrap();
    assert_eq!((report.placed, report.swapped), (8, 0));
    assert!(hotel.lent.iter().all(|(class, _)| class != ANY_POLE));
    let mut hotel = Hotel::new(14, 14, 0);
    (hotel.gives_no, hotel.stock) = (VIOLET_POLE, vec![(-70, CHAIR)]);
    let change = |plan: &mut Plan| (plan.source, plan.skips_missing) = (Source::OnlyInventory, true);
    assert_eq!(hotel.build(&poles(7), (5, 6), change).unwrap().placed, 1, "the club is not asked for it");
    assert!(hotel.lent.is_empty());
}

#[test]
fn what_stays_at_another_height_is_moved_again_or_told() {
    let preset = poles(7);
    let built = |stuck| {
        let mut hotel = Hotel::new(14, 14, 0);
        hotel.stuck_tile = stuck;
        (hotel.build(&preset, (5, 6), |_| {}).unwrap(), hotel)
    };
    let (report, hotel) = built((2, 3));
    assert!(hotel.has_noted("Not in its place") > 0, "{:#?}", hotel.notes);
    assert_eq!((report.misplaced, report.uneven), (0, 0), "{:#?}", hotel.notes);
    let (report, hotel) = built((2, usize::MAX));
    assert!(report.misplaced == 0 && report.uneven > 0);
    assert!(report.told().iter().any(|line| line.contains("not at their height")));
    assert!(hotel.has_noted("The stacking tile does not go to") > 0);
}

/// Builds one from a file: `PRESET=… cargo test --release builds_a_file -- --ignored --nocapture`.
#[test]
#[ignore = "it needs a file with a preset"]
fn builds_a_file() {
    let text = std::fs::read(std::env::var("PRESET").unwrap()).unwrap();
    let preset = read_now(&String::from_utf8_lossy(&text)).unwrap();
    let classes: HashSet<String> = preset.furni.iter().map(|furni| furni.class_name.clone()).collect();
    let stateful = preset.furni.iter().filter(|furni| furni.state.is_some()).map(|furni| furni.class_name.clone()).collect();
    let kind = |class: &String| Kind { class: (**class).into(), name: (**class).into(), size: (1, 1), is_lent: true, colour: None };
    let tile = Kind { class: TILE.into(), name: TILE.into(), size: (2, 2), is_lent: false, colour: None };
    let kinds = Rc::new(Kinds::new(classes.iter().filter(|class| *class != TILE).map(kind).chain([tile])));
    let (width, length) = preset.size();
    let mut hotel = Hotel::with(kinds, stateful, (width + 6, length + 6), 0);
    let report = hotel.build(&preset, (1, 1), |_| {});
    println!("{width} x {length}, {} furni, {} wired, {} notes: {report:?}", preset.furni.len(), preset.wired.count(), hotel.notes.len());
    let trouble = hotel.notes.iter().filter(|note| note.weight == Weight::Trouble);
    trouble.take(20).for_each(|note| println!("! {}", note.text));
    println!("saved {} wired, last at {:?} ms", hotel.saves.len(), hotel.saves.last());
}

/// The room of the furni, with something on its walls.
fn with_walls(hanging: &[(i32, &str, &str, &str)]) -> Hotel {
    let mut hotel = furnished();
    hotel.look.floor = begins_at_1(&hotel.look);
    let mut walls = Walls::default();
    walls.enter();
    for (id, class, place, text) in hanging {
        walls.hear_one(Fields::new(crate::walls::tests::told((*id, place, text))));
        hotel.on_wall.insert(*id, ((*class).into(), Hook::read(place).unwrap(), (*text).into(), text.parse().unwrap_or(0)));
    }
    hotel.walls = Some(walls);
    hotel
}

fn begins_at_1(look: &RoomLook) -> Rc<[Option<i32>]> {
    let is_wall = |index: usize| index < look.width as usize || index.is_multiple_of(look.width as usize);
    look.floor.iter().enumerate().map(|(index, tile)| tile.filter(|_| !is_wall(index))).collect()
}

/// A room whose floor begins at the tile 1, 1, with a wall behind it on both sides.
fn walled() -> Hotel {
    let mut hotel = Hotel::new(14, 14, 0);
    hotel.look.floor = begins_at_1(&hotel.look);
    hotel.stock = vec![(-70, BACKGROUND)];
    hotel
}

fn hanging(hotel: &Hotel) -> Vec<(&str, String, &str, i32)> {
    let mut all: Vec<_> = hotel.on_wall.values().map(|(class, hook, text, state)| (&**class, hook.written(), &**text, *state)).collect();
    all.sort();
    all
}

const LEFT_LAMP: (i32, &str, &str, &str) = (90, LAMP, ":w=0,2 l=6,58 l", "2");
const RIGHT_LAMP: (i32, &str, &str, &str) = (91, LAMP, ":w=2,0 l=14,52 r", "0");
const RIGHT_MIRROR: (i32, &str, &str, &str) = (92, MIRROR, ":w=3,0 l=8,46 r", "0");

#[test]
fn what_hangs_over_an_area_is_saved_with_it() {
    let far = (93, LAMP, ":w=8,0 l=14,52 r", "0");
    let note = (94, "post_it", ":w=1,0 l=14,52 r", "FFFF33 hello");
    let mut hotel = with_walls(&[LEFT_LAMP, RIGHT_LAMP, RIGHT_MIRROR, far, note]);
    let captured = hotel.capture_all(AREA).unwrap();
    let preset = captured.preset;
    assert_eq!((captured.notes, captured.skips_walls), (1, false));
    assert_eq!(preset.walls.iter().map(|hung| (&*hung.class_name, hung.state)).collect::<Vec<_>>(), [(LAMP, 2), (LAMP, 0), (MIRROR, 0)]);
    assert_eq!(read_now(&write_now(&preset)).unwrap(), preset);
    let packed = pack_now(&preset);
    assert_eq!(crate::pack::Model::of(&preset).walls, preset.walls);
    assert_eq!(crate::script::tests::finish(|hand| async move { unpack(&hand, &packed).await }).unwrap(), preset);

    hotel.walls = Some(Walls::default());
    let unheard = hotel.capture_all(AREA).unwrap();
    assert!(unheard.skips_walls && unheard.preset.walls.is_empty());
    hotel.walls = None;
    let without = hotel.capture_all(AREA).unwrap();
    assert!(!without.skips_walls && without.preset == Preset { walls: Vec::new(), ..preset });
}

#[test]
fn a_wall_alone_is_a_preset_too() {
    let mut hotel = with_walls(&[(93, LAMP, ":w=8,0 l=14,52 r", "0")]);
    let preset = hotel.capture(Area { x: 7, y: 1, width: 3, length: 2 });
    assert_eq!((preset.furni.len(), preset.walls.len()), (0, 1));
    assert_eq!(read_now(&write_now(&preset)).unwrap(), preset);
    let mut room = walled();
    room.clicks = [Some(":w=5,0 l=3,40 r")].into();
    let report = room.build(&preset, (0, 0), |_| {}).unwrap();
    assert_eq!((report.told(), room.carried.len()), (vec!["Furni hung on the walls: 1 of 1.".to_owned()], 1), "there is no wall at 0, 0");
}

#[test]
fn the_walls_go_with_the_floor() {
    let preset = with_walls(&[LEFT_LAMP, RIGHT_LAMP, RIGHT_MIRROR]).capture(AREA);
    let mut hotel = walled();
    hotel.frames = vec![(-5, MIRROR, "0")];
    let report = hotel.build(&preset, (1, 1), |_| {}).unwrap();
    assert_eq!((report.placed, report.hung, report.to_hang), (9, 3, 3));
    let lamps = [(LAMP, ":w=0,2 l=6,58 l".to_owned(), "0", 2), (LAMP, ":w=2,0 l=14,52 r".to_owned(), "0", 0)];
    assert_eq!(hanging(&hotel), [&lamps[..], &[(MIRROR, ":w=3,0 l=8,46 r".to_owned(), "0", 0)]].concat());
    assert!(hotel.carried.is_empty() && hotel.frames.is_empty() && hotel.taken_down.is_empty());
}

#[test]
fn the_player_chooses_where_each_wall_goes() {
    let preset = with_walls(&[LEFT_LAMP, RIGHT_LAMP, RIGHT_MIRROR]).capture(AREA);
    let mut hotel = walled();
    hotel.clicks = [None, Some(":w=6,0 l=20,40 r"), Some(":w=1,0 l=1,1 r")].into();
    let report = hotel.build(&preset, (1, 1), |plan| (plan.part, plan.source) = (Part::OnlyWalls, Source::OnlyClub)).unwrap();
    assert_eq!(report, Report { hung: 2, to_hang: 3, ..Report::default() });
    assert_eq!(hotel.carried, [(LAMP.into(), false), (LAMP.into(), false), (MIRROR.into(), true)], "the club gives the mirror by hand");
    let there = [(LAMP, ":w=6,0 l=20,40 r".to_owned(), "0", 0), (MIRROR, ":w=7,0 l=14,34 r".to_owned(), "0", 0)];
    assert_eq!(hanging(&hotel), there);
    assert_eq!(hotel.look.furni.len(), 1, "nothing is on the floor but the stacking tile");
}

#[test]
fn a_click_on_the_floor_hangs_all_of_them_there() {
    let preset = with_walls(&[LEFT_LAMP, RIGHT_LAMP, RIGHT_MIRROR]).capture(AREA);
    let mut hotel = walled();
    hotel.floor_clicks = [Aim { tile: (6, 7), ..Aim::default() }].into();
    hotel.clicks = [Some(":w=1,0 l=1,1 r"); 2].into();
    let report = hotel.build(&preset, (0, 0), |plan| (plan.part, plan.source) = (Part::OnlyWalls, Source::OnlyClub)).unwrap();
    assert_eq!(report, Report { hung: 3, to_hang: 3, ..Report::default() });
    assert_eq!(hotel.carried, [(LAMP.into(), false), (MIRROR.into(), true)], "the club gives the mirror by hand");
    let places: Vec<_> = hanging(&hotel).into_iter().map(|(_, place, ..)| place).collect();
    assert_eq!(places, [":w=5,8 l=0,1 l", ":w=6,5 l=8,27 r", ":w=7,5 l=2,21 r"]);

    let mut hotel = walled();
    hotel.floor_clicks = [Aim { tile: (6, 7), is_turned: true, ..Aim::default() }].into();
    hotel.clicks = [Some(":w=1,0 l=1,1 r"); 2].into();
    hotel.build(&preset, (0, 0), |plan| (plan.part, plan.source) = (Part::OnlyWalls, Source::OnlyClub)).unwrap();
    let turned: Vec<_> = hanging(&hotel).into_iter().map(|(_, place, ..)| place.chars().last()).collect();
    assert_eq!(turned, [Some('l'), Some('r'), Some('l')], "each one goes to the other side");

    let mut hotel = walled();
    (hotel.floor_clicks, hotel.clicks) = ([Aim::default()].into(), [None].into());
    let report = hotel.build(&preset, (0, 0), |plan| (plan.part, plan.source) = (Part::OnlyWalls, Source::OnlyClub));
    assert_eq!((report.unwrap().hung, hotel.on_wall.len()), (0, 0), "there is no floor there");
}

#[test]
fn of_several_that_look_the_same_only_the_right_ones_stay() {
    let photos = [(90, PHOTO, ":w=1,0 l=6,58 r", "{\"w\":\"b\"}"), (91, PHOTO, ":w=2,0 l=6,58 r", "{\"w\":\"d\"}")];
    let preset = with_walls(&photos).capture(AREA);
    let texts = ["{\"w\":\"a\"}", "{\"w\":\"d\"}", "{\"w\":\"c\"}", "{\"w\":\"b\"}", "{\"w\":\"e\"}"];
    let mut hotel = walled();
    hotel.frames = (0..).zip(texts).map(|(item, text)| (item, PHOTO, text)).collect();
    hotel.on_wall.insert(1, (PHOTO.into(), Hook::read(":w=9,0 l=1,1 r").unwrap(), texts[0].into(), 0));
    let report = hotel.build(&preset, (1, 1), |_| {}).unwrap();
    assert_eq!((report.hung, hotel.taken_down.len(), hotel.frames.len()), (2, 2, 1), "the last one is not needed");
    let place = |place: &str, text| (PHOTO, place.to_owned(), text, 0);
    let there = [place(":w=1,0 l=6,58 r", texts[3]), place(":w=2,0 l=6,58 r", texts[1]), place(":w=9,0 l=1,1 r", texts[0])];
    assert_eq!(hanging(&hotel), there, "the one that was there before is not touched");

    let mut hotel = walled();
    hotel.frames = vec![(1, PHOTO, texts[0])];
    let report = hotel.build(&preset, (1, 1), |_| {}).unwrap();
    assert_eq!((report.hung, hotel.on_wall.len(), hotel.taken_down.len()), (0, 0, 1));
}

#[test]
fn a_move_that_the_hotel_forgets_is_asked_again() {
    let photos = [(90, PHOTO, ":w=1,0 l=6,58 r", "{\"w\":\"b\"}"), (91, PHOTO, ":w=2,0 l=6,58 r", "{\"w\":\"d\"}")];
    let preset = with_walls(&photos).capture(AREA);
    let build = |deaf_moves| {
        let mut hotel = walled();
        hotel.deaf_moves = deaf_moves;
        hotel.frames = vec![(0, PHOTO, photos[1].3), (1, PHOTO, photos[0].3)];
        let report = hotel.build(&preset, (1, 1), |_| {}).unwrap();
        (report.hung, hanging(&hotel).into_iter().map(|(_, place, ..)| place).collect::<Vec<_>>())
    };
    let there = vec![photos[0].2.to_owned(), photos[1].2.to_owned()];
    assert_eq!(build(0), (2, there.clone()));
    assert_eq!(build(3), (2, there));
    assert_eq!(build(9), (1, vec![photos[0].2.to_owned(); 2]), "it does not say that it is there");
}

#[test]
fn a_turned_preset_is_built_turned() {
    let mut hotel = with_walls(&[LEFT_LAMP, RIGHT_LAMP]);
    hotel.add(19, AREA_SELECTOR, place(1, 2, 0), 1.0, None);
    hotel.wired(19).1.options = vec![2, 1, 3, 1];
    let preset = hotel.capture(AREA);
    assert_eq!(preset.origin.map(|at| (at.x, at.y)), Some((1, 1)));
    let mut hotel = walled();
    hotel.clicks = [Some(":w=0,7 l=6,40 l")].into();
    hotel.facings = Facings::from([(CHAIR.to_owned(), vec![0, 2, 4, 6]), (ROLLER.to_owned(), vec![0])]);
    let report = hotel.build(&preset, (3, 1), |plan| plan.turn = Turn::Right).unwrap();
    assert_eq!((report.placed, report.misplaced, report.stiff, report.lost_areas, report.hung), (10, 0, 0, 0, 2));
    let mut chairs: Vec<_> = hotel.chairs().iter().map(|chair| (chair.place, chair.state)).collect();
    chairs.sort_by_key(|(place, _)| place.direction);
    assert_eq!(chairs, [(place(5, 1, 4), Some(2)), (place(5, 1, 6), Some(1))]);
    let selector = hotel.boxes.iter().find(|(kind, _)| *kind == WiredKind::Selector).unwrap();
    assert_eq!(selector.1.options, [5, 2, 1, 3], "the area turns with the preset");
    let lamps: Vec<_> = hanging(&hotel).into_iter().map(|(_, place, ..)| place).collect();
    assert_eq!(lamps, [":w=0,7 l=6,40 l", ":w=4,0 l=6,48 r"], "the wall of the other side goes where the player says");
}

#[test]
fn only_the_furni_that_are_chosen_are_saved() {
    let mut hotel = with_walls(&[LEFT_LAMP, RIGHT_LAMP, RIGHT_MIRROR]);
    let all = hotel.capture(AREA);
    let (chair, at) = hotel.look.furni.iter().find(|(_, furni)| &*furni.class == CHAIR).map(|(id, furni)| (*id, furni.place)).unwrap();
    let only = [FurniId { number: chair, on_wall: false }, FurniId { number: RIGHT_LAMP.0, on_wall: true }];
    let area = Area::around(&[(at.x, at.y)]).unwrap();
    let preset = hotel.capture_only(area, &only);
    assert!(all.furni.len() > 1 && all.walls.len() == 3);
    assert_eq!(
        preset.furni.iter().map(|furni| (&*furni.class_name, furni.location.x, furni.location.y)).collect::<Vec<_>>(),
        [(CHAIR, 0, 0)]
    );
    assert_eq!(preset.walls.iter().map(|hung| &*hung.class_name).collect::<Vec<_>>(), [LAMP], "also when it is out of the area");
}
