//! Boxes over the text at the cursor: a hover's text, the completion menu with the picked
//! item's docs, and the code actions.

use lgtm_tui_kit::cols;
use lgtm_tui_kit::markdown::{self, Line};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::Editor;
use super::complete::ROWS;
use crate::edit::wrap::column;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, BG, FG, HAIR, MUTED, PANEL, SEL};

/// The widest a hover's box gets, with its border.
pub(super) const HOVER_WIDTH: u16 = 84;
/// The most lines of a hover that show at once.
pub(super) const HOVER_ROWS: usize = 16;
/// The narrowest room beside the completion menu its docs go in.
const DOCS_BESIDE: u16 = 30;
/// The most lines of docs that show above or below the menu.
const DOCS_ROWS: u16 = 15;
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
    pub(super) fn cell_of(&self, at: usize) -> Option<(u16, u16)> {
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

    /// Draws the hover or the completion menu, and signature help, in the text's area `body`.
    pub(super) fn draw_popups(&mut self, c: &mut Canvas, body: Rect) {
        self.drop_stale_menu();
        if let Some(at) = self.actions.as_ref().map(|a| a.at) {
            if let Some(cell) = self.cell_of(at) {
                self.draw_actions(c, body, cell);
            }
            return;
        }
        let mut menu = None;
        if let Some(at) = self.menu.as_ref().map(|m| m.from) {
            if let Some(cell) = self.cell_of(at) {
                menu = self.draw_menu(c, body, cell);
            }
        } else if let Some(at) = self.hover.as_ref().map(|h| h.at)
            && let Some(cell) = self.cell_of(at)
        {
            self.draw_hover(c, body, cell);
        }
        self.draw_signature(c, body, menu);
        if let Some(m) = menu {
            self.draw_docs(c, body, m);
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
        let (w, lines) = fit(&h.text, most);
        h.top = h.top.min(lines.len().saturating_sub(HOVER_ROWS));
        let rows = lines.len().min(HOVER_ROWS) as u16;
        let (x, y) = place(body, (cx, cy), w, rows + 2);
        draw_lines(c, Rect::new(x, y, w, rows + 2), &lines, h.top);
    }

    /// The picked completion's detail and docs: beside the menu at `m` when there's room,
    /// else above or below it and the cursor, wherever there's more room.
    fn draw_docs(&mut self, c: &mut Canvas, body: Rect, m: Rect) {
        let Some((_, it)) = self.menu.as_ref().and_then(|m| m.picked()) else {
            return;
        };
        let lang = self
            .current()
            .and_then(|b| b.path.extension())
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        let text = match (&it.detail, &it.docs) {
            (Some(d), Some(docs)) => format!("```{lang}\n{d}\n```\n{docs}"),
            (Some(d), None) => format!("```{lang}\n{d}\n```"),
            (None, Some(docs)) => docs.clone(),
            (None, None) => return,
        };
        let beside = body.right().saturating_sub(m.right());
        let (x, top, most_w, most_h) = if beside > DOCS_BESIDE {
            (m.right(), m.y, beside, body.bottom() - m.y)
        } else {
            let Some(cy) = self
                .current()
                .and_then(|b| self.cell_of(b.sel.head))
                .map(|c| c.1)
            else {
                return;
            };
            let above = cy.min(m.y).saturating_sub(body.y);
            let below = body
                .bottom()
                .saturating_sub(cy.max(m.bottom().saturating_sub(1)) + 1);
            let h = above.max(below).min(DOCS_ROWS);
            if h < 3 {
                return;
            }
            let y = if below >= above {
                body.bottom() - below
            } else {
                cy.min(m.y) - h
            };
            (body.x, y, body.width, h)
        };
        if most_w < 12 {
            return;
        }
        let (w, lines) = fit(&text, most_w.min(HOVER_WIDTH));
        let h = (lines.len() as u16 + 2).min(most_h);
        if h < 3 {
            return;
        }
        draw_lines(c, Rect::new(x, top, w, h), &lines, 0);
    }

    /// Draws the completion menu under the cell `(cx, cy)`, or over it, and returns where.
    fn draw_menu(&mut self, c: &mut Canvas, body: Rect, (cx, cy): (u16, u16)) -> Option<Rect> {
        let m = self.menu.as_ref()?;
        let shown: Vec<usize> = (m.top..m.shown.len()).take(ROWS).collect();
        let label_w = shown
            .iter()
            .map(|&n| cols::text(&m.item(n).label))
            .max()
            .unwrap_or(0)
            .min(LABEL_WIDTH);
        let kind_w = shown
            .iter()
            .map(|&n| m.item(n).kind.len())
            .max()
            .unwrap_or(0);
        let w = (label_w + kind_w + 5) as u16;
        let w = w.min(body.width);
        let h = shown.len() as u16 + 2;
        let (x, y) = place(body, (cx.saturating_sub(2), cy), w, h);
        frame(c, x, y, w, h);
        for (row, &n) in shown.iter().enumerate() {
            let it = m.item(n);
            let ly = y + 1 + row as u16;
            let bg = if m.sel == Some(n) { SEL } else { PANEL };
            c.fill(x + 1, ly, w - 2, bg);
            let label: String = cols::fit(&it.label, label_w).to_string();
            c.put(x + 2, ly, &label, theme::fg(FG).bg(bg));
            let kx = x + 2 + label_w as u16 + 1;
            c.put(kx, ly, it.kind, theme::fg(kind_color(it.kind)).bg(bg));
        }
        Some(Rect::new(x, y, w, h))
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
            .map(|&n| cols::text(&a.items[n].title))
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
            let title: String = cols::fit(&a.items[n].title, title_w).to_string();
            c.put(x + 4, ly, &title, theme::fg(FG).bg(bg));
        }
    }
}

/// Where a box `w` by `h` goes for the cell `(cx, cy)`: below its row when there's room,
/// else above, kept inside `body`.
pub(super) fn place(body: Rect, (cx, cy): (u16, u16), w: u16, h: u16) -> (u16, u16) {
    let x = cx.min(body.right().saturating_sub(w)).max(body.x);
    let y = if cy + 1 + h <= body.bottom() || cy.saturating_sub(body.y) < h {
        (cy + 1).min(body.bottom().saturating_sub(h))
    } else {
        cy - h
    };
    (x, y.max(body.y))
}

/// A box with a rounded border on the panel color.
pub(super) fn frame(c: &mut Canvas, x: u16, y: u16, w: u16, h: u16) {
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

/// `text` as markdown laid out for a box at most `most` wide, as narrow as its longest line,
/// rules aside: the box's width and the lines.
pub(super) fn fit(text: &str, most: u16) -> (u16, Vec<Line>) {
    let widest = markdown::render(text, most.saturating_sub(4) as usize)
        .iter()
        .filter(|l| {
            !l.runs
                .iter()
                .all(|r| r.text.trim_matches(['─', '━']).is_empty())
        })
        .map(|l| l.runs.iter().map(|r| r.width()).sum::<usize>())
        .max()
        .unwrap_or(0);
    let w = (widest as u16 + 6).clamp(12, most);
    (w, markdown::render(text, (w - 4) as usize))
}

/// A box at `r` with `lines` in it from line `top`.
pub(super) fn draw_lines(c: &mut Canvas, r: Rect, lines: &[Line], top: usize) {
    frame(c, r.x, r.y, r.width, r.height);
    let rows = r.height.saturating_sub(2) as usize;
    for (n, line) in lines.iter().skip(top).take(rows).enumerate() {
        let ly = r.y + 1 + n as u16;
        if let Some(fill) = line.fill.filter(|&f| f != BG) {
            c.fill(r.x + 1, ly, r.width - 2, fill);
        }
        let mut lx = r.x + 2;
        for run in &line.runs {
            lx = c.put(lx, ly, &run.text, on_panel(run.style));
        }
    }
}

/// A rendered run's style on the panel instead of the page.
pub(super) fn on_panel(style: Style) -> Style {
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
