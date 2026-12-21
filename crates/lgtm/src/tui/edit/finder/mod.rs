//! The lists `space` opens over the editor: the repo's files, the open buffers, and the lines
//! of the repo that hold some text. Typing narrows the list. Files git ignores are left out
//! until `A-i` takes them in. On a wide screen the picked file shows beside the list.

mod draw;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lgtm_core::fuzzy;
use lgtm_tui_kit::input::{Edit, Input};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::peek::Peek;
use super::search::{Found, Search};
use crate::edit::keymap::Pick;

/// The most chars of a line a search shows.
const MAX_LINE: usize = 1000;

/// Something to pick: a file, and in a search the line from 1 and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub line: Option<u32>,
    /// The char in the line, from 0, for a place found.
    pub col: Option<usize>,
    pub text: String,
    /// A symbol's kind, and how many it's inside.
    symbol: Option<(&'static str, usize)>,
    /// The text's color, for a place found.
    pub color: Option<ratatui::style::Color>,
    /// The chars of the path, or of the text in a search, that matched.
    hits: Vec<usize>,
    dirty: bool,
}

pub enum Outcome {
    None,
    Close,
    /// The item picked, and where it opens.
    Pick(Item, How),
}

/// Where a picked item opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// In place of the list.
    Here,
    /// Behind the list, which stays.
    Behind,
    /// In a split to the right or below.
    Split { right: bool },
    /// In place of the list, asking for the symbol's new name.
    Rename,
}

pub struct Finder {
    pub kind: Pick,
    root: PathBuf,
    query: Input,
    /// What there is to pick from, each with whether it has unsaved edits.
    all: Vec<(String, bool)>,
    /// The files git doesn't ignore, while `all` holds every file.
    listed: Option<Vec<(String, bool)>>,
    /// Finds the lines, for a list of the lines that hold the query.
    search: Option<Search>,
    /// Whether the query is a regex.
    regex: bool,
    items: Vec<Item>,
    /// What a list of places found holds, unnarrowed.
    found: Vec<Item>,
    sel: usize,
    top: usize,
    /// Rows of the list as last drawn.
    rows: usize,
    /// Whether the picked file shows beside the list, when there's room.
    peeking: bool,
    peek: Peek,
    /// What the project's symbols were last asked for with.
    asked: Option<String>,
}

impl Finder {
    /// A list of `kind` over `paths`, the files in the workspace at `root` or the buffers.
    pub fn new(kind: Pick, root: &Path, paths: Vec<(String, bool)>) -> Self {
        let search = (kind == Pick::Grep).then(|| Search::new(root, names(&paths)));
        let mut f = Self {
            kind,
            root: root.to_path_buf(),
            query: Input::default(),
            all: paths,
            listed: None,
            search,
            regex: false,
            items: vec![],
            found: vec![],
            sel: 0,
            top: 0,
            rows: 10,
            peeking: true,
            peek: Peek::default(),
            asked: None,
        };
        f.narrow();
        f
    }

    /// A list of places found, in the workspace at `root`.
    pub fn found(root: &Path, found: Vec<Item>) -> Self {
        let mut f = Self::new(Pick::Found, root, vec![]);
        f.found = found;
        f.narrow();
        f
    }

    /// A list of a file's symbols, in the workspace at `root`.
    pub fn symbols(root: &Path, found: Vec<Item>) -> Self {
        let mut f = Self::new(Pick::Symbols, root, vec![]);
        f.set_found(found);
        f
    }

    /// Lists the places `found` instead.
    pub fn set_found(&mut self, found: Vec<Item>) {
        self.found = found;
        self.narrow();
    }

    /// Puts the cursor on item `n`.
    pub fn select(&mut self, n: usize) {
        self.sel = n;
    }

    /// What to ask the project's symbols for, when it's not what was asked last.
    pub fn asks(&mut self) -> Option<String> {
        let query = self.query.text();
        if self.kind != Pick::ProjectSymbols || self.asked.as_deref() == Some(query) {
            return None;
        }
        self.asked = Some(query.to_string());
        self.asked.clone()
    }

    /// Whether ignored files are in the list.
    pub fn with_ignored(&self) -> bool {
        self.listed.is_some()
    }

    /// Takes the files git doesn't ignore, listed since the list opened.
    pub fn set_paths(&mut self, paths: Vec<(String, bool)>) {
        let now = self.listed.as_mut().unwrap_or(&mut self.all);
        if *now == paths {
            return;
        }
        *now = paths;
        self.files_changed();
    }

    /// Whether the picked file shows beside the list, when there's room.
    pub fn peeking(&self) -> bool {
        self.peeking
    }

    /// Drops the files' texts read to show, so they show as they are now.
    pub fn forget_peeks(&mut self) {
        self.peek.forget();
    }

    /// Takes in ignored files, or leaves them out again.
    fn toggle_ignored(&mut self) {
        if !matches!(self.kind, Pick::Files | Pick::Grep) {
            return;
        }
        match self.listed.take() {
            Some(listed) => self.all = listed,
            None => {
                let dirty: HashSet<&str> = self
                    .all
                    .iter()
                    .filter(|(_, d)| *d)
                    .map(|(p, _)| p.as_str())
                    .collect();
                let every = super::super::walk::everything(&self.root)
                    .into_iter()
                    .map(|p| {
                        let d = dirty.contains(p.as_str());
                        (p, d)
                    })
                    .collect();
                self.listed = Some(std::mem::replace(&mut self.all, every));
            }
        }
        self.files_changed();
    }

    fn files_changed(&mut self) {
        if let Some(search) = &self.search {
            search.set_files(names(&self.all));
        }
        self.narrow();
    }

    fn narrow(&mut self) {
        self.sel = 0;
        self.top = 0;
        self.items = match self.kind {
            Pick::Files if self.query.text().trim().is_empty() => self
                .all
                .iter()
                .map(|(p, dirty)| item(p, None, String::new(), vec![], *dirty))
                .collect(),
            Pick::Files => fuzzy::rank(self.query.text(), self.all.iter(), |(p, _)| p)
                .into_iter()
                .map(|((p, dirty), m)| item(p, None, String::new(), m.positions, *dirty))
                .collect(),
            Pick::Grep => {
                if let Some(search) = self.search.as_mut() {
                    search.find(self.query.text(), self.regex);
                }
                vec![]
            }
            Pick::Last => vec![],
            Pick::Symbols | Pick::ProjectSymbols if self.query.text().trim().is_empty() => {
                self.found.clone()
            }
            Pick::Symbols | Pick::ProjectSymbols => {
                fuzzy::rank(self.query.text(), self.found.iter(), |it| &it.text)
                    .into_iter()
                    .map(|(it, m)| Item {
                        hits: m.positions,
                        symbol: it.symbol.map(|(kind, _)| (kind, 0)),
                        ..it.clone()
                    })
                    .collect()
            }
            Pick::Found => {
                let at = |it: &Item| format!("{} {}", it.path, it.text);
                let texts: Vec<String> = self.found.iter().map(at).collect();
                fuzzy::rank(self.query.text(), self.found.iter().zip(&texts), |(_, t)| t)
                    .into_iter()
                    .map(|((it, _), _)| it.clone())
                    .collect()
            }
        };
    }

    /// Whether a search's query is a regex, or `None` for a list that isn't a search.
    pub fn regex(&self) -> Option<bool> {
        self.search.is_some().then_some(self.regex)
    }

    /// Whether it lists symbols.
    pub fn of_symbols(&self) -> bool {
        matches!(self.kind, Pick::Symbols | Pick::ProjectSymbols)
    }

    fn len(&mut self) -> usize {
        match self.search.as_mut() {
            Some(search) => search.found().len(),
            None => self.items.len(),
        }
    }

    fn item(&mut self, n: usize) -> Option<Item> {
        match self.search.as_mut() {
            Some(search) => search.found().get(n).map(found_item),
            None => self.items.get(n).cloned(),
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let page = self.rows.max(1);
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('i') if alt => self.toggle_ignored(),
            KeyCode::Char('r') if alt && self.search.is_some() => {
                self.regex = !self.regex;
                self.narrow();
            }
            KeyCode::Char('r') if alt && self.of_symbols() => return self.picked(How::Rename),
            KeyCode::Char('t') if ctrl => self.peeking = !self.peeking,
            KeyCode::Enter if alt => return self.picked(How::Behind),
            KeyCode::Enter => return self.picked(How::Here),
            KeyCode::Char('s') if ctrl => return self.picked(How::Split { right: false }),
            KeyCode::Char('v') if ctrl => return self.picked(How::Split { right: true }),
            KeyCode::Down | KeyCode::Tab => self.step(1),
            KeyCode::Up | KeyCode::BackTab => self.step(-1),
            KeyCode::Char('n' | 'j') if ctrl => self.step(1),
            KeyCode::Char('p' | 'k') if ctrl => self.step(-1),
            KeyCode::PageDown => self.step(page as isize),
            KeyCode::PageUp => self.step(-(page as isize)),
            KeyCode::Char('d') if ctrl => self.step(page as isize),
            KeyCode::Char('u') if ctrl => self.step(-(page as isize)),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.sel = self.len().saturating_sub(1),
            _ => {
                if self.query.key(&key) == Edit::Changed {
                    self.narrow();
                }
            }
        }
        Outcome::None
    }

    /// Types `text` the terminal pasted into the query, all on one line.
    pub fn paste(&mut self, text: &str) {
        self.query.insert(&text.replace(['\n', '\r'], " "));
        self.narrow();
    }

    /// Moves the selection `by` items, wrapping around the ends.
    fn step(&mut self, by: isize) {
        let len = self.len() as isize;
        if len > 0 {
            self.sel = (self.sel as isize + by).rem_euclid(len) as usize;
        }
    }

    fn picked(&mut self, how: How) -> Outcome {
        if let Some(search) = self.search.as_mut() {
            search.settle();
        }
        match self.item(self.sel) {
            Some(it) => Outcome::Pick(it, how),
            None => Outcome::None,
        }
    }
}

fn item(path: &str, line: Option<u32>, text: String, hits: Vec<usize>, dirty: bool) -> Item {
    Item {
        path: path.to_string(),
        line,
        col: None,
        text,
        symbol: None,
        color: None,
        hits,
        dirty,
    }
}

/// A place found at `line` and char `col`, from 0, showing `text` in `color`.
pub fn place(
    path: &str,
    line: usize,
    col: usize,
    text: String,
    color: Option<ratatui::style::Color>,
) -> Item {
    Item {
        col: Some(col),
        color,
        ..item(path, Some(line as u32 + 1), text, vec![], false)
    }
}

impl Item {
    /// The place as a symbol's, of `kind` and inside `depth` others.
    pub fn symbol(self, kind: &'static str, depth: usize) -> Self {
        Self {
            symbol: Some((kind, depth)),
            ..self
        }
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The paths, without whether each has unsaved edits.
fn names(paths: &[(String, bool)]) -> Vec<String> {
    paths.iter().map(|(p, _)| p.clone()).collect()
}

/// A line a search found.
fn found_item(f: &Found) -> Item {
    let (text, hit) = f.text();
    let text = text.chars().take(MAX_LINE).collect();
    item(f.path(), Some(f.line() + 1), text, hit.collect(), false)
}
