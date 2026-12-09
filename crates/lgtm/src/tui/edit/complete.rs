//! The completion menu in insert mode: what the server offered, narrowed by what's typed,
//! and putting the one picked in.

use std::path::PathBuf;

use lgtm_core::fuzzy;
use lgtm_lsp::{Item, pos};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Editor;
use super::code::{is_word, word_start};
use crate::edit::buffer::{Buffer, Sel};
use crate::edit::insert;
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
        }
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    pub fn item(&self, n: usize) -> &Item {
        &self.items[self.shown[n]]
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
            None => n - 1,
        } as usize;
        self.sel = Some(at);
        if at < self.top {
            self.top = at;
        } else if at >= self.top + ROWS {
            self.top = at + 1 - ROWS;
        }
    }

    /// Puts item `n` in for the word, with the edits it brings elsewhere, like an import.
    /// Returns what went in at the gap.
    pub fn apply(&self, n: usize, b: &mut Buffer) -> Completed {
        let item = self.item(n);
        let head = b.sel.head;
        let held = insert::hold(b);
        let (from, to, text) = match &item.edit {
            Some((range, text)) => {
                let from = pos::to_char(&b.text, range.start, self.enc).min(head);
                let to = pos::to_char(&b.text, range.end, self.enc).max(head);
                (from, to, text.as_str())
            }
            None => (self.from, head, item.insert.as_str()),
        };
        let done = Completed {
            before: head - from,
            after: to - head,
            text: text.to_string(),
        };
        b.remove(from, to);
        b.insert(from, text);
        let mut cursor = from + text.chars().count();
        let mut more: Vec<(usize, usize, &str)> = item
            .more
            .iter()
            .map(|(r, t)| {
                let start = pos::to_char(&b.text, r.start, self.enc);
                let end = pos::to_char(&b.text, r.end, self.enc);
                (start, end, t.as_str())
            })
            .filter(|&(_, end, _)| end <= from)
            .collect();
        // From the last, so each edit's places hold.
        more.sort_by_key(|&(start, _, _)| std::cmp::Reverse(start));
        for (start, end, t) in more {
            b.remove(start, end);
            b.insert(start, t);
            cursor = cursor + t.chars().count() - (end - start);
        }
        b.sel = Sel::point(cursor);
        held.release(b, true);
        done
    }
}

impl Editor {
    /// Takes the keys the completion menu answers: moving its pick, putting it in, and
    /// closing it. Returns whether the key was the menu's.
    pub(super) fn menu_key(&mut self, key: &KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.keys.mode == Mode::Insert && ctrl && key.code == KeyCode::Char('x') {
            self.ask_completion(None);
            return true;
        }
        let Some(menu) = self.menu.as_mut() else {
            return false;
        };
        match key.code {
            KeyCode::Down | KeyCode::Tab => menu.step(1),
            KeyCode::Char('n') if ctrl => menu.step(1),
            KeyCode::Up | KeyCode::BackTab => menu.step(-1),
            KeyCode::Char('p') if ctrl => menu.step(-1),
            KeyCode::Enter if menu.sel.is_some() => {
                let menu = self.menu.take();
                if let (Some(menu), Some(o)) = (menu, self.open.get_mut(self.cur))
                    && let Some(n) = menu.sel
                {
                    let done = menu.apply(n, &mut o.buf);
                    self.keys.completed(done);
                }
            }
            _ => {
                if !matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace) || ctrl {
                    self.menu = None;
                }
                return false;
            }
        }
        true
    }

    /// After a key in insert mode: narrows the menu to what's typed, or asks for one when a
    /// word grows long enough or the server's trigger char was typed.
    pub(super) fn after_insert_key(&mut self, key: &KeyEvent) {
        if self.keys.mode != Mode::Insert {
            self.menu = None;
            return;
        }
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

    fn item(label: &str, sort: &str) -> Item {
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
        let m = Menu {
            shown: vec![0],
            ..Menu::new("/a.rs".into(), 13, vec![it], false, pos::Encoding::Utf16)
        };
        m.apply(0, &mut b);
        assert_eq!(
            b.text.to_string(),
            "use std::collections::HashMap;\nfn f() {\n    HashMap\n}\n"
        );
        assert_eq!(b.slice(b.sel.head - 7, b.sel.head), "HashMap");
        assert_eq!(b.char(b.sel.head), Some('\n'));
    }
}
