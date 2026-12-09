//! `]` and `[`: the next or previous change, paragraph or syntax object.

use lgtm_core::syntax::objects::{self, Object};

use super::buffer::Buffer;
use super::gutter;
use super::keymap::Target;
use super::objects::{byte_range, char_range, lines_end};
use super::paragraph;

/// Where the next or previous `to` is, as `(anchor, head)` with the head at its far end
/// the way it went.
pub fn next(b: &Buffer, to: Target, forward: bool) -> Option<(usize, usize)> {
    let obj = match to {
        Target::Change => return change(b, forward),
        Target::Paragraph if forward => return paragraph::next(b),
        Target::Paragraph => return paragraph::prev(b),
        Target::Function => Object::Function,
        Target::Type => Object::Type,
        Target::Argument => Object::Argument,
        Target::Comment => Object::Comment,
        Target::Test => Object::Test,
        Target::Entry => Object::Entry,
    };
    let (at, _) = byte_range(b, b.sel.head, b.sel.head);
    let found = objects::next(&b.name, &b.text.to_string(), at, obj, forward)?;
    let (from, to) = char_range(b, found);
    Some(if forward { (from, to) } else { (to, from) })
}

/// The changed lines since the base, first to last.
fn hunks(b: &Buffer) -> Option<Vec<(usize, usize)>> {
    Some(gutter::hunks(b.base.as_deref()?, &b.text.to_string()))
}

/// A run of changed lines as `(from, to)`, or the line after lines that were deleted.
fn span(b: &Buffer, (from, to): (usize, usize)) -> (usize, usize) {
    let start = b.line_start(from.min(b.last_line()));
    if to == from {
        (start, start)
    } else {
        (start, lines_end(b, to).max(start))
    }
}

/// `]g` and `[g`: the next change below the cursor's line, or the previous above it.
fn change(b: &Buffer, forward: bool) -> Option<(usize, usize)> {
    let line = b.line_of(b.sel.head);
    let hunks = hunks(b)?;
    let hunk = if forward {
        hunks.into_iter().find(|&(from, _)| from > line)
    } else {
        hunks
            .into_iter()
            .rev()
            .find(|&(from, to)| to < line || to == line && to > from)
    }?;
    let (from, to) = span(b, hunk);
    Some(if forward { (from, to) } else { (to, from) })
}

/// `]G` and `[G`: the last change or the first.
pub fn edge_change(b: &Buffer, last: bool) -> Option<(usize, usize)> {
    let hunks = hunks(b)?;
    let hunk = if last { hunks.last() } else { hunks.first() };
    Some(span(b, *hunk?))
}
