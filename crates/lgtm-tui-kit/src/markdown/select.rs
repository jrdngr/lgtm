//! Selecting rendered text with the mouse: a drag selects from where it started, scrolling at
//! the top and bottom rows, and an extending click stretches the selection. A click without a
//! drag clears it.

use ratatui::crossterm::event::{MouseButton, MouseEventKind};
use unicode_width::UnicodeWidthChar;

use super::Preview;
use crate::cols;

/// A rendered line and a column in it.
pub type Pos = (usize, usize);

impl Preview {
    /// Scrolls with the wheel and selects with a drag. With `extend`, a click stretches the
    /// selection to it.
    pub fn mouse(&mut self, kind: MouseEventKind, x: u16, y: u16, extend: bool) {
        match kind {
            MouseEventKind::ScrollDown => self.scroll(3),
            MouseEventKind::ScrollUp => self.scroll(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                let at = self.pos(x, y);
                self.sel = match (extend, self.sel, at) {
                    (true, Some((from, _)), Some(to)) => Some((from, to)),
                    _ => at.map(|p| (p, p)),
                };
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some((from, _)) = self.sel else { return };
                let (area, _) = self.drawn;
                if area.is_empty() {
                    return;
                }
                if y <= area.y {
                    self.scroll(-1);
                } else if y >= area.bottom() - 1 {
                    self.scroll(1);
                }
                let x = x.clamp(area.x, area.right() - 1);
                let y = y.clamp(area.y, area.bottom() - 1);
                if let Some(to) = self.pos(x, y) {
                    self.sel = Some((from, to));
                }
            }
            MouseEventKind::Up(MouseButton::Left) if self.selection().is_empty() => {
                self.sel = None;
            }
            _ => {}
        }
    }

    /// The rendered line and column at a screen cell, clamped to the text.
    fn pos(&self, x: u16, y: u16) -> Option<Pos> {
        let (area, x0) = self.drawn;
        if !area.contains((x, y).into()) || self.lines.is_empty() {
            return None;
        }
        let line = (self.top + (y - area.y) as usize).min(self.lines.len() - 1);
        Some((line, x.saturating_sub(x0) as usize))
    }

    /// The selection's start and end in reading order.
    fn ordered(&self) -> Option<(Pos, Pos)> {
        let (a, b) = self.sel?;
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// The columns selected on rendered line `line`, as a start and an end.
    pub(super) fn selected(&self, line: usize) -> Option<(usize, usize)> {
        let ((l0, c0), (l1, c1)) = self.ordered()?;
        if line < l0 || line > l1 || (l0, c0) == (l1, c1) {
            return None;
        }
        let len = cols::text(&self.line_text(line));
        let from = if line == l0 { c0.min(len) } else { 0 };
        let to = if line == l1 { (c1 + 1).min(len) } else { len };
        (from < to).then_some((from, to))
    }

    fn line_text(&self, line: usize) -> String {
        self.lines[line]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    /// The source lines the selection covers, first and last, from 0.
    pub fn selected_src(&self) -> Option<(usize, usize)> {
        let ((l0, _), (l1, _)) = self.ordered()?;
        let shown: Vec<_> = (l0..=l1)
            .filter_map(|l| Some((l, self.selected(l)?)))
            .collect();
        let &(first, (from, _)) = shown.first()?;
        let &(last, (_, to)) = shown.last()?;
        Some((
            self.lines[first].src_at(from),
            self.lines[last].src_at(to - 1),
        ))
    }

    /// The selected text, a line per rendered line, without trailing spaces.
    pub fn selection(&self) -> String {
        let Some(((l0, _), (l1, _))) = self.ordered() else {
            return String::new();
        };
        (l0..=l1)
            .map(|l| {
                let (from, to) = self.selected(l).unwrap_or((0, 0));
                let mut col = 0;
                let mut text = self.line_text(l);
                text.retain(|c| {
                    let start = col;
                    col += c.width().unwrap_or(0);
                    start >= from && start < to
                });
                text.trim_end().to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
