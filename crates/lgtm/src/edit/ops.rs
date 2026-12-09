//! Edits on a buffer's selection. Each is one undo step; the caller checkpoints first.

use super::buffer::{Buffer, Sel};
use super::motion::{self, indent_unit};
use super::surround::{self, pair};
use super::wrap::TAB;

/// Yanked text, and whether it's whole lines, which paste as lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Register {
    pub text: String,
    pub lines: bool,
    /// What each selection yanked, when there were several: each pastes at its own
    /// selection when there are as many again.
    pub parts: Vec<String>,
}

/// The selection's text, and whether it's whole lines.
pub fn yank(b: &Buffer) -> Register {
    let (from, to) = (b.sel.from(), b.sel.to());
    let text = b.slice(from, to + 1);
    let lines = from == b.line_start(b.line_of(from)) && text.ends_with('\n');
    Register {
        text,
        lines,
        parts: vec![],
    }
}

/// Removes the selection, leaving the cursor where it started.
pub fn delete(b: &mut Buffer) {
    let (from, to) = (b.sel.from(), b.sel.to());
    b.remove(from, (to + 1).min(b.len()));
    b.sel = Sel::point(from);
    b.clamp();
}

/// Removes the selection to type in its place. Whole lines keep their last newline, so the
/// typing goes on a line of its own. Returns where typing goes.
pub fn change(b: &mut Buffer) -> usize {
    let (from, mut to) = (b.sel.from(), b.sel.to() + 1);
    if yank(b).lines {
        to -= 1;
    }
    b.remove(from, to.min(b.len()));
    from
}

/// Pastes `r` after the selection or before it, and selects what was pasted.
pub fn paste(b: &mut Buffer, r: &Register, after: bool) {
    if r.text.is_empty() {
        return;
    }
    let at = match (r.lines, after) {
        (true, true) => {
            let line = b.line_of(b.sel.to());
            let end = b.line_end(line);
            if end >= b.len() {
                // The last line has no newline to paste after.
                b.insert(b.len(), "\n");
            }
            b.line_end(line) + 1
        }
        (true, false) => b.line_start(b.line_of(b.sel.from())),
        (false, true) => (b.sel.to() + 1).min(b.len()),
        (false, false) => b.sel.from(),
    };
    b.insert(at, &r.text);
    let len = r.text.chars().count();
    b.sel = Sel::new(at, at + len - 1);
    b.clamp();
}

/// Replaces every char of the selection but newlines with `c`.
pub fn replace(b: &mut Buffer, c: char) {
    let (from, to) = (b.sel.from(), b.sel.to());
    let text: String = b
        .slice(from, to + 1)
        .chars()
        .map(|x| if x == '\n' || x == '\r' { x } else { c })
        .collect();
    b.remove(from, (to + 1).min(b.len()));
    b.insert(from, &text);
}

/// Toggles the case of every letter in the selection.
pub fn toggle_case(b: &mut Buffer) {
    let (from, to) = (b.sel.from(), b.sel.to());
    let text: String = b
        .slice(from, to + 1)
        .chars()
        .flat_map(|c| {
            if c.is_uppercase() {
                c.to_lowercase().collect::<Vec<_>>()
            } else {
                c.to_uppercase().collect()
            }
        })
        .collect();
    b.remove(from, (to + 1).min(b.len()));
    b.insert(from, &text);
    b.sel = Sel::new(b.sel.anchor, b.sel.head);
    b.clamp();
}

/// Indents the selection's lines one level, or takes one level off. The selection stays on
/// the same text.
pub fn indent(b: &mut Buffer, more: bool) {
    let unit = indent_unit(b);
    let spot = |b: &Buffer, p: usize| (b.line_of(p), p - b.line_start(b.line_of(p)));
    let (anchor, head) = (spot(b, b.sel.anchor), spot(b, b.sel.head));
    let (first, last) = (b.line_of(b.sel.from()), b.line_of(b.sel.to()));
    let mut by = vec![0isize; last + 1 - first];
    let width = unit.chars().count();
    for line in first..=last {
        let start = b.line_start(line);
        if b.line_end(line) == start {
            continue;
        }
        let indent = b.indent(line);
        let have = indent.chars().count();
        let to = if unit == "\t" {
            let tabs = indent.chars().filter(|c| *c == '\t').count();
            let tabs = if more {
                tabs + 1
            } else {
                tabs.saturating_sub(1)
            };
            "\t".repeat(tabs)
        } else {
            // To the next or previous multiple of the unit, so odd indents line up.
            let w = motion::indent_width(&indent, TAB);
            let w = if more {
                w / width * width + width
            } else {
                w.saturating_sub(1) / width * width
            };
            " ".repeat(w)
        };
        b.remove(start, start + have);
        b.insert(start, &to);
        by[line - first] = to.chars().count() as isize - have as isize;
    }
    let place = |(line, col): (usize, usize)| {
        let col = (col as isize + by[line - first]).max(0) as usize;
        b.line_start(line) + col
    };
    b.sel = Sel::new(place(anchor), place(head));
    b.clamp();
}

/// Puts a blank line below the selection's lines, or above them.
/// A last line without a line break gets one before the blank line.
pub fn blank_line(b: &mut Buffer, below: bool) {
    let eol = b.line_ending();
    if below {
        let line = b.line_of(b.sel.to());
        if b.line_end(line) == b.len() {
            b.insert(b.len(), &eol.repeat(2));
        } else {
            b.insert(b.line_start(line + 1), eol);
        }
    } else {
        let at = b.line_start(b.line_of(b.sel.from()));
        b.insert(at, eol);
        let by = eol.len();
        b.sel = Sel::new(b.sel.anchor + by, b.sel.head + by);
    }
}

/// Joins the selection's lines, or its line and the next, with single spaces.
pub fn join(b: &mut Buffer) {
    let first = b.line_of(b.sel.from());
    let last = b.line_of(b.sel.to()).max(first + 1).min(b.last_line());
    let mut at = None;
    for _ in first..last {
        let end = b.line_end(first);
        if end >= b.len() {
            break;
        }
        // The newline and the next line's indent become one space, or nothing before an
        // empty line.
        let next = first + 1;
        let skip = b.indent(next).chars().count();
        let empty_next = b.line_end(next) == b.line_start(next) + skip;
        b.remove(end, end + 1 + skip);
        if !empty_next {
            b.insert(end, " ");
        }
        at = Some(end);
    }
    if let Some(at) = at {
        b.sel = Sel::point(at);
        b.clamp();
    }
}

/// Puts the pair for `c` around the selection, and selects it with them.
pub fn surround_add(b: &mut Buffer, c: char) {
    let (open, close) = pair(c);
    let (from, to) = (b.sel.from(), b.sel.to());
    b.insert((to + 1).min(b.len()), &close.to_string());
    b.insert(from, &open.to_string());
    b.sel = Sel::new(from, to + 2);
    b.clamp();
}

/// Takes off the `n`th pair for `c` out from the cursor. Returns whether there was one.
pub fn surround_delete(b: &mut Buffer, c: char, n: usize) -> bool {
    let Some((open, close)) = surround::find(b, c, n.max(1)) else {
        return false;
    };
    b.remove(close, close + 1);
    b.remove(open, open + 1);
    let shift = |p: usize| p.saturating_sub((p > open) as usize + (p >= close) as usize);
    b.sel = Sel::new(shift(b.sel.anchor), shift(b.sel.head));
    b.clamp();
    true
}

/// Swaps the `n`th pair for `from` out from the cursor for the pair for `to`.
pub fn surround_replace(b: &mut Buffer, from: char, to: char, n: usize) -> bool {
    let Some((open, close)) = surround::find(b, from, n.max(1)) else {
        return false;
    };
    let (o, c) = pair(to);
    b.remove(close, close + 1);
    b.insert(close, &c.to_string());
    b.remove(open, open + 1);
    b.insert(open, &o.to_string());
    true
}
