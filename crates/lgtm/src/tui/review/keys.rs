//! The review's keys and mouse.

use lgtm_core::store::Store;
use lgtm_tui_kit::mode::Mode;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Position;

use super::rows::{self, Line};
use super::{LIST_MIN, MODES, Outcome, Review, draw, list, tree};
use crate::edit::keymap::Pick;
use crate::tui::width;

impl Review {
    pub fn key(&mut self, key: KeyEvent, store: Option<&mut Store>) -> Outcome {
        let out = self.handle_key(key, store);
        self.let_go();
        out
    }

    pub(super) fn handle_key(&mut self, key: KeyEvent, mut store: Option<&mut Store>) -> Outcome {
        let half = (self.height / 2).max(1) as isize;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        self.notice = None;
        self.pinned = false;
        self.snap = None;
        if self.cmd.is_some() || self.confirm.is_some() {
            return self.command_key(key, store);
        }
        if self.typing() {
            self.input_key(key, store.as_deref());
            return Outcome::None;
        }
        if let Some(p) = self.prefix.take() {
            self.prefix_key(p, key);
            return Outcome::None;
        }
        if std::mem::take(&mut self.mode_menu) {
            let KeyCode::Char(c) = key.code else {
                return Outcome::None;
            };
            return match Mode::pick(c, MODES) {
                Some(Mode::Editor) => Outcome::Editor(self.edit_target()),
                Some(Mode::Issues) => Outcome::Issues,
                Some(Mode::Review) | None => Outcome::None,
            };
        }
        if std::mem::take(&mut self.space) {
            return match key.code {
                KeyCode::Char('o') => Outcome::Pick(Pick::Files),
                KeyCode::Char('b') => {
                    self.show_list = !self.show_list;
                    self.set_in_list(false);
                    Outcome::None
                }
                KeyCode::Char('/') => Outcome::Pick(Pick::Grep),
                KeyCode::Char('j') => Outcome::Revisions,
                KeyCode::Char('n') => Outcome::Notes,
                KeyCode::Char('a') => self.send_to_agent(),
                KeyCode::Char('A') => self.send_comments(),
                KeyCode::Char('f') => {
                    self.show_list = true;
                    self.set_in_list(true);
                    Outcome::None
                }
                KeyCode::Char('r') => {
                    self.toggle_group();
                    Outcome::None
                }
                KeyCode::Char('m') => {
                    self.mode_menu = true;
                    Outcome::None
                }
                KeyCode::Char('w') => {
                    self.wrap = !self.wrap;
                    self.left = 0;
                    self.relayout();
                    Outcome::None
                }
                _ => Outcome::None,
            };
        }
        if key.code == KeyCode::Char(' ') && !ctrl && !self.select_waiting() {
            self.space = true;
            return Outcome::None;
        }
        if let Some(s) = &self.selecting {
            // After a yank the selection stays in view until the next key, which acts as if
            // nothing were selected, but for another yank.
            let yanked = s.keys.mode != crate::edit::keys::Mode::Select;
            if !yanked || key.code == KeyCode::Char('y') {
                return self.select_key(key);
            }
            self.selecting = None;
        }
        // ⌘ keys never run the plain keys they share a letter with.
        if key.modifiers.contains(KeyModifiers::SUPER) {
            return Outcome::None;
        }
        if let KeyCode::Char(c) = key.code
            && !ctrl
            && !alt
            && Self::is_prefix(c)
        {
            self.prefix = Some(c);
            return Outcome::None;
        }
        if let Some(step) = crate::tui::side::files_step(&mut self.divider, &key) {
            if let Some(step) = step.filter(|_| self.list_area.width > 0) {
                self.list_width = Some(width::moved(self.list_area.width, step, LIST_MIN));
            }
            return Outcome::None;
        }
        let grows = alt && matches!(key.code, KeyCode::Char('o' | 'i'));
        if !grows
            && !matches!(
                key.code,
                KeyCode::Char('J' | 'K' | 'c' | 'e' | 'E' | 'x' | 'y')
            )
        {
            self.anchor = None;
        }
        if !grows && !matches!(key.code, KeyCode::Char('c' | 'e' | 'E' | 'y')) {
            self.grown.clear();
        }
        if let KeyCode::Char(c) = key.code
            && !ctrl
            && !self.in_list
            && self.mark_key(c, store.as_deref_mut())
        {
            return Outcome::None;
        }
        match key.code {
            KeyCode::Char(':') => self.start_command(),
            KeyCode::Tab => self.set_in_list(!self.in_list),
            KeyCode::Enter if self.in_list && self.list_pick.is_some() => {
                match self.list_pick.clone() {
                    Some(list::Pick::Dir(dir, files)) => self.toggle_dir(&dir, &files),
                    Some(list::Pick::Reviewed(agent)) => self.toggle_reviewed_open(agent),
                    None => {}
                }
            }
            KeyCode::Esc | KeyCode::Enter if self.in_list => self.set_in_list(false),
            KeyCode::Char('j') | KeyCode::Down if self.in_list => self.list_step(1),
            KeyCode::Char('k') | KeyCode::Up if self.in_list => self.list_step(-1),
            KeyCode::Char('z') if ctrl => self.undo(store),
            KeyCode::Char('r') if ctrl => self.redo(store),
            KeyCode::Char(c @ ('r' | 'f')) if self.in_list => self.list_mark(c, store),
            KeyCode::Char('o') if alt && !self.in_list => self.grow(),
            KeyCode::Char('i') if alt && !self.in_list => self.shrink(),
            KeyCode::Char('e') if !self.in_list => self.grow(),
            KeyCode::Char('E') if !self.in_list => self.shrink(),
            KeyCode::Char('x') if !self.in_list => self.select_line(),
            KeyCode::Char('J') if !self.in_list => self.extend(1),
            KeyCode::Char('K') if !self.in_list => self.extend(-1),
            KeyCode::Char('y') if !self.in_list => return self.yank_lines(),
            KeyCode::Char('j') | KeyCode::Down => self.by(1),
            KeyCode::Char('k') | KeyCode::Up => self.by(-1),
            KeyCode::Char('d') if ctrl => self.by(half),
            KeyCode::Char('u') if ctrl => self.by(-half),
            KeyCode::PageDown => self.by(self.height.max(1) as isize),
            KeyCode::PageUp => self.by(-(self.height.max(1) as isize)),
            KeyCode::Home => self.cursor = 0,
            KeyCode::Char('G') | KeyCode::End => self.by(isize::MAX / 2),
            KeyCode::Char('n') => self.jump_file(true),
            KeyCode::Char('N') => self.jump_file(false),
            KeyCode::Char('m') => self.jump_item(true),
            KeyCode::Char('M') => self.jump_item(false),
            KeyCode::Char('h') | KeyCode::Left => self.scroll_side(-4),
            KeyCode::Char('l') | KeyCode::Right => self.scroll_side(4),
            KeyCode::Char('v') if !self.in_list => self.start_select(),
            KeyCode::Char('/') if !self.in_list => self.start_search(""),
            KeyCode::Enter => match self.current() {
                Some(Line::File(f)) => self.toggle_file(f),
                Some(Line::Note {
                    key: rows::NoteKey::Comment(n),
                    ..
                }) => self.edit_comment(n),
                _ => {}
            },
            KeyCode::Char('c') if !ctrl => self.start_comment(store.as_deref()),
            KeyCode::Char('C') => self.toggle_resolved(store.as_deref()),
            KeyCode::Char('d') if !ctrl => self.delete_comment(store.as_deref()),
            KeyCode::Char('p') => return Outcome::Pull,
            KeyCode::Char('P') => self.toggle_pr(),
            KeyCode::Char('t') => {
                self.split = !self.split;
                self.relayout();
            }
            _ => {}
        }
        Outcome::None
    }

    /// A click on a file in the list goes to it, a click on a file header's checkbox checks
    /// the file, a click elsewhere on the header folds or unfolds it, a click elsewhere in the
    /// diff moves the cursor there, or while selecting text, on code, moves the selection's
    /// cursor there. A drag selects lines, and the wheel scrolls, sideways too without word wrap.
    pub fn mouse(&mut self, ev: MouseEvent, store: Option<&mut Store>) {
        let at = Position::new(ev.column, ev.row);
        self.pinned = true;
        self.snap = None;
        if ev.kind == MouseEventKind::Down(MouseButton::Left)
            && self.diff_area.contains(at)
            && self.click_select(at)
        {
            self.let_go();
            return;
        }
        if matches!(ev.kind, MouseEventKind::Down(_)) {
            self.anchor = None;
            self.grown.clear();
            self.selecting = None;
        }
        if !self.list_area.contains(at)
            && let Some(by) = crate::tui::wheel::sideways(ev)
        {
            return self.scroll_side(by);
        }
        match ev.kind {
            MouseEventKind::ScrollDown if self.list_area.contains(at) => self.list_top += 3,
            MouseEventKind::ScrollUp if self.list_area.contains(at) => {
                self.list_top = self.list_top.saturating_sub(3)
            }
            MouseEventKind::ScrollDown => self.scroll(3),
            MouseEventKind::ScrollUp => self.scroll(-3),
            MouseEventKind::Down(MouseButton::Left) if self.list_area.contains(at) => {
                if let Some(entry) = self.list_entry_at(ev.row) {
                    self.in_list = !matches!(entry, tree::Entry::File { .. });
                    self.pick_entry(&entry);
                    match &entry {
                        tree::Entry::Reviewed { agent, .. } => self.toggle_reviewed_open(*agent),
                        tree::Entry::Dir { path, files, .. } => self.toggle_dir(path, files),
                        tree::Entry::File { .. } => {}
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Left) if self.diff_area.contains(at) => {
                let i = self.top + (ev.row - self.diff_area.y) as usize;
                let line = match self.sticky {
                    Some(f) if ev.row == self.diff_area.y => Some(&Line::File(f)),
                    _ => self.lines.get(i),
                };
                let on_check = draw::CHECK_X.contains(&(ev.column - self.diff_area.x));
                match line {
                    Some(&Line::File(f)) if on_check => self.click_check(f, store),
                    Some(&Line::File(f)) => self.toggle_file(f),
                    Some(Line::Gap(_)) => {}
                    Some(&Line::Note {
                        key: rows::NoteKey::Input,
                        part,
                        ..
                    }) if part > 0 => {
                        let col = ev.column.saturating_sub(self.diff_area.x + 4);
                        self.click_input(part - 1, col as usize);
                    }
                    Some(&l) => {
                        self.cursor = i;
                        self.anchor = Some(l);
                    }
                    None => {}
                }
                self.set_in_list(false);
            }
            // Dragging selects lines, scrolling at the diff's edges.
            MouseEventKind::Drag(MouseButton::Left) if self.anchor.is_some() => {
                let area = self.diff_area;
                if ev.row < area.y + 1 {
                    self.scroll(-1);
                } else if ev.row >= area.bottom().saturating_sub(1) {
                    self.scroll(1);
                }
                let row = ev.row.clamp(area.y, area.bottom().saturating_sub(1));
                let i = self.top + (row - area.y) as usize;
                self.cursor = i.min(self.lines.len().saturating_sub(1));
            }
            // A click without a drag selects nothing.
            MouseEventKind::Up(MouseButton::Left) if self.anchor == self.current() => {
                self.anchor = None;
            }
            _ => {}
        }
        self.let_go();
    }
}
