//! The key hints along the bottom, and the menus over them.

use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::flow::{self, Piece};
use crate::paint::Canvas;
use crate::theme::{self, ACCENT, BG, FG, GREEN, HAIR, MUTED, PANEL, SEL};

/// A hint: its keys, space-separated when a pair goes both ways, its label, and whether what
/// it toggles is on.
pub type Hint<'a> = (&'a str, &'a str, bool);

/// The key bar's badge and hints as pieces of a bar.
fn pieces(badge: Option<(&str, Color)>, hints: &[Hint]) -> Vec<Piece> {
    let mut out = Vec::new();
    if let Some((label, color)) = badge {
        out.push(Piece::new(
            0,
            format!(" {label} "),
            theme::bold(BG).bg(color),
        ));
    }
    for (i, (keys, label, on)) in hints.iter().enumerate() {
        let gap = if i == 0 && badge.is_some() { 2 } else { 3 };
        let mut p = Piece {
            gap,
            spans: Vec::new(),
        };
        for (j, key) in keys.split(' ').enumerate() {
            if j > 0 {
                p = p.then(" ", theme::fg(FG).bg(PANEL));
            }
            p = p.then(key, theme::bold(ACCENT).bg(PANEL));
        }
        let color = if *on { GREEN } else { FG };
        out.push(p.then(format!(" {label}"), theme::fg(color).bg(PANEL)));
    }
    out
}

/// The rows the key bar takes on a screen `width` wide.
pub fn rows(width: u16, badge: Option<(&str, Color)>, hints: &[Hint]) -> u16 {
    flow::rows(width.saturating_sub(1), &pieces(badge, hints), &[])
}

/// The key bar after a badge naming the mode, like `NOR`, in its color, ending on row
/// `bottom` and wrapping upward onto more rows when it doesn't fit. Returns the rows it took.
pub fn draw_badged(
    c: &mut Canvas,
    bottom: u16,
    badge: Option<(&str, Color)>,
    hints: &[Hint],
) -> u16 {
    let width = c.area.width.saturating_sub(1);
    let pieces = pieces(badge, hints);
    let n = flow::rows(width, &pieces, &[]);
    let top = (bottom + 1).saturating_sub(n).max(c.area.y);
    for y in top..=bottom {
        c.fill(c.area.x, y, c.area.width, PANEL);
    }
    flow::draw(c, (c.area.x + 1, top), width, &pieces, &[])
}

/// A line being typed, with what Tab offers after it.
pub fn prompt(c: &mut Canvas, y: u16, text: &str, offers: &[String]) {
    prompt_at(c, y, text, text.chars().count(), offers);
}

/// A line being typed with the cursor on its char `cursor`, with what Tab offers after it.
pub fn prompt_at(c: &mut Canvas, y: u16, text: &str, cursor: usize, offers: &[String]) {
    c.fill(c.area.x, y, c.area.width, PANEL);
    let mut x = typed(c, c.area.x + 1, y, text, cursor) + 2;
    for offer in offers {
        x = c.put(x, y, offer, theme::fg(MUTED).bg(PANEL)) + 2;
    }
}

/// Puts `text` at (`x`, `y`) with a block on its char `cursor`, or past its end. Returns
/// the column after both.
pub fn typed(c: &mut Canvas, x: u16, y: u16, text: &str, cursor: usize) -> u16 {
    let style = theme::fg(FG).bg(PANEL);
    let at = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(b, _)| b);
    let (before, rest) = text.split_at(at);
    let x = c.put(x, y, before, style);
    let mut chars = rest.chars();
    let under = chars.next().map_or(" ".to_string(), String::from);
    let x = c.put(x, y, &under, theme::fg(PANEL).bg(ACCENT));
    let x = c.put(x, y, chars.as_str(), style);
    if rest.is_empty() { x } else { x + 1 }
}

/// A box at the bottom left of `area` listing `items`' keys beside what they do.
/// The width of the box `menu` draws for `items`.
pub fn menu_width(items: &[(String, &str)]) -> u16 {
    let items: Vec<(&str, &str)> = items.iter().map(|(k, l)| (k.as_str(), *l)).collect();
    widths(&items).2
}

/// The widest key, the widest label, and the box's width around them.
fn widths(items: &[(&str, &str)]) -> (u16, u16, u16) {
    let kw = items
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let lw = items
        .iter()
        .map(|(_, l)| l.chars().count())
        .max()
        .unwrap_or(0) as u16;
    (kw, lw, kw + lw + 7)
}

fn boxed(c: &mut Canvas, area: Rect, items: &[(&str, &str)], sel: Option<usize>) {
    let (kw, _, w) = widths(items);
    let w = w.min(area.width);
    let h = (items.len() as u16 + 2).min(area.height);
    let (x0, y0) = (area.x, area.bottom() - h);
    let border = theme::fg(HAIR).bg(PANEL);
    for y in y0..y0 + h {
        c.fill(x0, y, w, PANEL);
        c.put(x0, y, "│", border);
        c.put(x0 + w - 1, y, "│", border);
    }
    let rule = "─".repeat(w.saturating_sub(2) as usize);
    c.put(x0, y0, &format!("╭{rule}╮"), border);
    c.put(x0, y0 + h - 1, &format!("╰{rule}╯"), border);
    for (i, (k, l)) in items.iter().enumerate().take(h.saturating_sub(2) as usize) {
        let y = y0 + 1 + i as u16;
        let bg = if sel == Some(i) { SEL } else { PANEL };
        c.fill(x0 + 1, y, w.saturating_sub(2), bg);
        c.put(x0 + 2, y, k, theme::bold(ACCENT).bg(bg));
        c.put(x0 + 4 + kw, y, l, theme::fg(FG).bg(bg));
    }
}

/// The commands that match what's typed, above the command line.
pub fn menu(c: &mut Canvas, area: Rect, items: &[(String, &str)]) {
    menu_picked(c, area, items, None);
}

/// The menu with the item `sel` picked.
pub fn menu_picked(c: &mut Canvas, area: Rect, items: &[(String, &str)], sel: Option<usize>) {
    if items.is_empty() {
        return;
    }
    let items: Vec<(&str, &str)> = items.iter().map(|(k, l)| (k.as_str(), *l)).collect();
    boxed(c, area, &items, sel);
}
