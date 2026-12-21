//! Drawing the list, and the picked file beside it.

use lgtm_tui_kit::{cols, keybar};
use ratatui::layout::Rect;

use super::{Finder, Item, name_of};
use crate::edit::keymap::Pick;
use crate::tui::edit::peek::Opened;
use crate::tui::edit::popup;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, ACCENT, FG, MUTED, PANEL, RED, SEL};

/// The screen is wider than this for the file to show beside the list.
const PEEK_WIDTH: u16 = 72;

impl Finder {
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
        let Some(it) = self.item(self.sel) else {
            return;
        };
        let opened = open.iter().find(|o| o.name == it.path);
        let line = it.line.map(|l| l.saturating_sub(1) as usize);
        let side = Rect::new(x0 + list.width, y0, w - list.width, h);
        self.peek.draw(c, side, &self.root, &it.path, line, opened);
    }

    /// The list's box alone, over the middle of `area`.
    fn list_area(&self, area: Rect) -> Rect {
        let share = if !matches!(self.kind, Pick::Files) {
            3
        } else {
            2
        };
        let w = (area.width * share / 5)
            .max(60)
            .min(area.width.saturating_sub(2));
        let rows = (area.height / 2).max(4);
        let h = (rows + 4).min(area.height);
        let x0 = area.x + (area.width - w) / 2;
        let y0 = area.y + (area.height - h) / 2;
        Rect::new(x0, y0, w, h)
    }

    /// Draws the query and the items in a box filling `area`.
    fn draw_list(&mut self, c: &mut Canvas, area: Rect) {
        let (x0, y0, w, h) = (area.x, area.y, area.width, area.height);
        popup::frame(c, x0, y0, w, h);
        let x = c.put(x0 + 2, y0 + 1, "› ", theme::bold(ACCENT).bg(PANEL));
        keybar::typed(c, x, y0 + 1, self.query.text(), self.query.cursor());
        let error = self.search.as_ref().and_then(|s| s.error.clone());
        let len = self.len();
        let count = match self.kind {
            Pick::Files => Some(format!("{len} / {}", self.all.len())),
            Pick::Grep if error.is_some() => error.clone(),
            Pick::Grep if !self.query.is_empty() => Some(len.to_string()),
            Pick::Found | Pick::Symbols | Pick::ProjectSymbols => Some(len.to_string()),
            _ => None,
        };
        if let Some(count) = count {
            let color = if error.is_some() { RED } else { MUTED };
            let cx = (x0 + w - 2).saturating_sub(cols::text(&count) as u16);
            c.put(cx.max(x), y0 + 1, &count, theme::fg(color).bg(PANEL));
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
            .map(|it| match it.symbol {
                Some((_, depth)) => cols::text(&it.text) + depth * 2,
                None => cols::text(name_of(&it.path)) + if it.dirty { 2 } else { 0 },
            })
            .max()
            .unwrap_or(0)
            .clamp(14, 30) as u16;
        for n in self.top..(self.top + height).min(len) {
            let Some(it) = self.item(n) else { break };
            let y = y0 + 2 + (n - self.top) as u16;
            let bg = if n == self.sel { SEL } else { PANEL };
            sub.fill(inner.x, y, inner.width, bg);
            match self.kind {
                Pick::Symbols => draw_symbol(&mut sub, inner.x + 1, y, &it, name_w, bg, false),
                Pick::ProjectSymbols => {
                    draw_symbol(&mut sub, inner.x + 1, y, &it, name_w, bg, true);
                }
                Pick::Grep | Pick::Found => draw_line(&mut sub, inner.x + 1, y, &it, bg),
                _ => draw_file(&mut sub, inner.x + 1, y, &it, name_w, bg),
            }
        }
    }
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

/// A symbol's name, bold and under what it's inside, its kind, and its file with `path`.
fn draw_symbol(
    c: &mut Canvas,
    x0: u16,
    y: u16,
    it: &Item,
    name_w: u16,
    bg: ratatui::style::Color,
    path: bool,
) {
    let (kind, depth) = it.symbol.unwrap_or_default();
    let mut x = x0 + depth as u16 * 2;
    for (i, ch) in it.text.chars().enumerate() {
        let color = if it.hits.contains(&i) { ACCENT } else { FG };
        x = c.put(x, y, &ch.to_string(), theme::bold(color).bg(bg));
    }
    let muted = theme::fg(MUTED).bg(bg);
    let x = c.put(x.max(x0 + name_w) + 2, y, &format!("{kind:<8}"), muted);
    if path {
        c.put(x + 1, y, &it.path, muted);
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
