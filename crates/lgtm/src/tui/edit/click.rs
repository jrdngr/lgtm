//! The mouse over the text: a click puts the cursor there, a double click selects the word
//! and a drag selects, in any mode, scrolling at the text's top and bottom rows.

use std::time::Instant;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

use super::Editor;
use crate::edit::buffer::Sel;
use crate::edit::keys::Mode;
use crate::edit::wrap::char_at;
use crate::edit::{motion, objects};
use crate::tui::picker::DOUBLE_CLICK;

/// A screen row of text as last drawn: its line, and the column shown at `x`.
pub(super) struct TextRow {
    pub y: u16,
    pub x: u16,
    pub line: usize,
    pub col: usize,
}

impl Editor {
    /// The char drawn at a screen cell: the nearest row's, left of the text is its start.
    fn char_at_cell(&self, x: u16, y: u16) -> Option<usize> {
        let row = self
            .rows
            .iter()
            .rev()
            .find(|r| r.y <= y)
            .or(self.rows.first())?;
        let b = &self.open.get(self.cur)?.buf;
        let col = row.col + x.saturating_sub(row.x) as usize;
        Some(char_at(b, row.line, col))
    }

    /// On the text's top or bottom row, the char a row past `at`, which the view scrolls to
    /// show; elsewhere `at`.
    fn past_edge(&mut self, at: usize, y: u16) -> usize {
        let by = match (self.rows.first(), self.rows.last()) {
            (Some(top), _) if y <= top.y => -1,
            (_, Some(bottom)) if y >= bottom.y => 1,
            _ => return at,
        };
        let open = &mut self.open[self.cur];
        open.derive();
        let hidden = open.folds.hidden();
        let b = &open.buf;
        let to = match self.wrap.then_some(self.text_width) {
            Some(width) => motion::vertical_wrapped(b, at, by, None, &hidden, width),
            None => motion::vertical_folded(b, at, by, None, &hidden),
        };
        to.0
    }

    /// Selects the word at `at`, as `miw` does.
    fn select_word(&mut self, at: usize) {
        if self.keys.mode == Mode::Insert {
            self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        }
        self.drag_from = None;
        let b = &mut self.open[self.cur].buf;
        b.sel = Sel::point(at);
        if let Some((from, to)) = objects::object(b, 'w', false, 1) {
            b.sel = Sel::new(from, to);
        }
        b.column = None;
    }

    /// Clicks and drags over the text. With `extend`, a click stretches the selection to it.
    pub(super) fn text_mouse(&mut self, kind: MouseEventKind, x: u16, y: u16, extend: bool) {
        let Some(at) = self.char_at_cell(x, y) else {
            return;
        };
        match kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.in_sidebar = false;
                if extend && self.keys.mode == Mode::Insert {
                    self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
                }
                let now = Instant::now();
                let double = !extend
                    && self
                        .clicked
                        .is_some_and(|(was, when)| was == at && now - when < DOUBLE_CLICK);
                self.clicked = (!double).then_some((at, now));
                if double {
                    return self.select_word(at);
                }
                let b = &mut self.open[self.cur].buf;
                let from = if extend { b.sel.anchor } else { at };
                if !extend {
                    b.extra.clear();
                }
                self.drag_from = Some(from);
                b.sel = Sel::new(from, at);
                b.column = None;
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(from) = self.drag_from else {
                    return;
                };
                let at = self.past_edge(at, y);
                if from == at {
                    return;
                }
                if self.keys.mode == Mode::Insert {
                    self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
                }
                let b = &mut self.open[self.cur].buf;
                b.sel = Sel::new(from, at);
                b.column = None;
                b.clamp();
            }
            MouseEventKind::Up(MouseButton::Left) => self.drag_from = None,
            _ => {}
        }
    }
}

impl Editor {
    /// A click in the sidebar opens a file or a folder, and the wheel scrolls it. Over the
    /// text the wheel scrolls the view three lines a notch, the cursor moving only to stay in
    /// its margin, unless there's a selection to keep. Without word wrap, a sideways or
    /// Shift-wheel scrolls three columns a notch, the cursor staying put. A click or a drag
    /// moves the cursor or selects, and a Shift- or Alt-click stretches the selection.
    pub fn mouse(&mut self, ev: ratatui::crossterm::event::MouseEvent) {
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};
        if self.finder.is_some() {
            return;
        }
        if matches!(
            ev.kind,
            MouseEventKind::Down(_)
                | MouseEventKind::ScrollDown
                | MouseEventKind::ScrollUp
                | MouseEventKind::ScrollLeft
                | MouseEventKind::ScrollRight
        ) {
            self.close_menu();
        }
        if !self.sidebar.contains(ev.column, ev.row)
            && let Some(p) = self.open.get_mut(self.cur).and_then(|o| o.preview.as_mut())
        {
            match ev.kind {
                MouseEventKind::ScrollDown => p.scroll(3),
                MouseEventKind::ScrollUp => p.scroll(-3),
                MouseEventKind::Down(MouseButton::Left)
                    if let Some(url) = p.link_at(ev.column, ev.row) =>
                {
                    open_link(url);
                }
                kind => p.mouse(kind, ev.column, ev.row, extends(ev.modifiers)),
            }
            return;
        }
        if !self.sidebar.contains(ev.column, ev.row) || self.drag_from.is_some() {
            if let Some(by) = crate::tui::wheel::sideways(ev) {
                return self.scroll_side(by);
            }
            let by = match ev.kind {
                MouseEventKind::ScrollDown => 3,
                MouseEventKind::ScrollUp => -3,
                kind => {
                    let extend = extends(ev.modifiers);
                    return self.text_mouse(kind, ev.column, ev.row, extend);
                }
            };
            // A selection stays put while the view moves over the text.
            let keep = self.keys.mode == Mode::Select
                || self.drag_from.is_some()
                || self
                    .open
                    .get(self.cur)
                    .is_some_and(|o| o.buf.sel.anchor != o.buf.sel.head);
            self.scroll_by(by, keep);
            if keep && let Some(o) = self.open.get_mut(self.cur) {
                o.loose = true;
            }
            return;
        }
        match ev.kind {
            MouseEventKind::ScrollDown => self.sidebar.scroll(3),
            MouseEventKind::ScrollUp => self.sidebar.scroll(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                if let crate::tui::files::Outcome::Open(path) = self.sidebar.click(ev.row) {
                    self.in_sidebar = false;
                    if let Err(e) = self.open(&path, 0) {
                        self.notice = Some(format!("couldn't open {path}: {e}"));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether a click with `mods` stretches the selection: Shift, or Alt where the terminal keeps
/// Shift-clicks for its own selection.
fn extends(mods: ratatui::crossterm::event::KeyModifiers) -> bool {
    use ratatui::crossterm::event::KeyModifiers;
    mods.intersects(KeyModifiers::ALT | KeyModifiers::SHIFT)
}

/// Opens a link from a preview: a web address in the browser, else a path from the
/// workspace in whatever opens it.
fn open_link(url: &str) {
    let _ = std::process::Command::new("open")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
