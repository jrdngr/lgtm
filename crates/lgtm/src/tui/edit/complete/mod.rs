//! The completion menu in insert mode: what the server offered, narrowed by what's typed,
//! the one picked shown in the text, and putting it in.

mod apply;
mod resolve;

pub use resolve::Late;

#[cfg(test)]
mod tests_menu;

use std::path::{Path, PathBuf};

use lgtm_core::fuzzy;
use lgtm_lsp::{Item, pos};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ropey::Rope;

use super::Editor;
use super::code::{is_word, word_start};
use crate::edit::buffer::{Buffer, Sel};
use crate::edit::keys::Mode;
use crate::edit::repeat::Completed;

/// The most rows the menu shows.
pub const ROWS: usize = 10;
/// Word chars typed before the menu asks on its own.
const MIN_TYPED: usize = 2;

pub struct Menu {
    /// The file it's for.
    pub path: PathBuf,
    /// Where the word being completed starts.
    pub from: usize,
    items: Vec<Item>,
    /// The items that match what's typed, best first.
    pub shown: Vec<usize>,
    /// The one picked, once `Tab` or the arrows moved onto one.
    pub sel: Option<usize>,
    pub top: usize,
    /// Whether typing more should ask the server again.
    incomplete: bool,
    enc: pos::Encoding,
    /// The text and cursors from before the pick was shown in it.
    before: Option<(Rope, Sel, Vec<Sel>)>,
    /// The buffer's version and cursors as the menu last left them or narrowed to them.
    seen: (u64, Sel, Vec<Sel>),
    /// The items asked to be filled in with their docs.
    asked: Vec<usize>,
}

impl Menu {
    pub fn new(
        path: PathBuf,
        from: usize,
        items: Vec<Item>,
        incomplete: bool,
        enc: pos::Encoding,
    ) -> Self {
        Self {
            path,
            from,
            items,
            shown: vec![],
            sel: None,
            top: 0,
            incomplete,
            enc,
            before: None,
            seen: (0, Sel::point(0), vec![]),
            asked: vec![],
        }
    }

    fn see(&mut self, b: &Buffer) {
        self.seen = (b.version, b.sel, b.extra.clone());
    }

    /// Whether `b`, the file at `path`, is as the menu last saw it, so that its pick can come
    /// out of the text or go in at its word.
    pub fn fits(&self, path: &Path, b: &Buffer) -> bool {
        path == self.path && self.seen == (b.version, b.sel, b.extra.clone())
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    pub fn item(&self, n: usize) -> &Item {
        &self.items[self.shown[n]]
    }

    /// The picked item and its place in the server's list.
    pub fn picked(&self) -> Option<(usize, &Item)> {
        let i = self.shown[self.sel?];
        Some((i, &self.items[i]))
    }

    /// Fills in item `i` with what resolving it brought.
    pub fn resolved(&mut self, i: usize, got: Item) {
        let Some(it) = self.items.get_mut(i) else {
            return;
        };
        it.docs = got.docs.or(it.docs.take());
        it.detail = got.detail.or(it.detail.take());
        if it.more.is_empty() {
            it.more = got.more;
        }
    }

    /// Narrows to the items that match the word typed so far, best first.
    pub fn narrow(&mut self, b: &Buffer) {
        let typed = b.slice(self.from, b.sel.head);
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        order.sort_by(|&x, &y| self.items[x].sort.cmp(&self.items[y].sort));
        self.shown = if typed.is_empty() {
            order
        } else {
            let items = &self.items;
            let pairs = order.iter().map(|&i| (i, items[i].filter.as_str()));
            let mut ranked: Vec<(usize, i64)> = fuzzy::rank(&typed, pairs, |p| p.1)
                .into_iter()
                .map(|((i, _), m)| (i, m.score))
                .collect();
            // Ties keep the server's order.
            ranked.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
            ranked.into_iter().map(|(i, _)| i).collect()
        };
        self.sel = None;
        self.top = 0;
        self.see(b);
    }

    /// Moves the pick `by` rows, wrapping, from none picked.
    pub fn step(&mut self, by: isize) {
        let n = self.shown.len() as isize;
        if n == 0 {
            return;
        }
        let at = match self.sel {
            Some(s) => (s as isize + by).rem_euclid(n),
            None if by > 0 => 0,
            None => (n + by).rem_euclid(n),
        } as usize;
        self.sel = Some(at);
        if at < self.top {
            self.top = at;
        } else if at >= self.top + ROWS {
            self.top = at + 1 - ROWS;
        }
    }

    /// Moves the pick `by` rows and shows it in the text at every cursor, in place of the
    /// word typed.
    pub fn pick(&mut self, by: isize, b: &mut Buffer) {
        self.revert(b);
        self.step(by);
        let Some(n) = self.sel else {
            return;
        };
        self.before = Some((b.text.clone(), b.sel, b.extra.clone()));
        apply::put(b, self.item(n), self.from, self.enc, false);
        self.see(b);
    }

    /// Takes the pick shown out of the text, back to what was typed.
    pub fn revert(&mut self, b: &mut Buffer) {
        if let Some((text, sel, extra)) = self.before.take() {
            b.set_text(text);
            b.sel = sel;
            b.extra = extra;
            self.see(b);
        }
    }

    /// Puts the pick in for good, with the edits it brings elsewhere, like an import, and
    /// returns its place in the server's list and what went in at the primary's gap. None
    /// when there's no pick.
    pub fn accept(&mut self, b: &mut Buffer) -> Option<(usize, Completed)> {
        let (i, _) = self.picked()?;
        self.revert(b);
        let n = self.sel?;
        Some((i, apply::put(b, self.item(n), self.from, self.enc, true)))
    }
}

/// Where completions were asked for: the file, the cursor, and its line up to it.
pub struct Asked {
    path: PathBuf,
    at: usize,
    line: String,
}

impl Asked {
    pub fn new(path: &Path, b: &Buffer) -> Self {
        let at = b.sel.head;
        Self {
            path: path.to_path_buf(),
            at,
            line: b.slice(b.line_start(b.line_of(at)), at),
        }
    }

    /// Whether an answer still fits `b`, the file at `path`: its line the same up to where
    /// it was asked, and only a word typed after.
    pub fn holds(&self, path: &Path, b: &Buffer) -> bool {
        let head = b.sel.head;
        let start = b.line_start(b.line_of(head));
        path == self.path
            && start <= self.at
            && self.at <= head
            && b.slice(start, self.at) == self.line
            && b.slice(self.at, head).chars().all(is_word)
    }
}

impl Editor {
    /// Takes the keys the completion menu answers: moving its pick, putting it in, and
    /// closing it. Any other key puts the pick in first. Returns whether the key was the
    /// menu's.
    pub(super) fn menu_key(&mut self, key: &KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.keys.mode == Mode::Insert && ctrl && key.code == KeyCode::Char('x') {
            self.ask_completion(None);
            return true;
        }
        let (Some(menu), Some(o)) = (self.menu.as_mut(), self.open.get_mut(self.cur)) else {
            return false;
        };
        let b = &mut o.buf;
        let enc = menu.enc;
        let half = (ROWS / 2) as isize;
        match key.code {
            KeyCode::Down | KeyCode::Tab => menu.pick(1, b),
            KeyCode::Char('n') if ctrl => menu.pick(1, b),
            KeyCode::Up | KeyCode::BackTab => menu.pick(-1, b),
            KeyCode::Char('p') if ctrl => menu.pick(-1, b),
            KeyCode::PageDown => menu.pick(half, b),
            KeyCode::Char('d') if ctrl => menu.pick(half, b),
            KeyCode::PageUp => menu.pick(-half, b),
            KeyCode::Char('u') if ctrl => menu.pick(-half, b),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::ALT) => {
                menu.revert(b);
                self.menu = None;
                self.ask_signature();
            }
            KeyCode::Enter if menu.sel.is_some() => {
                if let Some(took) = menu.accept(b) {
                    self.took(took, enc);
                }
                self.menu = None;
                self.menu_closed();
            }
            _ => {
                let took = menu.accept(b);
                let accepted = took.is_some();
                if let Some(took) = took {
                    self.took(took, enc);
                }
                let typing = matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace) && !ctrl;
                if accepted || !typing {
                    self.menu = None;
                }
                return false;
            }
        }
        self.resolve_pick();
        true
    }

    /// Puts the pick in and closes the menu, for input that isn't the menu's.
    pub(super) fn close_menu(&mut self) {
        self.drop_stale_menu();
        let (Some(mut menu), Some(o)) = (self.menu.take(), self.open.get_mut(self.cur)) else {
            return;
        };
        if let Some(took) = menu.accept(&mut o.buf) {
            self.took(took, menu.enc);
        }
    }

    /// Closes the menu, leaving the text as it is, once the text, the cursors, the file in
    /// view or the mode changed other than through it.
    pub(super) fn drop_stale_menu(&mut self) {
        let fresh = self.menu.as_ref().is_some_and(|m| {
            self.keys.mode == Mode::Insert
                && self
                    .open
                    .get(self.cur)
                    .is_some_and(|o| m.fits(&o.real, &o.buf))
        });
        if !fresh {
            self.menu = None;
        }
    }

    /// After `Enter` put the pick in: asks again when it ends in a char that asks, and for
    /// signature help.
    fn menu_closed(&mut self) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let head = o.buf.sel.head;
        let last = head.checked_sub(1).and_then(|at| o.buf.char(at));
        if let Some(c) = last.filter(|&c| self.servers.lsp.triggers(&o.real, c)) {
            self.ask_completion(Some(c));
        }
        self.ask_signature();
    }

    /// After a key in insert mode: narrows the menu to what's typed, or asks for one when a
    /// word grows long enough or the server's trigger char was typed.
    pub(super) fn after_insert_key(&mut self, key: &KeyEvent) {
        if self.keys.mode != Mode::Insert || crate::edit::keymap::undo_key(key).is_some() {
            self.menu = None;
            self.close_signature();
            return;
        }
        self.signature_after(key);
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let b = &o.buf;
        let head = b.sel.head;
        let typed = match key.code {
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => Some(c),
            KeyCode::Backspace => None,
            _ => return,
        };
        if let Some(menu) = self.menu.as_mut() {
            let left = head < menu.from || b.line_of(head) != b.line_of(menu.from);
            let broke = typed.is_some_and(|c| !is_word(c));
            if left || broke || menu.path != o.real {
                self.menu = None;
            } else {
                menu.narrow(b);
                let again = menu.incomplete;
                if menu.is_empty() {
                    self.menu = None;
                }
                if again {
                    self.ask_completion(None);
                }
                return;
            }
        }
        let Some(c) = typed else {
            return;
        };
        if self.servers.lsp.triggers(&o.real, c) {
            self.ask_completion(Some(c));
        } else if is_word(c) && head - word_start(b, head) >= MIN_TYPED {
            self.ask_completion(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lgtm_lsp::{Pos, Range};
    use std::path::Path;

    pub(super) fn item(label: &str, sort: &str) -> Item {
        Item {
            label: label.into(),
            filter: label.into(),
            sort: sort.into(),
            insert: label.into(),
            ..Item::default()
        }
    }

    fn typed(text: &str) -> Buffer {
        let mut b = Buffer::with_text(Path::new("/a.rs"), "a.rs", text);
        b.sel = Sel::point(text.find('|').unwrap());
        b.remove(b.sel.head, b.sel.head + 1);
        b
    }

    #[test]
    fn typing_narrows_the_menu_and_tab_picks_wrapping_around() {
        let b = typed("let x = pu|");
        let items = vec![item("push", "2"), item("pop", "1"), item("put", "3")];
        let mut m = Menu::new("/a.rs".into(), 8, items, false, pos::Encoding::Utf16);
        m.narrow(&b);
        let labels = |m: &Menu| {
            (0..m.shown.len())
                .map(|n| m.item(n).label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&m), ["push", "put"]);
        assert_eq!(m.sel, None);
        m.step(1);
        m.step(1);
        m.step(1);
        assert_eq!(m.sel, Some(0));
        m.step(-1);
        assert_eq!(m.sel, Some(1));
    }

    #[test]
    fn a_picked_item_replaces_the_word_and_brings_its_import() {
        let mut b = typed("fn f() {\n    HashM|\n}\n");
        let at = |line, col| Pos { line, col };
        let mut it = item("HashMap", "1");
        it.edit = Some((
            Range {
                start: at(1, 4),
                end: at(1, 9),
            },
            "HashMap".into(),
        ));
        it.more = vec![(
            Range {
                start: at(0, 0),
                end: at(0, 0),
            },
            "use std::collections::HashMap;\n".into(),
        )];
        let mut m = Menu {
            shown: vec![0],
            sel: Some(0),
            ..Menu::new("/a.rs".into(), 13, vec![it], false, pos::Encoding::Utf16)
        };
        m.accept(&mut b);
        assert_eq!(
            b.text.to_string(),
            "use std::collections::HashMap;\nfn f() {\n    HashMap\n}\n"
        );
        assert_eq!(b.slice(b.sel.head - 7, b.sel.head), "HashMap");
        assert_eq!(b.char(b.sel.head), Some('\n'));
    }

    /// An editor typing at `|` in `text`, with the menu open on `items` for the word there.
    pub(super) fn menu_on(text: &str, items: Vec<Item>) -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let at = text.find('|').unwrap();
        std::fs::write(dir.path().join("a.txt"), text.replace('|', "")).unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        e.open[e.cur].buf.sel = Sel::point(at);
        press(&mut e, "i");
        let o = &e.open[e.cur];
        let from = word_start(&o.buf, at);
        let mut m = Menu::new(o.real.clone(), from, items, false, pos::Encoding::Utf16);
        m.narrow(&o.buf);
        e.menu = Some(m);
        (dir, e)
    }

    pub(super) fn press(e: &mut Editor, keys: &str) {
        for key in crate::edit::spec::keys(keys) {
            e.key(key);
        }
    }

    pub(super) fn text(e: &Editor) -> String {
        e.open[e.cur].buf.text.to_string()
    }

    pub(super) fn pu() -> Vec<Item> {
        vec![item("push", "1"), item("put", "2")]
    }

    #[test]
    fn tab_shows_each_pick_in_the_text_and_typing_puts_it_in_before_the_key() {
        let (_dir, mut e) = menu_on("x.pu|;\n", pu());
        press(&mut e, "<tab>");
        assert_eq!(text(&e), "x.push;\n");
        press(&mut e, "<tab>");
        assert_eq!(text(&e), "x.put;\n");
        press(&mut e, "<S-tab>");
        assert_eq!(text(&e), "x.push;\n");
        press(&mut e, "s");
        assert_eq!(text(&e), "x.pushs;\n");
        assert!(e.menu.is_none());
        assert_eq!(e.keys.mode, Mode::Insert);
    }

    #[test]
    fn alt_c_takes_the_pick_out_and_closes_only_the_menu() {
        let (_dir, mut e) = menu_on("x.pu|;\n", pu());
        press(&mut e, "<tab><tab><A-c>");
        assert_eq!(text(&e), "x.pu;\n");
        assert!(e.menu.is_none());
        assert_eq!(e.keys.mode, Mode::Insert);
        press(&mut e, "t");
        assert_eq!(text(&e), "x.put;\n");
    }

    #[test]
    fn esc_and_backspace_put_the_pick_in_and_then_do_their_own_thing() {
        let (_dir, mut e) = menu_on("x.pu|;\n", pu());
        press(&mut e, "<tab><esc>");
        assert_eq!(text(&e), "x.push;\n");
        assert_eq!(e.keys.mode, Mode::Normal);
        assert!(e.menu.is_none());

        let (_dir, mut e) = menu_on("x.pu|;\n", pu());
        press(&mut e, "<tab><bs>");
        assert_eq!(text(&e), "x.pus;\n");
        assert!(e.menu.is_none());
    }

    #[test]
    fn with_nothing_picked_typing_narrows_and_esc_leaves_the_text_alone() {
        let (_dir, mut e) = menu_on("x.pu|;\n", pu());
        press(&mut e, "s");
        assert_eq!(e.menu.as_ref().map(|m| m.shown.len()), Some(1));
        press(&mut e, "<esc>");
        assert_eq!(text(&e), "x.pus;\n");
        assert!(e.menu.is_none());
    }

    #[test]
    fn a_pick_goes_in_at_every_cursor_on_its_own_word() {
        let mut b = typed("a.pu|\nb.pu\nc.xpo\n");
        b.extra = vec![Sel::point(9), Sel::point(15)];
        let mut it = item("push", "1");
        let at = |col| Pos { line: 0, col };
        it.edit = Some((
            Range {
                start: at(2),
                end: at(4),
            },
            "push".into(),
        ));
        let mut m = Menu {
            shown: vec![0],
            ..Menu::new("/a.rs".into(), 2, vec![it], false, pos::Encoding::Utf16)
        };
        m.pick(1, &mut b);
        assert_eq!(b.text.to_string(), "a.push\nb.push\nc.push\n");
        let (sels, main) = b.all();
        let heads: Vec<usize> = sels.iter().map(|s| s.head).collect();
        assert_eq!((heads, main), (vec![6, 13, 20], 0));
        m.revert(&mut b);
        assert_eq!(b.text.to_string(), "a.pu\nb.pu\nc.xpo\n");
        assert_eq!(
            b.all().0.iter().map(|s| s.head).collect::<Vec<_>>(),
            [4, 9, 15]
        );
    }

    #[test]
    fn the_picks_detail_and_docs_show_beside_the_menu() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::layout::Rect;
        let mut items = pu();
        items[0].detail = Some("fn push(&mut self)".into());
        items[0].docs = Some("Appends.".into());
        let (_dir, mut e) = menu_on("x.pu|;\n", items);
        e.files = false;
        press(&mut e, "<tab>");
        let area = Rect::new(0, 0, 70, 8);
        let mut screen = Screen::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        let rows: Vec<String> = (0..area.height)
            .map(|y| (0..area.width).map(|x| screen[(x, y)].symbol()).collect())
            .collect();
        let (y, row) = rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.contains("push "))
            .unwrap();
        let menu_right = row.find("push").unwrap() + 4;
        let detail = rows[y].find("fn push(&mut self)").unwrap();
        assert!(detail > menu_right, "{rows:#?}");
        assert!(
            rows[y + 1..]
                .iter()
                .any(|r| r.find("Appends.").is_some_and(|x| x > menu_right))
        );
    }
}
