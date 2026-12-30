//! The window of the presets.

use std::path::Path;
use std::time::Duration;

use plugins::prelude::*;
use plugins::ui::{Canvas, CanvasPart};

use crate::journal::LETTERS;
use crate::letters::{cut, width, wrap};
use crate::library::{Entry, Row, split};
use crate::list::{List, Shape, soft_box};
use crate::script::Weight;
use crate::stock::Need;
use crate::waiting::draw_waiting;
use crate::{Presets, tidy};

const ROOT: &str = "No folder";
const NEW_FOLDER: &str = "New folder...";
const DELETE: &str = "Delete this preset...";
const NOTHING_CHOSEN: &str = "Choose a preset";
const INDENT: i32 = 14;
const KILOBYTE: u64 = 1_024;
/// What stands for the size of a file that is not read yet.
const LEFT: &str = "json";
const LONGEST_NAME: usize = 80;
/// The log grows several times each second while it builds, and to draw its lines is most of what the window takes.
const LOG_AGAIN: Duration = Duration::from_secs(1);
/// The window shows only the last lines, and the files have them all.
const MOST_LOGGED: usize = 500;

const PRESETS: Shape = Shape { width: 290, height: 422, row: 22, count: 0 };
const NEEDS: Shape = Shape { width: 338, height: 254, row: 30, count: 0 };
const LOG: Shape = Shape { width: 300, height: 364, row: 16, count: 0 };
const PREVIEW: (i32, i32) = (310, 376);
const STATUS: i32 = 970;
const HEADING: i32 = 250;

const TITLE: Color = Color::of(0x39_7a_91);
const QUIET: Color = Color::of(0x5a_5a_5a);
const LOGGED: Color = Color::of(0x3c_3c_3c);
const MISSING: Color = Color::of(0xb3_26_1e);
const CHOSEN: Color = Color::of(0xc3_d8_df);

#[view("presets.html")]
pub struct Page;

#[view("picker.html")]
pub struct Picker;

#[view("carrier.html")]
pub struct Carrier;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Preview,
    Settings,
    Log,
}

impl Side {
    fn toggle(&mut self, other: Self) {
        *self = if *self == other { Self::Preview } else { other };
    }
}

/// What of the room is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Area,
    /// The furni that the player clicks.
    Furni,
    Room,
}

/// What the player did in the window, to do it when the window is drawn.
enum Touch {
    Row(usize),
    Folder(String),
    NamedFolder,
    NewFolder,
    Delete,
    Drop,
    DropAnywhere,
    Usual,
    Build,
    Stop,
    Save(What),
}

#[derive(Default)]
pub struct Lists {
    pub presets: List,
    needs: List,
    log: List,
    /// Up to which line the log is shown, and since when. It stands still while an older one is being read.
    logged: usize,
    logged_at: Duration,
    is_over_heading: bool,
}

impl Lists {
    pub fn show_needs_from_the_top(&mut self) {
        self.needs.go_to_top();
    }

    /// Shows the end of the log, that begins again.
    pub fn show_new_log(&mut self) {
        self.logged = 0;
        self.log.go_to_top();
    }

    /// Whether the player is going through one of them, which leaves no time for much more.
    pub fn are_moving(&self, now: Duration) -> bool {
        [&self.presets, &self.needs, &self.log].iter().any(|list| list.is_turning(now))
    }
}

/// What the player did in a list. While it rests, the client does not tell where the pointer goes nor what the wheel does, and
/// while something is being done there is no time to follow the pointer.
fn told(drawn: Canvas, listens: bool, is_working: bool) -> Option<CanvasTouch> {
    match (listens, is_working) {
        (false, _) => drawn.touched(),
        (true, true) => drawn.follow_wheel().touched(),
        (true, false) => drawn.follow_pointer().follow_wheel().touched(),
    }
}

fn right(draw: &mut Sketch, text: &str, (end, y): (i32, i32), color: Color) {
    draw.text(text, (end - width(text, 11, false), y)).size(11).color(color);
}

fn size(length: u64) -> String {
    format!("{} KB", length.div_ceil(KILOBYTE))
}

fn draw_folder(draw: &mut Sketch, (name, depth): (&str, i32), (count, is_open): (usize, bool), y: i32) {
    let arrow = if is_open { "arrow_down_black_png" } else { "arrow_right_black_png" };
    let by = (INDENT * depth).min(98);
    draw.client_image(arrow, (if is_open { 7 } else { 9 } + by, if is_open { y + 9 } else { y + 7 }));
    draw.text(cut(split(name).1, 196 - by, 12, true), (22 + by, y + 3)).bold().color(TITLE);
    right(draw, &count.to_string(), (272, y + 4), QUIET);
}

fn draw_preset(draw: &mut Sketch, (title, depth): (&str, i32), (fact, is_chosen): (&str, bool), y: i32) {
    if is_chosen {
        soft_box(draw, (0, y), (278, 22), (CHOSEN, None));
    }
    let by = (INDENT * depth).min(105);
    draw.text(cut(title, 210 - by, 12, false), (8 + by, y + 3));
    right(draw, fact, (272, y + 4), QUIET);
}

fn draw_need(draw: &mut Sketch, need: &Need, y: i32) {
    let Need { class, name, wanted, missing } = need;
    let (color, quiet) = if *missing > 0 { (MISSING, MISSING) } else { (Color::BLACK, QUIET) };
    draw.furni_icon(class, (18, y + 15));
    draw.text(cut(name, 206, 11, false), (40, y + 7)).size(11).color(color);
    let count = if *missing > 0 { Hotel.translate(format!("{} of {wanted}", wanted - missing)) } else { wanted.to_string() };
    right(draw, &count, (320, y + 7), quiet);
}

impl Presets {
    fn draw_presets(&mut self, canvas: &mut CanvasPart) -> Option<Touch> {
        let shape = Shape { count: self.rows.len(), ..PRESETS };
        let is_search = !self.words.trim().is_empty();
        let chosen = self.chosen.as_ref().map(|chosen| chosen.name.as_str()).or(self.opening.as_deref());
        let library = &self.library;
        let list = &mut self.lists.presets;
        let seen: Vec<_> = list.rows(shape).filter_map(|(index, y)| Some((self.rows.get(index)?, y))).collect();
        let fact_of = |row: &Row| match row {
            Row::Preset { index, .. } => library.entries.get(*index).map(|entry| size(entry.bytes)),
            _ => Some(LEFT.to_owned()),
        };
        let named: Vec<_> = seen.iter().map(|(row, _)| (row, library.name_of(row), fact_of(row))).collect();
        let drawn = canvas.draw(|draw| {
            draw.layer((list.sight(shape), named, is_search, chosen), |draw| {
                for (row, y) in &seen {
                    match row {
                        Row::Folder { name, depth, count, is_open } => {
                            draw_folder(draw, (name, *depth as i32), (*count, *is_open), *y);
                        }
                        Row::Preset { .. } | Row::Left { .. } => {
                            let (Some(name), Some(fact)) = (library.name_of(row), fact_of(row)) else { continue };
                            let depth = if let Row::Preset { depth, .. } = row { *depth as i32 } else { 0 };
                            let title = if is_search { name } else { split(name).1 };
                            draw_preset(draw, (title, depth), (&fact, chosen == Some(name)), *y);
                        }
                    }
                }
                list.draw_over(draw, shape, |index| library.name_of(self.rows.get(index)?).map(str::to_owned));
            });
        });
        let touch = told(drawn, list.listens(), self.work.is_some())?;
        let row = list.follow(&touch, shape, Clock.open_for());
        list.rest(&touch, |plugin| &mut plugin.lists.presets);
        row.map(Touch::Row)
    }

    fn draw_needs(&mut self, canvas: &mut CanvasPart) {
        if self.opening.is_some() {
            canvas.draw(|draw| draw_waiting(draw, (0, 0), (NEEDS.width, NEEDS.height)));
            return;
        }
        let needs = self.chosen.as_ref().map_or(&[][..], |chosen| &chosen.needs);
        let shape = Shape { count: needs.len(), ..NEEDS };
        let list = &mut self.lists.needs;
        let seen: Vec<_> = list.rows(shape).filter_map(|(index, y)| Some((needs.get(index)?, y))).collect();
        let drawn = canvas.draw(|draw| {
            draw.layer((list.sight(shape), &seen), |draw| {
                for (need, y) in &seen {
                    draw_need(draw, need, *y);
                }
                list.draw_over(draw, shape, |index| needs.get(index).map(|need| format!("{} ({})", need.name, need.class)));
            });
        });
        if let Some(touch) = told(drawn, list.listens(), self.work.is_some()) {
            list.follow(&touch, shape, Clock.open_for());
            list.rest(&touch, |plugin| &mut plugin.lists.needs);
        }
    }

    fn draw_log(&mut self, canvas: &mut CanvasPart) {
        let is_working = self.work.is_some();
        let (journal, lists, now) = (&self.journal, &mut self.lists, Clock.open_for());
        let shape_of = |lines: &[_]| Shape { count: lines.len(), ..LOG };
        let is_at_end = lists.log.is_at_end(shape_of(journal.before(lists.logged, MOST_LOGGED)));
        if lists.logged != journal.count() && is_at_end && (!is_working || now >= lists.logged_at + LOG_AGAIN) {
            (lists.logged, lists.logged_at) = (journal.count(), now);
            lists.log.go_to_end(shape_of(journal.before(lists.logged, MOST_LOGGED)));
        }
        let lines = journal.before(lists.logged, MOST_LOGGED);
        let shape = shape_of(lines);
        let list = &mut lists.log;
        let seen: Vec<_> = list.rows(shape).filter_map(|(index, y)| Some((lines.get(index)?, y))).collect();
        let drawn = canvas.draw(|draw| {
            draw.layer((list.sight(shape), &seen), |draw| {
                for (line, y) in &seen {
                    let color = if line.weight == Weight::Trouble { MISSING } else { LOGGED };
                    draw.text(&line.short, (2, y + 1)).size(LETTERS).color(color);
                }
                list.draw_over(draw, shape, |index| lines.get(index).map(|line| line.text.clone()));
            });
        });
        if let Some(touch) = told(drawn, list.listens(), is_working) {
            list.follow(&touch, shape, now);
            list.rest(&touch, |plugin| &mut plugin.lists.log);
        }
    }

    /// The name of the preset and what it has. With the pointer over it, its whole name.
    fn draw_heading(&mut self, canvas: &mut CanvasPart) {
        let name = self.chosen.as_ref().map(|chosen| chosen.name.clone()).or_else(|| self.opening.clone());
        let entry = name.as_deref().and_then(|name| self.library.entry(name));
        let facts = entry.map(|Entry { furni, wired, width, length, .. }| {
            Hotel.translate(match (width, length) {
                (0, _) | (_, 0) => format!("{furni} furni on the walls"),
                _ => format!("{furni} furni, {wired} wired, {width} x {length} tiles"),
            })
        });
        let is_over = self.lists.is_over_heading;
        let drawn = canvas.draw(|draw| match &name {
            Some(name) if is_over => {
                for (index, line) in (0..).zip(wrap(name, HEADING, 11).iter().take(2)) {
                    draw.text(line, (0, 2 + index * 15)).size(11).color(TITLE);
                }
            }
            name => {
                let title = name.as_deref().map_or_else(|| Hotel.translate(NOTHING_CHOSEN), |name| split(name).1.to_owned());
                draw.text(cut(&title, HEADING, 13, true), (0, 0)).size(13).bold().color(TITLE);
                draw.text(cut(facts.as_deref().unwrap_or_default(), HEADING, 12, false), (0, 17)).color(QUIET);
            }
        });
        if let Some(touch) = drawn.follow_pointer().touched() {
            self.lists.is_over_heading = touch.gesture != Gesture::Left;
        }
    }

    /// What it is doing, or the last thing it said.
    pub fn line(&self) -> String {
        match &self.work {
            Some(work) => Hotel.translate(work.job.line()),
            None => self.said.iter().map(|line| Hotel.translate(line)).collect::<Vec<_>>().join(" "),
        }
    }

    fn draw_folders(&mut self, page: &mut Page) -> Option<Touch> {
        let name = self.chosen.as_ref().map(|chosen| chosen.name.clone());
        let is_free = self.work.is_none();
        self.names_folder &= name.is_some();
        page.folder_label.show(name.is_some());
        page.folder_menu.show(name.is_some() && !self.names_folder);
        page.folder_menu.enable(is_free);
        page.folder_box.show(self.names_folder);
        page.folder_done.show(self.names_folder);
        page.folder_name.input(&mut self.folder_name);
        let name = name?;
        let called = |own: &str| Hotel.translate(own);
        let folders = &self.library.folders;
        let options: Vec<String> =
            std::iter::once(called(ROOT)).chain(folders.iter().cloned()).chain([called(NEW_FOLDER), called(DELETE)]).collect();
        let folder = split(&name).0;
        let mut picked = if folder.is_empty() { called(ROOT) } else { folder.to_owned() };
        if page.folder_menu.pick_text(&mut picked, &options) {
            let at = options.iter().position(|option| *option == picked)?;
            return Some(match at.checked_sub(folders.len() + 1) {
                Some(0) => Touch::NewFolder,
                Some(_) => Touch::Delete,
                None if at == 0 => Touch::Folder(String::new()),
                None => Touch::Folder(picked),
            });
        }
        page.folder_done.clicked().then_some(Touch::NamedFolder)
    }

    fn draw_settings(&mut self, page: &mut Page) -> Option<Touch> {
        let is_free = self.work.is_none();
        let settings = &mut self.settings;
        settings.pick_tile(&mut page.tile_menu);
        settings.pick_placing(&mut page.placing_menu);
        settings.pick_moving(&mut page.moving_menu);
        settings.pick_wired(&mut page.wired_menu);
        settings.pick_checks(&mut page.checks_menu);
        page.skip_checkbox.toggle(&mut settings.skips_missing);
        page.wired_checkbox.toggle(&mut settings.sets_wired);
        for menu in [&mut page.tile_menu, &mut page.placing_menu, &mut page.moving_menu, &mut page.wired_menu, &mut page.checks_menu] {
            menu.enable(is_free);
        }
        page.skip_checkbox.enable(is_free);
        page.wired_checkbox.enable(is_free);
        page.usual_button.enable(is_free);
        page.usual_button.clicked().then_some(Touch::Usual)
    }

    fn draw_sides(&mut self, page: &mut Page) -> Option<Touch> {
        page.settings_box.show(self.side == Side::Settings);
        page.log_box.show(self.side == Side::Log);
        page.preview_box.show(self.side == Side::Preview);
        let touch = if self.side == Side::Settings { self.draw_settings(page) } else { None };
        if self.side == Side::Log {
            self.draw_log(&mut page.log_lines);
        }
        if self.side == Side::Preview {
            self.preview.draw(&mut page.preview, PREVIEW, self.opening.is_some());
        }
        if page.settings_button.clicked() {
            self.side.toggle(Side::Settings);
        }
        if page.log_button.clicked() {
            self.side.toggle(Side::Log);
        }
        touch
    }

    fn draw_building(&mut self, page: &mut Page) -> Option<Touch> {
        let (is_free, drop) = (self.work.is_none(), self.drop_tile());
        if page.source_menu.choice(&mut self.settings.source) {
            self.count_again();
        }
        page.source_menu.enable(is_free);
        if page.part_menu.choice(&mut self.settings.part) {
            self.count_again();
        }
        page.part_menu.enable(is_free);
        page.turn_menu.choice(&mut self.turn);
        page.turn_menu.enable(is_free && self.chosen.is_some());
        page.drop_button.text(match drop {
            Some((x, y)) => format!("Furni drop at {x}, {y}"),
            None => "Choose where the furni drop".into(),
        });
        page.drop_button.enable(is_free && Room.info().is_some());
        page.free_button.enable(is_free && drop.is_some());
        page.build_button.enable(is_free && self.chosen.is_some());
        page.stop_button.enable(!is_free);
        let touches = [
            (page.drop_button.clicked(), Touch::Drop),
            (page.free_button.clicked(), Touch::DropAnywhere),
            (page.build_button.clicked(), Touch::Build),
            (page.stop_button.clicked(), Touch::Stop),
        ];
        touches.into_iter().find_map(|(is_clicked, touch)| is_clicked.then_some(touch))
    }

    fn draw_saving(&mut self, page: &mut Page) -> Option<Touch> {
        page.new_name.input(&mut self.new_name);
        let chosen = self.chosen.as_ref().map(|chosen| chosen.name.as_str());
        let replaced = tidy(&self.new_name).and_then(|name| self.library.replaced_by(&name, chosen));
        page.new_label.text(match replaced {
            Some(entry) => format!("Saving replaces \"{}\"", split(&entry.name).1),
            None => "Save a new preset".into(),
        });
        let is_free = self.work.is_none();
        page.walls_checkbox.toggle(&mut self.settings.saves_walls);
        page.walls_checkbox.enable(is_free);
        page.area_button.enable(is_free);
        page.furni_button.enable(is_free);
        page.room_button.enable(is_free);
        let touches = [
            (page.area_button.clicked(), What::Area),
            (page.furni_button.clicked(), What::Furni),
            (page.room_button.clicked(), What::Room),
        ];
        touches.into_iter().find_map(|(is_clicked, what)| is_clicked.then_some(Touch::Save(what)))
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        self.count_needs();
        let submits = self.names_folder && ui.key(Key::Enter);
        let touch = ui.view(|page: &mut Page| {
            if page.words.input(&mut self.words) {
                self.lists.presets.go_to_top();
                self.sort();
            }
            self.draw_heading(&mut page.heading);
            self.draw_needs(&mut page.needs);
            let line = cut(&self.line(), STATUS, 12, false);
            page.status.draw(|draw| _ = draw.text(line, (0, 0)).color(QUIET));
            [
                self.draw_presets(&mut page.presets),
                self.draw_folders(page),
                self.draw_sides(page),
                self.draw_building(page),
                self.draw_saving(page),
            ]
            .into_iter()
            .flatten()
            .next()
        });
        if let Some(touch) = touch.or(submits.then_some(Touch::NamedFolder)) {
            self.obey(touch);
        }
    }

    fn obey(&mut self, touch: Touch) {
        match touch {
            Touch::Row(row) => match self.rows.get(row) {
                Some(Row::Folder { name, .. }) => {
                    let name = name.clone();
                    if !self.open.remove(&name) {
                        self.open.insert(name);
                    }
                    self.sort();
                }
                Some(Row::Preset { index, .. }) if self.work.is_none() => {
                    if let Some(name) = self.library.entries.get(*index).map(|entry| entry.name.clone()) {
                        self.choose(&name);
                    }
                }
                Some(Row::Left { index }) if self.work.is_none() => {
                    if let Some((file, title)) = self.library.left.get(*index).cloned() {
                        self.read_left(file, &title);
                    }
                }
                _ => {}
            },
            Touch::NewFolder => {
                self.names_folder = true;
                self.folder_name.clear();
                self.say("Write the name of the folder and press OK. Games/Mazes is the folder Mazes inside Games.");
            }
            Touch::NamedFolder => {
                self.names_folder = false;
                let folder = std::mem::take(&mut self.folder_name);
                self.move_to(folder.trim().trim_matches('/'));
            }
            Touch::Folder(folder) => self.move_to(&folder),
            Touch::Delete => self.ask_to_delete(),
            Touch::Drop => self.pick_drop(),
            Touch::DropAnywhere => self.set_drop(None),
            Touch::Usual => self.settings.reset(),
            Touch::Build => self.build_chosen(None),
            Touch::Stop => self.stop(),
            Touch::Save(what) => self.save_room(what),
        }
    }
}

/// The name of a preset from the one of its file, when it can be read.
pub fn title_of(file: &str) -> Option<String> {
    let path = Path::new(file);
    let is_text = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
    let stem = path.file_stem()?.to_str()?.replace('_', " ");
    tidy(&stem.chars().take(LONGEST_NAME).collect::<String>()).filter(|_| is_text)
}
