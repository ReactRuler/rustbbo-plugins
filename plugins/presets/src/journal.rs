use plugins::prelude::*;

use crate::letters::cut;
use crate::script::{Note, Weight};

/// What does not fit any more goes away from the beginning.
const MOST_LINES: usize = 6_000;
/// A log goes in several files: to write a long one again and again would be too much work.
const LINES_IN_A_FILE: usize = 300;
/// How many lines can be lost when the client stops the plugin.
const UNSAVED: usize = 50;
/// How many files with a log are kept.
const MOST_FILES: usize = 20;
const FILE: &str = "log-";
const EXTENSION: &str = ".txt";

/// How wide a line can be in the window, and the size of its letters.
const WIDEST: i32 = 282;
pub const LETTERS: u32 = 11;

#[derive(Debug, Hash)]
pub struct Line {
    pub weight: Weight,
    pub text: String,
    /// What fits in the window.
    pub short: String,
}

/// What happened in the last building, line by line.
#[derive(Debug, Default)]
pub struct Journal {
    lines: Vec<Line>,
    /// How many went away from the beginning.
    gone: usize,
    /// When it began, for the names of its files, and which of them is being written.
    begun: String,
    file: usize,
    /// What the last file has, and how many lines are not written yet.
    text: String,
    in_file: usize,
    unsaved: usize,
}

impl Journal {
    pub fn add(&mut self, note: &Note) {
        let time = Clock.now();
        let text = Hotel.translate(&note.text);
        let sign = match note.weight {
            Weight::Title => "== ",
            Weight::Line => "",
            Weight::Detail => "  ",
            Weight::Trouble => "! ",
        };
        let line = format!("{:02}:{:02}:{:02}  {sign}{text}", time.hour, time.minute, time.second);
        if self.begun.is_empty() {
            let (day, hour) = (format!("{:04}-{:02}-{:02}", time.year, time.month, time.day), [time.hour, time.minute, time.second]);
            self.begun = format!("{day}-{:02}.{:02}.{:02}", hour[0], hour[1], hour[2]);
        }
        self.text += &line;
        self.text += "\r\n";
        (self.in_file, self.unsaved) = (self.in_file + 1, self.unsaved + 1);
        if self.unsaved >= UNSAVED {
            self.save();
        }
        if self.in_file >= LINES_IN_A_FILE {
            self.text.clear();
            (self.file, self.in_file) = (self.file + 1, 0);
        }
        if self.lines.len() >= MOST_LINES {
            self.gone += self.lines.drain(..MOST_LINES / 4).len();
        }
        let short = cut(&line, WIDEST, LETTERS, false);
        self.lines.push(Line { weight: note.weight, text: line, short });
    }

    /// How many lines there have been.
    pub fn count(&self) -> usize {
        self.gone + self.lines.len()
    }

    /// The last ones of the first `end`, and no more than `most`.
    pub fn before(&self, end: usize, most: usize) -> &[Line] {
        let end = end.saturating_sub(self.gone).min(self.lines.len());
        &self.lines[end.saturating_sub(most)..end]
    }

    /// Writes what is not written yet, and deletes the oldest files.
    pub fn save(&mut self) {
        if std::mem::take(&mut self.unsaved) == 0 {
            return;
        }
        let name = format!("{FILE}{}-{:02}{EXTENSION}", self.begun, self.file + 1);
        if self.in_file <= UNSAVED {
            let is_log = |other: &String| other.starts_with(FILE) && other.ends_with(EXTENSION) && *other != name;
            let mut names: Vec<String> = Storage.names().into_iter().filter(is_log).collect();
            names.sort();
            let extra = (names.len() + 1).saturating_sub(MOST_FILES);
            names.iter().take(extra).for_each(|name| Storage.delete(name));
        }
        crate::files::write(&name, self.text.as_bytes());
    }
}
