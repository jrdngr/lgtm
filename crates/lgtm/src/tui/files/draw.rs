//! Drawing the file tree.

use ratatui::layout::Rect;
use ratatui::style::Color;

use super::{FileTree, Row};
use crate::tui::decor::{Decor, Decorations};
use crate::tui::flagged::Flagged;
use crate::tui::heat;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, ACCENT, BG, FAINT, FG, HAIR, MUTED, SEL};

impl FileTree {
    /// Draws the rows into `area`. `focused` paints the cursor's row, and `marked` puts ●
    /// after the files it holds.
    pub fn draw(
        &mut self,
        c: &mut Canvas,
        area: Rect,
        focused: bool,
        marked: &dyn Fn(&str) -> bool,
    ) {
        let height = area.height as usize;
        self.area = area;
        if self.drawn_sel != Some(self.sel) {
            self.drawn_sel = Some(self.sel);
            if self.sel < self.top {
                self.top = self.sel;
            } else if height > 0 && self.sel >= self.top + height {
                self.top = self.sel + 1 - height;
            }
        }
        self.top = self.top.min(self.rows.len().saturating_sub(height));
        let mut sub = Canvas::new(&mut *c.buf, area);
        for (n, row) in self.rows.iter().enumerate().skip(self.top).take(height) {
            let y = area.y + (n - self.top) as u16;
            let bg = match (n == self.sel, focused) {
                (true, true) => SEL,
                (true, false) => HAIR,
                _ => BG,
            };
            let (level, decor) = match row {
                // An open folder shows its files' heat on their own rows.
                Row::Dir { path, open, .. } => {
                    let level = if *open { 0.0 } else { self.heat.dir(path) };
                    (level, self.decor.dir(path))
                }
                Row::File { path, .. } => (self.heat.file(path), self.decor.file(path)),
            };
            let tint = decor.unwrap_or(Decor::Modified).color();
            let hot = self.heat_on && level > 0.0;
            let bg = if hot { heat::glow(bg, tint, level) } else { bg };
            sub.fill(area.x, y, area.width, bg);
            if hot {
                sub.put(area.x, y, "▎", theme::fg(heat::mix(BG, tint, level)).bg(bg));
            }
            draw_row(
                &mut sub,
                area.x + 1,
                y,
                row,
                bg,
                marked,
                (&self.decor, &self.flagged),
            );
        }
    }
}

fn draw_row(
    c: &mut Canvas,
    x0: u16,
    y: u16,
    row: &Row,
    bg: Color,
    marked: &dyn Fn(&str) -> bool,
    (decor, flagged): (&Decorations, &Flagged),
) {
    match row {
        Row::Dir {
            name,
            path,
            depth,
            open,
            ignored,
        } => {
            let arrow = if *open { "▾ " } else { "▸ " };
            let x = x0 + 2 * *depth as u16;
            let color = match (flagged.dir(path), decor.dir(path)) {
                (Some(f), _) => f,
                (None, Some(d)) => d.color(),
                (None, None) if *ignored => FAINT,
                (None, None) => MUTED,
            };
            c.put(x, y, &format!("{arrow}{name}/"), theme::fg(color).bg(bg));
        }
        Row::File {
            name,
            path,
            depth,
            hits,
            ignored,
        } => {
            let mut x = x0 + 2 * *depth as u16;
            let color = match (flagged.file(path), decor.file(path)) {
                (Some(f), _) => f,
                (None, Some(d)) => d.color(),
                (None, None) if *ignored => MUTED,
                (None, None) => FG,
            };
            for (i, ch) in name.chars().enumerate() {
                let style = if hits.contains(&i) {
                    theme::bold(ACCENT).bg(bg)
                } else {
                    theme::fg(color).bg(bg)
                };
                x = c.put(x, y, &ch.to_string(), style);
            }
            if marked(path) {
                c.put(x + 1, y, "●", theme::fg(FG).bg(bg));
            }
        }
    }
}
