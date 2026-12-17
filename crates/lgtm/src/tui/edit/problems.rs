//! Problems a language server found, drawn over the text: the line number in the worst
//! one's color, a tint under each, the cursor's line's message after its end, and an arrow
//! in the gutter's top or bottom row when errors or warnings are out of view that way.

use std::collections::HashMap;

use lgtm_lsp::Severity;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::Editor;
use super::code::color;
use super::labels::{self, Label};
use crate::edit::wrap::column;
use crate::tui::paint::Canvas;
use crate::tui::review::wrap::wrap;
use crate::tui::theme::{self, ACCENT_ROW, AMBER_ROW, BG, PANEL, RED_ROW};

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
        if let (Some(first), Some(last)) = (self.rows.first(), self.rows.last()) {
            let lines = problems.iter().map(|p| (b.line_of(p.from), p.severity));
            let (above, below) = offscreen(lines, first.line, last.line);
            let marks = [(above, first.y, "▲"), (below, last.y, "▼")];
            for (s, y, arrow) in marks {
                if let Some(s) = s {
                    c.put(body.x, y, arrow, theme::fg(color(s)).bg(BG));
                }
            }
        }
        if self.keys.mode == crate::edit::keys::Mode::Insert {
            return;
        }
        let head = b.sel.head;
        let Some(p) = problems.iter().find(|p| p.from <= head && head < p.to) else {
            return;
        };
        let Some((hx, y)) = cell(head) else {
            return;
        };
        // Hangs from the problem's start when that's on the cursor's row.
        let x = match cell(p.from) {
            Some((x, py)) if py == y => x,
            _ => hx,
        };
        let labels = p
            .rendered
            .as_deref()
            .map(|r| labels::parse(r, &o.real, b))
            .unwrap_or_default();
        // The labels on the cursor's row, as their x and width.
        let placed: Vec<(u16, u16, &Label)> = labels
            .iter()
            .filter_map(|l| {
                let (lx, ly) = cell(l.from)?;
                let end = cell(l.to.saturating_sub(1).max(l.from))?;
                (ly == y && end.1 == y).then(|| (lx, end.0 + 1 - lx, l))
            })
            .collect();
        if placed.iter().any(|l| l.2.main)
            && labels::draw(c, body, y, &placed, &p.message, color(p.severity))
        {
            return;
        }
        draw_message(c, body, x, y, &p.message, color(p.severity));
    }
}

/// The worst error or warning on a line before `first`, and on one after `last`.
fn offscreen(
    lines: impl Iterator<Item = (usize, Severity)>,
    first: usize,
    last: usize,
) -> (Option<Severity>, Option<Severity>) {
    let (mut above, mut below) = (None, None);
    for (line, s) in lines.filter(|&(_, s)| s <= Severity::Warning) {
        let side = if line < first {
            &mut above
        } else if line > last {
            &mut below
        } else {
            continue;
        };
        *side = Some(side.map_or(s, |w: Severity| w.min(s)));
    }
    (above, below)
}

/// The widest a message box gets, and the narrowest before it moves left of its problem.
const MAX_W: u16 = 100;
const MIN_W: u16 = 40;

/// Draws `message` over the text in `body`, hanging from the problem at `x`, `y`: on the
/// rows under it, else over it when they don't fit.
fn draw_message(c: &mut Canvas, body: Rect, x: u16, y: u16, message: &str, fg: Color) {
    let w = MAX_W.min(body.width);
    let x0 = x
        .saturating_sub(1)
        .min(body.right().saturating_sub(MIN_W.min(w) + 1))
        .max(body.x);
    let w = w.min(body.right() - x0 - 1);
    if w < 6 {
        return;
    }
    let lines: Vec<String> = message
        .trim_end()
        .lines()
        .flat_map(|l| wrap(l, (w - 4) as usize))
        .collect();
    let n = lines.len() as u16;
    let top = if y + 1 + n <= body.bottom() {
        y + 1
    } else {
        y.saturating_sub(n).max(body.y)
    };
    for (i, line) in lines.iter().enumerate() {
        let ly = top + i as u16;
        if ly >= body.bottom() {
            break;
        }
        c.fill(x0, ly, w, PANEL);
        let lead = if i == 0 { "└ " } else { "  " };
        c.put(
            x0 + 1,
            ly,
            &format!("{lead}{line}"),
            theme::fg(fg).bg(PANEL),
        );
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;

    use super::*;

    fn rows(body: Rect, x: u16, y: u16, message: &str) -> Vec<String> {
        let mut buf = Buffer::empty(body);
        let mut c = Canvas::new(&mut buf, body);
        draw_message(&mut c, body, x, y, message, theme::RED);
        (body.y..body.bottom())
            .map(|y| {
                (body.x..body.right())
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn a_message_wraps_on_the_rows_under_its_problem() {
        let body = Rect::new(0, 0, 50, 6);
        let got = rows(
            body,
            10,
            1,
            "a value of type `u32` cannot be made by summing\nnot `Sum`",
        );
        assert_eq!(
            got,
            [
                "",
                "",
                "          └ a value of type `u32` cannot be made",
                "            by summing",
                "            not `Sum`",
                "",
            ]
        );
    }

    #[test]
    fn a_message_without_room_below_goes_above_and_left() {
        let body = Rect::new(0, 0, 50, 4);
        let got = rows(body, 45, 3, "type mismatch");
        assert_eq!(got[2], "          └ type mismatch");
        assert_eq!(got[3], "");
    }

    #[test]
    fn offscreen_takes_the_worst_error_or_warning_on_each_side() {
        use Severity::*;
        let lines = [
            (2, Warning),
            (5, Error),
            (10, Error),
            (25, Hint),
            (30, Warning),
            (40, Info),
        ];
        assert_eq!(
            offscreen(lines.into_iter(), 10, 20),
            (Some(Error), Some(Warning))
        );
        assert_eq!(offscreen(lines.into_iter(), 3, 30), (Some(Warning), None));
        assert_eq!(offscreen(lines.into_iter(), 0, 40), (None, None));
    }
}
