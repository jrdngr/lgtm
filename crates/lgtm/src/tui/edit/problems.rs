//! Problems a language server found, drawn over the text: the line number in the worst
//! one's color, a tint under each, and the cursor's line's message after its end.

use std::collections::HashMap;

use lgtm_lsp::Severity;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::Editor;
use super::code::color;
use crate::edit::wrap::column;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, ACCENT_ROW, AMBER_ROW, BG, RED_ROW};

/// The most chars of one problem tinted.
const MAX_TINT: usize = 2000;

fn tint(s: Severity) -> Color {
    match s {
        Severity::Error => RED_ROW,
        Severity::Warning => AMBER_ROW,
        Severity::Info | Severity::Hint => ACCENT_ROW,
    }
}

impl Editor {
    /// Draws the problems of the buffer in view, after its text, in the text's area `body`
    /// with the line numbers `num_w` wide from `num_x`.
    pub(super) fn draw_problems(&self, c: &mut Canvas, body: Rect, num_x: u16, num_w: u16) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let problems = o.problems(&self.servers.lsp);
        if problems.is_empty() {
            return;
        }
        let b = &o.buf;
        // Each line's rows as drawn, top down.
        let mut rows: HashMap<usize, Vec<(u16, u16, usize)>> = HashMap::new();
        for r in &self.rows {
            rows.entry(r.line).or_default().push((r.y, r.x, r.col));
        }
        let width = self.text_width;
        let cell = |at: usize| -> Option<(u16, u16)> {
            let col = column(b, at);
            let &(y, x, start) = rows
                .get(&b.line_of(at))?
                .iter()
                .rev()
                .find(|r| r.2 <= col)?;
            (col - start < width).then(|| (x + (col - start) as u16, y))
        };
        let mut numbered = std::collections::HashSet::new();
        for p in &problems {
            let line = b.line_of(p.from);
            // Worst first, so a line's number takes its worst problem's color.
            if numbered.insert(line)
                && let Some(&(y, _, _)) = rows.get(&line).and_then(|r| r.first())
            {
                for x in num_x..num_x + num_w {
                    c.buf[(x, y)].set_fg(color(p.severity));
                }
            }
            for at in (p.from..p.to.min(b.len())).take(MAX_TINT) {
                if b.char(at) == Some('\n') {
                    continue;
                }
                if let Some((x, y)) = cell(at)
                    && c.buf[(x, y)].bg == BG
                {
                    c.buf[(x, y)].set_bg(tint(p.severity));
                }
            }
        }
        if self.keys.mode == crate::edit::keys::Mode::Insert {
            return;
        }
        let Some((line, p)) = self.line_problem() else {
            return;
        };
        let Some((x, y)) = cell(b.line_end(line)) else {
            return;
        };
        let x = x + 2;
        let room = body.right().saturating_sub(x) as usize;
        if room < 8 {
            return;
        }
        let first = p.message.lines().next().unwrap_or_default();
        let text: String = if first.chars().count() > room {
            first.chars().take(room - 1).chain(['…']).collect()
        } else {
            first.to_string()
        };
        c.put(x, y, &text, theme::fg(color(p.severity)).bg(BG));
    }
}
