//! Boxes over the text at the cursor: a hover's text, the completion menu, and the code
//! actions.

use lgtm_tui_kit::markdown;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::Editor;
use super::complete::ROWS;
use crate::edit::wrap::column;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, BG, FG, HAIR, MUTED, PANEL, SEL};

/// The widest a hover's box gets, with its border.
const HOVER_WIDTH: u16 = 84;
/// The most lines of a hover that show at once.
const HOVER_ROWS: usize = 16;
/// The widest a completion's name shows.
const LABEL_WIDTH: usize = 40;

impl Editor {
    /// Takes a key while a hover shows: `C-d` and `C-u` scroll it, and any other key closes
    /// it, `Esc` doing nothing else. Returns whether the key was the hover's.
    pub(super) fn hover_key(&mut self, key: &KeyEvent) -> bool {
        let Some(h) = self.hover.as_mut() else {
            return false;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('d') if ctrl => h.top += HOVER_ROWS / 2,
            KeyCode::Char('u') if ctrl => h.top = h.top.saturating_sub(HOVER_ROWS / 2),
            KeyCode::Esc => self.hover = None,
            _ => {
                self.hover = None;
                return false;
            }
        }
        true
    }

    /// Where char `at` of the buffer in view was drawn.
    fn cell_of(&self, at: usize) -> Option<(u16, u16)> {
        let b = &self.open.get(self.cur)?.buf;
        let line = b.line_of(at);
        let col = column(b, at);
        let row = self
            .rows
            .iter()
            .rev()
            .find(|r| r.line == line && r.col <= col)?;
        Some((row.x + (col - row.col) as u16, row.y))
    }

    /// Draws the hover or the completion menu, in the text's area `body`.
    pub(super) fn draw_popups(&mut self, c: &mut Canvas, body: Rect) {
        if let Some(at) = self.actions.as_ref().map(|a| a.at) {
            if let Some(cell) = self.cell_of(at) {
                self.draw_actions(c, body, cell);
            }
        } else if let Some(at) = self.menu.as_ref().map(|m| m.from) {
            if let Some(cell) = self.cell_of(at) {
                self.draw_menu(c, body, cell);
            }
        } else if let Some(at) = self.hover.as_ref().map(|h| h.at)
            && let Some(cell) = self.cell_of(at)
        {
            self.draw_hover(c, body, cell);
        }
    }

    fn draw_hover(&mut self, c: &mut Canvas, body: Rect, (cx, cy): (u16, u16)) {
        let Some(h) = self.hover.as_mut() else {
            return;
        };
        let most = HOVER_WIDTH.min(body.width);
        if most < 12 {
            return;
        }
        // As narrow as its longest line, rules aside.
        let widest = markdown::render(&h.text, (most - 4) as usize)
            .iter()
            .filter(|l| !l.runs.iter().all(|r| r.text.trim_matches('─').is_empty()))
            .map(|l| l.runs.iter().map(|r| r.width()).sum::<usize>())
            .max()
            .unwrap_or(0);
        let w = (widest as u16 + 6).clamp(12, most);
        let lines = markdown::render(&h.text, (w - 4) as usize);
        h.top = h.top.min(lines.len().saturating_sub(HOVER_ROWS));
        let rows = lines.len().min(HOVER_ROWS) as u16;
        let (x, y) = place(body, (cx, cy), w, rows + 2);
        frame(c, x, y, w, rows + 2);
        for (n, line) in lines.iter().skip(h.top).take(rows as usize).enumerate() {
            let ly = y + 1 + n as u16;
            if let Some(fill) = line.fill.filter(|&f| f != BG) {
                c.fill(x + 1, ly, w - 2, fill);
            }
            let mut lx = x + 2;
            for run in &line.runs {
                lx = c.put(lx, ly, &run.text, on_panel(run.style));
            }
        }
    }

    fn draw_menu(&mut self, c: &mut Canvas, body: Rect, (cx, cy): (u16, u16)) {
        let Some(m) = self.menu.as_ref() else {
            return;
        };
        let shown: Vec<usize> = (m.top..m.shown.len()).take(ROWS).collect();
        let label_w = shown
            .iter()
            .map(|&n| m.item(n).label.chars().count())
            .max()
            .unwrap_or(0)
            .min(LABEL_WIDTH);
        let kind_w = shown
            .iter()
            .map(|&n| m.item(n).kind.len())
            .max()
            .unwrap_or(0);
        let w = (label_w + kind_w + 5) as u16;
        let h = shown.len() as u16 + 2;
        let (x, y) = place(body, (cx.saturating_sub(2), cy), w.min(body.width), h);
        frame(c, x, y, w, h);
        for (row, &n) in shown.iter().enumerate() {
            let it = m.item(n);
            let ly = y + 1 + row as u16;
            let bg = if m.sel == Some(n) { SEL } else { PANEL };
            c.fill(x + 1, ly, w - 2, bg);
            let label: String = it.label.chars().take(label_w).collect();
            c.put(x + 2, ly, &label, theme::fg(FG).bg(bg));
            let kx = x + 2 + label_w as u16 + 1;
            c.put(kx, ly, it.kind, theme::fg(kind_color(it.kind)).bg(bg));
        }
    }
}

impl Editor {
    fn draw_actions(&mut self, c: &mut Canvas, body: Rect, (cx, cy): (u16, u16)) {
        let Some(a) = self.actions.as_ref() else {
            return;
        };
        let top = (a.sel + 1).saturating_sub(ROWS);
        let shown: Vec<usize> = (top..a.items.len()).take(ROWS).collect();
        let title_w = shown
            .iter()
            .map(|&n| a.items[n].title.chars().count())
            .max()
            .unwrap_or(0)
            .min(HOVER_WIDTH as usize - 8);
        let w = (title_w as u16 + 7).min(body.width);
        let h = shown.len() as u16 + 2;
        let (x, y) = place(body, (cx, cy), w, h);
        frame(c, x, y, w, h);
        for (row, &n) in shown.iter().enumerate() {
            let ly = y + 1 + row as u16;
            let bg = if a.sel == n { SEL } else { PANEL };
            c.fill(x + 1, ly, w - 2, bg);
            if n < 9 {
                c.put(x + 2, ly, &(n + 1).to_string(), theme::fg(MUTED).bg(bg));
            }
            let title: String = a.items[n].title.chars().take(title_w).collect();
            c.put(x + 4, ly, &title, theme::fg(FG).bg(bg));
        }
    }
}

/// Where a box `w` by `h` goes for the cell `(cx, cy)`: below its row when there's room,
/// else above, kept inside `body`.
fn place(body: Rect, (cx, cy): (u16, u16), w: u16, h: u16) -> (u16, u16) {
    let x = cx.min(body.right().saturating_sub(w)).max(body.x);
    let y = if cy + 1 + h <= body.bottom() || cy.saturating_sub(body.y) < h {
        (cy + 1).min(body.bottom().saturating_sub(h))
    } else {
        cy - h
    };
    (x, y.max(body.y))
}

/// A box with a rounded border on the panel color.
fn frame(c: &mut Canvas, x: u16, y: u16, w: u16, h: u16) {
    let border = theme::fg(HAIR).bg(PANEL);
    for row in y..y + h {
        c.fill(x, row, w, PANEL);
        c.put(x, row, "│", border);
        c.put(x + w - 1, row, "│", border);
    }
    let rule = "─".repeat(w.saturating_sub(2) as usize);
    c.put(x, y, &format!("╭{rule}╮"), border);
    c.put(x, y + h - 1, &format!("╰{rule}╯"), border);
}

/// A rendered run's style on the panel instead of the page.
fn on_panel(style: Style) -> Style {
    match style.bg {
        None | Some(BG) => style.bg(PANEL),
        Some(_) => style,
    }
}

/// A completion kind's color: the color its kind of name has in code.
fn kind_color(kind: &str) -> Color {
    let name = match kind {
        "fn" | "method" | "new" => "function",
        "struct" | "class" | "enum" | "trait" | "type" | "interface" => "type",
        "field" | "property" => "property",
        "keyword" => "keyword",
        "module" | "file" | "folder" => "module",
        "const" | "value" | "variant" => "constant",
        "snippet" => "string",
        _ => "variable",
    };
    theme::syntax(name)
}
