//! Indent colors: each level of a line's indent in its own color, and an indent that isn't
//! a whole number of levels in red.

use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::{Color, Style};

use crate::edit::buffer::Buffer;
use crate::edit::motion;
use crate::edit::wrap::TAB;
use crate::tui::theme::{self, BG};

/// Whether indents are colored.
static ON: AtomicBool = AtomicBool::new(false);

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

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

/// How one indent cell is drawn: its level's color, faint, or red for an indent off the
/// levels.
#[derive(Clone, Copy)]
pub struct Paint {
    color: (u8, u8, u8),
    error: bool,
}

impl Paint {
    pub fn style(&self) -> Style {
        theme::fg(BG).bg(blend(self.color, if self.error { 35 } else { 9 }))
    }
}

/// A line's indent: its width in chars, the level width, and whether it's off the levels.
pub struct Line {
    chars: usize,
    unit: usize,
    error: bool,
}

impl Line {
    /// The paint for display column `col`, char `k` of the line, when it's in the indent.
    pub fn at(&self, col: usize, k: usize) -> Option<Paint> {
        (k < self.chars).then(|| Paint {
            color: if self.error {
                ERROR
            } else {
                LEVELS[(col / self.unit) % LEVELS.len()]
            },
            error: self.error,
        })
    }
}

/// The indent of a line with text `text`, when indents are colored and it has one.
pub fn line(b: &Buffer, text: &str) -> Option<Line> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let indent: String = text
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let chars = indent.chars().count();
    if chars == 0 || chars == text.chars().count() {
        return None;
    }
    let unit = unit(b);
    let width = motion::indent_width(&indent, TAB);
    let unit_cols = if unit == 0 { TAB } else { unit };
    Some(Line {
        chars,
        unit: unit_cols,
        error: unit != 0 && !width.is_multiple_of(unit),
    })
}

/// The buffer's indent width in columns, or 0 for tabs, kept while its text stays the same.
fn unit(b: &Buffer) -> usize {
    type Key = (std::path::PathBuf, u64);
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Key, usize)>> = const { std::cell::RefCell::new(None) };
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

    #[test]
    fn each_level_takes_the_next_color_and_an_odd_indent_is_red() {
        set(true);
        let b = buffer_named("a\n  b\n    c\n   d\n", "t.ts");
        let colors = |text: &str| {
            let l = line(&b, text).expect("an indent");
            (0..l.chars)
                .map(|k| l.at(k, k).unwrap().color)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            colors("    c"),
            [LEVELS[0], LEVELS[0], LEVELS[1], LEVELS[1]]
        );
        assert_eq!(colors("   d"), [ERROR; 3]);
        assert!(line(&b, "a").is_none());
        set(false);
        assert!(line(&b, "  b").is_none());
    }
}
