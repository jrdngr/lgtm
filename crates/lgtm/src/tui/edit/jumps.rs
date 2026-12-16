//! The jumplist: selections saved before the cursor jumps, in this file or another, to go back
//! and forth through with `C-o` and `C-i`.

use super::{Editor, Place};
use crate::edit::buffer::{Change, Sel};

/// The most jumps kept: the oldest go first.
const CAPACITY: usize = 30;

/// A file and its selections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jump {
    pub name: String,
    pub sel: Sel,
    pub extra: Vec<Sel>,
}

#[derive(Default)]
pub struct Jumps {
    list: Vec<Jump>,
    /// Where `C-o` and `C-i` stand: the list's length when at its end.
    current: usize,
}

impl Jumps {
    /// Saves `jump` after the one in use, dropping those ahead of it, unless it's the last
    /// one saved already.
    pub fn push(&mut self, jump: Jump) -> usize {
        self.list.truncate(self.current);
        let mut dropped = 0;
        if self.list.last() != Some(&jump) {
            while self.list.len() >= CAPACITY {
                self.list.remove(0);
                dropped += 1;
            }
            self.list.push(jump);
            self.current = self.list.len();
        }
        dropped
    }

    /// `count` jumps back from `here`, which is saved first when at the list's end. A jump to
    /// where the cursor is already is passed over.
    pub fn back(&mut self, here: Jump, count: usize) -> Option<Jump> {
        let mut to = self.current.checked_sub(count)?;
        if self.current == self.list.len() {
            to = to.saturating_sub(self.push(here.clone()));
        }
        self.current = to;
        if self.list.get(to) == Some(&here) {
            self.current = to.checked_sub(1)?;
        }
        self.list.get(self.current).cloned()
    }

    /// `count` jumps forward, when there are that many ahead.
    pub fn forward(&mut self, count: usize) -> Option<Jump> {
        if self.current + count >= self.list.len() {
            return None;
        }
        self.current += count;
        self.list.get(self.current).cloned()
    }

    /// Moves the jumps into the file `name` through its `changes`, dropping one that comes
    /// to match the jump before it.
    pub fn map(&mut self, name: &str, changes: &[Change]) {
        let at = |p: usize| changes.iter().fold(p, |p, c| c.map(p));
        let sel = |s: Sel| Sel::new(at(s.anchor), at(s.head));
        for j in self.list.iter_mut().filter(|j| j.name == name) {
            j.sel = sel(j.sel);
            for e in &mut j.extra {
                *e = sel(*e);
            }
        }
        let mut i = 1;
        while i < self.list.len() {
            if self.list[i] != self.list[i - 1] {
                i += 1;
                continue;
            }
            self.list.remove(i);
            if i <= self.current {
                self.current -= 1;
            }
        }
    }

    /// Makes the jumps into the file `from` jumps into `to`.
    pub fn rename(&mut self, from: &str, to: &str) {
        for j in self.list.iter_mut().filter(|j| j.name == from) {
            j.name = to.to_string();
        }
    }

    /// Drops the jumps into the file `name`.
    pub fn remove(&mut self, name: &str) {
        let before = self.list[..self.current.min(self.list.len())]
            .iter()
            .filter(|j| j.name == name)
            .count();
        self.list.retain(|j| j.name != name);
        self.current = (self.current - before).min(self.list.len());
    }
}

impl Editor {
    /// The file in view and its selections.
    fn here(&self) -> Option<Jump> {
        let b = self.current()?;
        Some(Jump {
            name: b.name.clone(),
            sel: b.sel,
            extra: b.extra.clone(),
        })
    }

    /// Moves the jumps through the edits made to the open files since last time.
    pub(super) fn map_jumps(&mut self) {
        for o in &mut self.open {
            let changes = o.buf.take_changes();
            if !changes.is_empty() {
                self.jumps.map(&o.buf.name, &changes);
            }
        }
    }

    /// Saves where the cursor is to the jumplist, before it jumps.
    pub(super) fn push_jump(&mut self) {
        self.map_jumps();
        if let Some(here) = self.here() {
            self.jumps.push(here);
        }
    }

    pub(super) fn jump_back(&mut self, count: usize) {
        self.map_jumps();
        let Some(here) = self.here() else {
            return;
        };
        if let Some(to) = self.jumps.back(here, count) {
            self.go_jump(to);
        }
    }

    pub(super) fn jump_forward(&mut self, count: usize) {
        self.map_jumps();
        if let Some(to) = self.jumps.forward(count) {
            self.go_jump(to);
        }
    }

    /// Shows the jump's file with its selections, centered when they're out of view.
    fn go_jump(&mut self, to: Jump) {
        if self.current().is_none_or(|b| b.name != to.name)
            && let Err(e) = self.open(&to.name, 0)
        {
            self.notice = Some(format!("couldn't open {}: {e}", to.name));
            return;
        }
        if let Some(o) = self.open.get_mut(self.cur) {
            o.buf.sel = to.sel;
            o.buf.extra = to.extra;
            o.buf.clamp();
            o.place = Some(Place::CenterIfHidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, head: usize) -> Jump {
        Jump {
            name: name.into(),
            sel: Sel::point(head),
            extra: vec![],
        }
    }

    #[test]
    fn back_saves_where_the_cursor_is_so_forward_returns_to_it() {
        let mut j = Jumps::default();
        j.push(at("a", 1));
        j.push(at("b", 2));
        assert_eq!(j.back(at("b", 9), 1), Some(at("b", 2)));
        assert_eq!(j.back(at("b", 2), 1), Some(at("a", 1)));
        assert_eq!(j.back(at("a", 1), 1), None);
        assert_eq!(j.forward(1), Some(at("b", 2)));
        assert_eq!(j.forward(1), Some(at("b", 9)));
        assert_eq!(j.forward(1), None);
    }

    #[test]
    fn back_passes_over_a_jump_to_where_the_cursor_is() {
        let mut j = Jumps::default();
        j.push(at("a", 1));
        j.push(at("a", 5));
        assert_eq!(j.back(at("a", 5), 1), Some(at("a", 1)));
    }

    #[test]
    fn a_push_after_going_back_takes_the_place_of_the_jumps_from_there_on() {
        let mut j = Jumps::default();
        j.push(at("a", 1));
        j.push(at("a", 2));
        j.push(at("a", 3));
        assert_eq!(j.back(at("a", 4), 2), Some(at("a", 2)));
        // The cursor moved on from 2 to 7, and jumps from there.
        j.push(at("a", 7));
        assert_eq!(j.forward(1), None);
        assert_eq!(j.back(at("a", 8), 1), Some(at("a", 7)));
        assert_eq!(j.back(at("a", 7), 1), Some(at("a", 1)));
    }

    #[test]
    fn the_list_keeps_the_newest_jumps_and_none_into_a_closed_file() {
        let mut j = Jumps::default();
        for i in 0..CAPACITY + 5 {
            j.push(at("a", i));
        }
        j.push(at("b", 0));
        j.remove("b");
        let mut seen = vec![];
        let mut here = at("a", 999);
        while let Some(to) = j.back(here, 1) {
            seen.push(to.sel.head);
            here = to;
        }
        assert_eq!(seen.len(), CAPACITY - 1);
        assert_eq!(seen.last(), Some(&6));
    }

    #[test]
    fn edits_move_the_jumps_into_their_file_and_merge_the_ones_they_bring_together() {
        let mut j = Jumps::default();
        j.push(at("a", 2));
        j.push(at("a", 10));
        j.push(at("a", 12));
        j.push(at("b", 10));
        let changes = [
            Change {
                from: 0,
                to: 0,
                len: 3,
            },
            Change {
                from: 9,
                to: 16,
                len: 0,
            },
        ];
        j.map("a", &changes);
        let mut seen = vec![];
        let mut here = at("c", 0);
        while let Some(to) = j.back(here, 1) {
            seen.push((to.name.clone(), to.sel.head));
            here = to;
        }
        let want = [("b", 10), ("a", 9), ("a", 5)];
        assert_eq!(seen, want.map(|(n, h)| (n.to_string(), h)));
    }

    use super::super::scroll::tests::{editor, press};

    #[test]
    fn bracket_syntax_motions_save_the_cursor_but_paragraphs_dont() {
        let dir = tempfile::tempdir().unwrap();
        let text = "fn a() {}\n\nfn b() {}\n\nfn c() {}\n";
        std::fs::write(dir.path().join("a.rs"), text).unwrap();
        let mut e = Editor::new(dir.path());
        e.files = false;
        e.open("a.rs", 1).unwrap();
        assert_eq!(press(&mut e, "]p").1, 1);
        assert_eq!(press(&mut e, "<C-o>").1, 1);
        assert_eq!(press(&mut e, "]f]f").1, 4);
        assert_eq!(press(&mut e, "<C-o>").1, 2);
        assert_eq!(press(&mut e, "<C-o>").1, 1);
    }

    #[test]
    fn ctrl_o_goes_back_to_the_same_text_after_lines_go_in_above_it_and_undo() {
        let (_dir, mut e) = editor(100);
        press(&mut e, "50gggg");
        press(&mut e, "Oa<ret>b<ret>c<esc>");
        assert_eq!(press(&mut e, "<C-o>").1, 52);
        let b = e.current().unwrap();
        assert_eq!(b.slice(b.sel.head, b.sel.head + 3), "x49");
        press(&mut e, "gg<C-z>");
        assert_eq!(press(&mut e, "<C-o>").1, 49);
    }

    #[test]
    fn gg_and_ge_save_the_cursor_for_ctrl_o_and_tab_to_go_back_and_forth() {
        let (_dir, mut e) = editor(100);
        press(&mut e, "5jge");
        assert_eq!(press(&mut e, "<C-o>"), (0, 5));
        assert_eq!(press(&mut e, "<tab>"), (90, 99));
        assert_eq!(press(&mut e, "<C-o>gg<C-o>"), (0, 5));
        assert_eq!(press(&mut e, "<C-i>").1, 0);
    }

    #[test]
    fn ctrl_o_goes_back_to_the_file_jumped_from() {
        let (_dir, mut e) = editor(10);
        let b = e.root.join("b.txt");
        press(&mut e, &format!("3j:open {}<ret>", b.display()));
        assert_eq!(e.current().unwrap().name, "b.txt");
        assert_eq!(press(&mut e, "<C-o>").1, 3);
        assert_eq!(e.current().unwrap().name, "a.txt");
        press(&mut e, "<C-i>");
        assert_eq!(e.current().unwrap().name, "b.txt");
    }

    #[test]
    fn jumps_into_a_file_saved_under_another_name_follow_it() {
        let (_dir, mut e) = editor(10);
        let c = e.root.join("c.txt");
        press(&mut e, &format!("3jgg:w {}<ret>", c.display()));
        assert_eq!(press(&mut e, "<C-o>").1, 3);
        assert_eq!(e.current().unwrap().path, c);
        assert_eq!(e.open.len(), 1);
    }

    #[test]
    fn a_search_saves_the_cursor_and_centers_a_match_out_of_view() {
        let (_dir, mut e) = editor(100);
        assert_eq!(press(&mut e, "/x80<ret>"), (71, 80));
        assert_eq!(press(&mut e, "/x83<ret>"), (71, 83));
        assert_eq!(press(&mut e, "<C-o><C-o>"), (0, 0));
    }

    #[test]
    fn ctrl_s_saves_the_selection_and_ctrl_o_is_the_texts_only_outside_insert_mode() {
        let (_dir, mut e) = editor(10);
        press(&mut e, "2j<C-s>4j");
        assert_eq!(press(&mut e, "<C-o>").1, 2);
        assert!(e.takes_jumps());
        press(&mut e, "i");
        assert!(!e.takes_jumps());
    }
}
