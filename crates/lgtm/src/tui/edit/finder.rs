//! The lists `space` opens over the editor: the repo's files, the open buffers, and the lines
//! of the repo that hold some text. Typing narrows the list. Files git ignores are left out
//! until `A-i` takes them in. On a wide screen the picked file shows beside the list.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use lgtm_core::fuzzy;
use lgtm_tui_kit::input::{Edit, Input};
use lgtm_tui_kit::keybar;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;

use super::peek::{Opened, Peek};
use crate::edit::keymap::Pick;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, ACCENT, FG, MUTED, PANEL, SEL};

/// The most lines a search lists.
const MAX_LINES: usize = 500;
/// Files bigger than this aren't searched.
const MAX_FILE: u64 = 1 << 20;
/// The screen is wider than this for the file to show beside the list.
const PEEK_WIDTH: u16 = 72;

/// Something to pick: a file, and in a search the line from 1 and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub line: Option<u32>,
    /// The char in the line, from 0, for a place found.
    pub col: Option<usize>,
    pub text: String,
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
}

pub struct Finder {
    pub kind: Pick,
    root: PathBuf,
    query: Input,
    /// What there is to pick from, each with whether it has unsaved edits.
    all: Vec<(String, bool)>,
    /// The files git doesn't ignore, while `all` holds every file.
    listed: Option<Vec<(String, bool)>>,
    /// The text of each file a search reads, by path, or none for one it can't.
    texts: HashMap<String, Option<String>>,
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
}

impl Finder {
    /// A list of `kind` over `paths`, the files in the workspace at `root` or the buffers.
    pub fn new(kind: Pick, root: &Path, paths: Vec<(String, bool)>) -> Self {
        let texts = match kind {
            Pick::Grep => read_all(root, &paths),
            _ => HashMap::new(),
        };
        let mut f = Self {
            kind,
            root: root.to_path_buf(),
            query: Input::default(),
            all: paths,
            listed: None,
            texts,
            items: vec![],
            found: vec![],
            sel: 0,
            top: 0,
            rows: 10,
            peeking: true,
            peek: Peek::default(),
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

    /// Whether ignored files are in the list.
    pub fn with_ignored(&self) -> bool {
        self.listed.is_some()
    }

    /// Takes the files git doesn't ignore, listed since the list opened.
    pub fn set_paths(&mut self, paths: Vec<(String, bool)>) {
        match self.listed.as_mut() {
            Some(listed) => *listed = paths,
            None => self.all = paths,
        }
        self.read_texts();
        self.narrow();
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
        if matches!(self.kind, Pick::OpenFiles | Pick::Found) {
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
        self.read_texts();
        self.narrow();
    }

    /// Reads the files a search needs and hasn't read.
    fn read_texts(&mut self) {
        if self.kind != Pick::Grep {
            return;
        }
        let unread: Vec<(String, bool)> = self
            .all
            .iter()
            .filter(|(p, _)| !self.texts.contains_key(p))
            .cloned()
            .collect();
        self.texts.extend(read_all(&self.root, &unread));
    }

    fn narrow(&mut self) {
        self.sel = 0;
        self.top = 0;
        self.items = match self.kind {
            Pick::Files | Pick::OpenFiles if self.query.text().trim().is_empty() => self
                .all
                .iter()
                .map(|(p, dirty)| item(p, None, String::new(), vec![], *dirty))
                .collect(),
            Pick::Files | Pick::OpenFiles => {
                fuzzy::rank(self.query.text(), self.all.iter(), |(p, _)| p)
                    .into_iter()
                    .map(|((p, dirty), m)| item(p, None, String::new(), m.positions, *dirty))
                    .collect()
            }
            Pick::Grep => self.grep(),
            Pick::Last => vec![],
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

    /// Lines holding the query, matching case only when it has a capital.
    fn grep(&self) -> Vec<Item> {
        if self.query.is_empty() {
            return vec![];
        }
        let exact = self.query.text().chars().any(char::is_uppercase);
        let fold = |s: &str| {
            if exact {
                s.to_string()
            } else {
                s.to_lowercase()
            }
        };
        let query = fold(self.query.text());
        let mut out = Vec::new();
        for (path, dirty) in &self.all {
            let Some(Some(text)) = self.texts.get(path) else {
                continue;
            };
            for (n, line) in text.lines().enumerate() {
                let Some(at) = fold(line).find(&query) else {
                    continue;
                };
                let trimmed = line.trim_start();
                let indent = line.chars().count() - trimmed.chars().count();
                // Lowercasing can change byte lengths, so count chars in the folded line.
                let start = fold(line)[..at].chars().count().saturating_sub(indent);
                let hits = (start..start + query.chars().count()).collect();
                out.push(item(
                    path,
                    Some(n as u32 + 1),
                    trimmed.to_string(),
                    hits,
                    *dirty,
                ));
                if out.len() >= MAX_LINES {
                    return out;
                }
            }
        }
        out
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let page = self.rows.max(1);
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Char('i') if alt => self.toggle_ignored(),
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
            KeyCode::End => self.sel = self.items.len().saturating_sub(1),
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
        let len = self.items.len() as isize;
        if len > 0 {
            self.sel = (self.sel as isize + by).rem_euclid(len) as usize;
        }
    }

    fn picked(&self, how: How) -> Outcome {
        match self.items.get(self.sel) {
            Some(it) => Outcome::Pick(it.clone(), how),
            None => Outcome::None,
        }
    }

    /// Draws the list in a box over the middle of `area`, and the picked file beside it when
    /// there's room, from the open buffers `open` or the disk.
    pub fn draw(&mut self, c: &mut Canvas, area: Rect, open: &[Opened]) {
        if !self.peeking || area.width <= PEEK_WIDTH {
            let list = self.list_area(area);
            return self.draw_list(c, list);
        }
        let w = (area.width * 9 / 10).min(area.width.saturating_sub(2));
        let h = (area.height * 4 / 5).max(6).min(area.height);
        let x0 = area.x + (area.width - w) / 2;
        let y0 = area.y + (area.height - h) / 2;
        let list = Rect::new(x0, y0, w / 2, h);
        self.draw_list(c, list);
        let Some(it) = self.items.get(self.sel) else {
            return;
        };
        let opened = open.iter().find(|o| o.name == it.path);
        let line = match it.line {
            Some(l) => Some(l.saturating_sub(1) as usize),
            None if self.kind == Pick::OpenFiles => opened.map(|o| o.cursor),
            None => None,
        };
        let side = Rect::new(x0 + list.width, y0, w - list.width, h);
        self.peek.draw(c, side, &self.root, &it.path, line, opened);
    }

    /// The list's box alone, over the middle of `area`.
    fn list_area(&self, area: Rect) -> Rect {
        let share = if matches!(self.kind, Pick::Grep | Pick::Found) {
            3
        } else {
            2
        };
        let w = (area.width * share / 5)
            .max(60)
            .min(area.width.saturating_sub(2));
        let rows = match self.kind {
            Pick::OpenFiles => self.items.len().max(1) as u16,
            _ => (area.height / 2).max(4),
        };
        let h = (rows + 4).min(area.height);
        let x0 = area.x + (area.width - w) / 2;
        let y0 = area.y + (area.height - h) / 2;
        Rect::new(x0, y0, w, h)
    }

    /// Draws the query and the items in a box filling `area`.
    fn draw_list(&mut self, c: &mut Canvas, area: Rect) {
        let (x0, y0, w, h) = (area.x, area.y, area.width, area.height);
        super::popup::frame(c, x0, y0, w, h);
        let x = c.put(x0 + 2, y0 + 1, "› ", theme::bold(ACCENT).bg(PANEL));
        keybar::typed(c, x, y0 + 1, self.query.text(), self.query.cursor());
        let count = match self.kind {
            Pick::Files => Some(format!("{} / {}", self.items.len(), self.all.len())),
            Pick::Grep if !self.query.is_empty() => Some(self.items.len().to_string()),
            Pick::Found => Some(self.items.len().to_string()),
            _ => None,
        };
        if let Some(count) = count {
            let cx = x0 + w - 2 - count.chars().count() as u16;
            c.put(cx, y0 + 1, &count, theme::fg(MUTED).bg(PANEL));
        }
        let height = h.saturating_sub(4) as usize;
        self.rows = height;
        if self.sel < self.top {
            self.top = self.sel;
        } else if height > 0 && self.sel >= self.top + height {
            self.top = self.sel + 1 - height;
        }
        let inner = Rect::new(x0 + 1, y0, w.saturating_sub(2), h);
        let mut sub = Canvas::new(&mut *c.buf, inner);
        let name_w = self
            .items
            .iter()
            .map(|it| name_of(&it.path).chars().count() + if it.dirty { 2 } else { 0 })
            .max()
            .unwrap_or(0)
            .clamp(14, 30) as u16;
        for (n, it) in self.items.iter().enumerate().skip(self.top).take(height) {
            let y = y0 + 2 + (n - self.top) as u16;
            let bg = if n == self.sel { SEL } else { PANEL };
            sub.fill(inner.x, y, inner.width, bg);
            match self.kind {
                Pick::Grep | Pick::Found => draw_line(&mut sub, inner.x + 1, y, it, bg),
                _ => draw_file(&mut sub, inner.x + 1, y, it, name_w, bg),
            }
        }
    }
}

fn item(path: &str, line: Option<u32>, text: String, hits: Vec<usize>, dirty: bool) -> Item {
    Item {
        path: path.to_string(),
        line,
        col: None,
        text,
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

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A file's name, bold, then its folder.
fn draw_file(c: &mut Canvas, x0: u16, y: u16, it: &Item, name_w: u16, bg: ratatui::style::Color) {
    let name_start = it.path.len() - name_of(&it.path).len();
    let name_start = it.path[..name_start].chars().count();
    let chars: Vec<char> = it.path.chars().collect();
    let mut x = x0;
    for (i, ch) in chars.iter().enumerate().skip(name_start) {
        let color = if it.hits.contains(&i) { ACCENT } else { FG };
        x = c.put(x, y, &ch.to_string(), theme::bold(color).bg(bg));
    }
    if it.dirty {
        c.put(x + 1, y, "●", theme::fg(FG).bg(bg));
    }
    let mut x = x0 + name_w + 2;
    let dir = name_start.saturating_sub(1);
    for (i, ch) in chars.iter().enumerate().take(dir) {
        let color = if it.hits.contains(&i) { ACCENT } else { MUTED };
        x = c.put(x, y, &ch.to_string(), theme::fg(color).bg(bg));
    }
}

/// A search's line: where it is, then its text with the match picked out.
fn draw_line(c: &mut Canvas, x0: u16, y: u16, it: &Item, bg: ratatui::style::Color) {
    let at = format!("{}:{}", it.path, it.line.unwrap_or(0));
    let x = c.put(x0, y, &at, theme::fg(MUTED).bg(bg)) + 2;
    let mut x = x;
    for (i, ch) in it.text.chars().enumerate() {
        let style = if it.hits.contains(&i) {
            theme::bold(ACCENT).bg(bg)
        } else {
            theme::fg(it.color.unwrap_or(FG)).bg(bg)
        };
        let ch = if ch == '\t' { ' ' } else { ch };
        x = c.put(x, y, &ch.to_string(), style);
    }
}

/// The text of each file under `root`, or none for one that's too big, binary or not text.
fn read_all(root: &Path, paths: &[(String, bool)]) -> HashMap<String, Option<String>> {
    let read = |p: &str| {
        let full = root.join(p);
        if std::fs::metadata(&full).ok()?.len() > MAX_FILE {
            return None;
        }
        String::from_utf8(super::peek::read_text(&full, MAX_FILE)?).ok()
    };
    paths.iter().map(|(p, _)| (p.clone(), read(p))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(f: &mut Finder, text: &str) {
        for c in text.chars() {
            f.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    fn paths(list: &[&str]) -> Vec<(String, bool)> {
        list.iter().map(|p| (p.to_string(), false)).collect()
    }

    #[test]
    fn files_narrow_by_fuzzy_match_and_enter_opens_the_best() {
        let mut f = Finder::new(
            Pick::Files,
            Path::new("."),
            paths(&["src/versions.rs", "src/review/mod.rs", "README.md"]),
        );
        assert_eq!(f.items.len(), 3);
        typed(&mut f, "revmod");
        assert_eq!(f.items.len(), 1);
        let enter = f.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(enter, Outcome::Pick(it, How::Here) if it.path == "src/review/mod.rs"));
    }

    #[test]
    fn a_search_lists_each_line_holding_the_text() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn one() {}\n    let Two = 2;\n").unwrap();
        std::fs::write(dir.path().join("b.rs"), "two\n").unwrap();
        std::fs::write(dir.path().join("bin"), b"two\0").unwrap();
        let mut f = Finder::new(Pick::Grep, dir.path(), paths(&["a.rs", "b.rs", "bin"]));
        typed(&mut f, "two");
        let found: Vec<(&str, Option<u32>, &str)> = f
            .items
            .iter()
            .map(|it| (it.path.as_str(), it.line, it.text.as_str()))
            .collect();
        assert_eq!(
            found,
            [("a.rs", Some(2), "let Two = 2;"), ("b.rs", Some(1), "two")]
        );
        assert_eq!(f.items[0].hits, [4, 5, 6]);
        f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        typed(&mut f, "Two");
        assert_eq!(f.items.len(), 1);
        let enter = f.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            matches!(enter, Outcome::Pick(it, How::Here) if it.path == "a.rs" && it.line == Some(2))
        );
    }

    #[test]
    fn alt_i_takes_in_ignored_files_and_leaves_them_out_again() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("target")).unwrap();
        std::fs::write(dir.path().join("a.rs"), "two\n").unwrap();
        std::fs::write(dir.path().join("target/b.rs"), "two\n").unwrap();
        let mut f = Finder::new(Pick::Grep, dir.path(), paths(&["a.rs"]));
        typed(&mut f, "two");
        assert_eq!(f.items.len(), 1);
        let alt_i = KeyEvent::new(KeyCode::Char('i'), KeyModifiers::ALT);
        f.key(alt_i);
        assert!(f.with_ignored());
        let mut found: Vec<&str> = f.items.iter().map(|it| it.path.as_str()).collect();
        found.sort();
        assert_eq!(found, ["a.rs", "target/b.rs"]);
        f.key(alt_i);
        assert_eq!(f.items.len(), 1);
    }

    fn press(f: &mut Finder, keys: &str) -> Vec<usize> {
        crate::edit::spec::keys(keys)
            .into_iter()
            .map(|k| {
                f.key(k);
                f.sel
            })
            .collect()
    }

    #[test]
    fn tab_steps_through_the_list_wrapping_and_pages_go_by_the_rows_shown() {
        let names: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut f = Finder::new(Pick::Files, Path::new("."), paths(&names));
        f.rows = 4;
        assert_eq!(press(&mut f, "<S-tab><tab><tab>"), [9, 0, 1]);
        f.key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(f.sel, 5);
        assert_eq!(press(&mut f, "<C-d><C-u>"), [9, 5]);
        f.key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        assert_eq!(f.sel, 1);
        assert_eq!(press(&mut f, "<end><home><up><C-p><down>"), [9, 0, 9, 8, 9]);
    }

    #[test]
    fn alt_enter_opens_behind_the_list_and_ctrl_s_ctrl_v_in_splits() {
        let mut f = Finder::new(Pick::Files, Path::new("."), paths(&["a.rs", "b.rs"]));
        f.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        let how = |out| match out {
            Outcome::Pick(it, how) => Some((it.path, how)),
            _ => None,
        };
        let alt_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT);
        let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
        assert_eq!(how(f.key(alt_enter)), Some(("b.rs".into(), How::Behind)));
        let below = Some(("b.rs".into(), How::Split { right: false }));
        assert_eq!(how(f.key(ctrl('s'))), below);
        let right = Some(("b.rs".into(), How::Split { right: true }));
        assert_eq!(how(f.key(ctrl('v'))), right);
    }

    #[test]
    fn a_pipe_is_neither_searched_nor_shown() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "two\n").unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(dir.path().join("pipe"))
            .status();
        assert!(made.unwrap().success());
        let root = dir.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        // Reading a pipe with no writer waits forever, so this fails rather than hangs.
        std::thread::spawn(move || {
            let mut f = Finder::new(Pick::Grep, &root, paths(&["pipe", "a.rs"]));
            typed(&mut f, "two");
            let found = f.items.len();
            let mut f = Finder::new(Pick::Files, &root, paths(&["pipe"]));
            let area = Rect::new(0, 0, 100, 20);
            let mut screen = ratatui::buffer::Buffer::empty(area);
            f.draw(&mut Canvas::new(&mut screen, area), area, &[]);
            tx.send(found).unwrap();
        });
        let found = rx.recv_timeout(std::time::Duration::from_secs(5));
        assert_eq!(found, Ok(1));
    }
}
