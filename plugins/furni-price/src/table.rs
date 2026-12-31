//! The table of prices: what each one is on the left, and how much in the middle of the right column.

use plugins::prelude::*;

/// What a row says when there is no value, and while it is on its way.
pub const NOTHING: &str = "-";
pub const WAITING: &str = "…";

#[view("line.html")]
struct Line;

/// A line whose value can be clicked.
#[view("link.html")]
struct Link;

/// The same two with dark letters, for a window: its paper is light, and the information of a furni is dark.
#[view("line_light.html")]
struct LineOnLight;

#[view("link_light.html")]
struct LinkOnLight;

/// The line that folds and unfolds everything below it.
#[view("fold.html")]
struct Fold;

#[view("fold_light.html")]
struct FoldOnLight;

/// The buttons below the table, as wide as it.
#[view("market.html")]
struct MarketButton;

#[view("secure.html")]
struct SecureButton;

#[view("refresh.html")]
struct RefreshButton;

pub fn market_button(ui: &mut Ui) -> bool {
    ui.view(|view: &mut MarketButton| {
        view.market.text("Open the marketplace");
        view.market.clicked()
    })
}

/// The one that asks for the prices when the player does not want them to be asked for alone. It is grey while they are on their way.
pub fn refresh_button(ui: &mut Ui, is_known: bool, is_waiting: bool) -> bool {
    ui.view(|view: &mut RefreshButton| {
        view.refresh.text(if is_known { "Update prices" } else { "Get prices" });
        view.refresh.enable(!is_waiting);
        view.refresh.clicked()
    })
}

pub fn secure_button(ui: &mut Ui) -> bool {
    ui.view(|view: &mut SecureButton| {
        view.secure.text("See on SecureHabbo");
        view.secure.clicked()
    })
}

/// What a click on a value does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Click {
    SetGoldBar,
    ReadShop,
}

enum Row {
    Title(&'static str),
    Line { label: String, value: String, click: Option<Click> },
}

/// What the table is drawn on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    Dark,
    Light,
}

#[derive(Default)]
pub struct Table {
    rows: Vec<Row>,
    /// What went wrong, below the table.
    notes: Vec<&'static str>,
}

macro_rules! line {
    ($ui:ident, $view:ty, $label:ident, $value:ident) => {
        $ui.view(|line: &mut $view| {
            line.label.text($label);
            line.value.text($value);
        })
    };
}

macro_rules! link {
    ($ui:ident, $view:ty, $label:ident, $value:ident, $click:ident, $clicked:ident) => {
        $ui.view(|link: &mut $view| {
            link.label.text($label);
            link.value.text($value);
            if link.region.clicked() || link.value.clicked() {
                $clicked = Some(*$click);
            }
        })
    };
}

macro_rules! fold {
    ($ui:ident, $view:ty, $is_folded:ident) => {
        $ui.view(|fold: &mut $view| {
            fold.words.text(if $is_folded { "Show prices" } else { "Hide prices" });
            fold.right.show($is_folded);
            fold.down.show(!$is_folded);
            fold.fold.clicked()
        })
    };
}

/// Whether the line that folds has been clicked.
pub fn fold_line(ui: &mut Ui, is_folded: bool, paper: Paper) -> bool {
    match paper {
        Paper::Dark => fold!(ui, Fold, is_folded),
        Paper::Light => fold!(ui, FoldOnLight, is_folded),
    }
}

impl Table {
    /// The rows after it are about something else.
    pub fn title(&mut self, title: &'static str) {
        self.rows.push(Row::Title(title));
    }

    pub fn line(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.rows.push(Row::Line { label: label.into(), value: value.into(), click: None });
    }

    pub fn link(&mut self, label: impl Into<String>, value: impl Into<String>, click: Click) {
        self.rows.push(Row::Line { label: label.into(), value: value.into(), click: Some(click) });
    }

    pub fn note(&mut self, note: &'static str) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Draws it, and says what has been clicked in it.
    pub fn draw(self, ui: &mut Ui, paper: Paper) -> Option<Click> {
        let mut clicked = None;
        for row in &self.rows {
            match row {
                Row::Title(title) => drop(ui.text(title).bold()),
                Row::Line { label, value, click } => match (paper, click) {
                    (Paper::Dark, None) => line!(ui, Line, label, value),
                    (Paper::Light, None) => line!(ui, LineOnLight, label, value),
                    (Paper::Dark, Some(click)) => link!(ui, Link, label, value, click, clicked),
                    (Paper::Light, Some(click)) => link!(ui, LinkOnLight, label, value, click, clicked),
                },
            }
        }
        for note in &self.notes {
            ui.text(note).small().centred();
        }
        clicked
    }
}
