//! Indent guides: a thin line at each level of a line's indent in that level's color,
//! carried across blank lines, red on an indent that isn't a whole number of levels.

use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::{Color, Style};

use crate::edit::buffer::Buffer;
use crate::edit::motion;
use crate::edit::wrap::TAB;
use crate::tui::theme::{self, BG};

/// Whether guides show.
static ON: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

pub const GUIDE: &str = "▏";

/// How far up and down a blank line looks for the lines around it.
const REACH: usize = 200;

const LEVELS: [(u8, u8, u8); 4] = [
    (255, 255, 64),
    (127, 255, 127),
    (255, 127, 255),
    (79, 236, 236),
];
const ERROR: (u8, u8, u8) = (200, 50, 50);

/// `c` at `pct` percent over the background.
fn blend(c: (u8, u8, u8), pct: u16) -> Color {
    let Color::Rgb(r, g, b) = BG else { return BG };
    let mix = |base: u8, c: u8| ((base as u16 * (100 - pct) + c as u16 * pct) / 100) as u8;
    Color::Rgb(mix(r, c.0), mix(g, c.1), mix(b, c.2))
}

/// A line's guides.
pub struct Line {
    /// Chars of the line's own indent, where guides take the place of spaces.
    pub chars: usize,
    /// Columns the guides reach: the indent's, or a blank line's neighbours'.
    pub width: usize,
    unit: usize,
    error: bool,
}

impl Line {
    /// The style of the guide at display column `col`, when one goes there.
    pub fn at(&self, col: usize) -> Option<Style> {
        if col >= self.width || !col.is_multiple_of(self.unit) {
            return None;
        }
        let color = if self.error {
            blend(ERROR, 70)
        } else {
            blend(LEVELS[(col / self.unit) % LEVELS.len()], 45)
        };
        Some(theme::fg(color).bg(BG))
    }
}

/// The indent's chars and display width of `line`, or none when it's blank.
fn indent_of(b: &Buffer, line: usize) -> Option<(usize, usize)> {
    let (start, end) = (b.line_start(line), b.line_end(line));
    let indent = b.indent(line);
    let chars = indent.chars().count();
    // Only spaces, or a CRLF line's `\r`, is blank.
    let rest = b.slice(start + chars, end);
    (!rest.is_empty() && rest != "\r").then(|| (chars, motion::indent_width(&indent, TAB)))
}

/// The columns guides reach on `line`: its indent's width, or for a blank line the smaller
/// of the lines' around it.
fn reach(b: &Buffer, line: usize) -> usize {
    if let Some((_, w)) = indent_of(b, line) {
        return w;
    }
    let up = (line.saturating_sub(REACH)..line)
        .rev()
        .find_map(|l| indent_of(b, l));
    let down = (line + 1..=(line + REACH).min(b.last_line())).find_map(|l| indent_of(b, l));
    match (up, down) {
        (Some((_, a)), Some((_, c))) => a.min(c),
        _ => 0,
    }
}

/// The guides of `line`, when they show.
pub fn line(b: &Buffer, line: usize) -> Option<Line> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let unit = unit(b);
    let unit_cols = if unit == 0 { TAB } else { unit };
    let (chars, width, error) = match indent_of(b, line) {
        Some((chars, w)) => (chars, w, unit != 0 && !w.is_multiple_of(unit)),
        None => (b.indent(line).chars().count(), reach(b, line), false),
    };
    if width == 0 {
        return None;
    }
    Some(Line {
        chars,
        width,
        unit: unit_cols,
        error,
    })
}

/// The buffer's indent width in columns, or 0 for tabs, kept while its text stays the same.
fn unit(b: &Buffer) -> usize {
    type Key = (std::path::PathBuf, u64);
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Key, usize)>> =
            const { std::cell::RefCell::new(None) };
    }
    let key = (b.path.clone(), b.version);
    LAST.with_borrow_mut(|last| match last {
        Some((k, w)) if *k == key => *w,
        _ => {
            let u = motion::indent_unit(b);
            let w = if u == "\t" { 0 } else { u.len() };
            *last = Some((key, w));
            w
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::spec::buffer_named;

    fn cols(b: &Buffer, n: usize) -> Vec<usize> {
        let l = line(b, n).expect("guides");
        (0..l.width).filter(|&c| l.at(c).is_some()).collect()
    }

    #[test]
    fn guides_mark_each_level_and_carry_across_blank_lines() {
        set(true);
        let b = buffer_named("a\n  b\n    c\n\n    d\n   e\n", "t.ts");
        assert_eq!(cols(&b, 2), [0, 2]);
        assert_eq!(cols(&b, 3), [0, 2]);
        let spaces = buffer_named("a\n  b\n    c\n      \n    d\n", "t.ts");
        assert_eq!(cols(&spaces, 3), [0, 2]);
        assert_eq!(line(&spaces, 3).unwrap().chars, 6);
        assert!(line(&b, 0).is_none());
        assert!(line(&b, 5).unwrap().error);
        set(false);
        assert!(line(&b, 2).is_none());
    }
}
