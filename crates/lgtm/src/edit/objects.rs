//! Text objects for `mi` and `ma`, and growing or shrinking a selection to syntax nodes.

use lgtm_core::syntax::nodes;
use lgtm_core::syntax::objects::{self, Object};

use super::buffer::Buffer;
use super::gutter;
use super::motion::{Class, class};
use super::paragraph;
use super::surround;

/// The chars of the object `c` around the selection, inside or around it, as `(from, to)`
/// with `to` included. `n` counts out to the `n`th pair or paragraph.
pub fn object(b: &Buffer, c: char, around: bool, n: usize) -> Option<(usize, usize)> {
    let n = n.max(1);
    match c {
        'w' | 'W' => word(b, c == 'W', around),
        'p' => paragraph::object(b, around, n),
        'g' => change(b),
        'f' => syntax(b, Object::Function, around),
        't' => syntax(b, Object::Type, around),
        'a' => syntax(b, Object::Argument, around),
        'c' => syntax(b, Object::Comment, around),
        'T' => syntax(b, Object::Test, around),
        'e' => syntax(b, Object::Entry, around),
        c if c == 'm' || !c.is_alphanumeric() => {
            let (open, close) = surround::find(b, c, n)?;
            if around {
                Some((open, close))
            } else if close > open + 1 {
                Some((open + 1, close - 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The word under the cursor, and with `around` the spaces after it, or before it when
/// none follow.
fn word(b: &Buffer, big: bool, around: bool) -> Option<(usize, usize)> {
    let at = b.sel.head;
    let kind = |i: usize| {
        let k = class(b.char(i)?);
        Some(if big && k == Class::Punct {
            Class::Word
        } else {
            k
        })
    };
    let here = kind(at)?;
    if here == Class::Eol {
        return None;
    }
    let (mut from, mut to) = (at, at);
    while from > 0 && kind(from - 1) == Some(here) {
        from -= 1;
    }
    while kind(to + 1) == Some(here) {
        to += 1;
    }
    if around {
        let mut end = to;
        while kind(end + 1) == Some(Class::Space) {
            end += 1;
        }
        if end > to {
            to = end;
        } else {
            while from > 0 && kind(from - 1) == Some(Class::Space) {
                from -= 1;
            }
        }
    }
    Some((from, to))
}

/// The syntax object the selection is in: all of it, or inside it.
fn syntax(b: &Buffer, obj: Object, around: bool) -> Option<(usize, usize)> {
    let (start, end) = byte_range(b, b.sel.from(), b.sel.to());
    let text = b.text.to_string();
    objects::select(&b.name, &text, start, end, obj, around).map(|r| char_range(b, r))
}

/// The lines changed since the base that the cursor is on.
fn change(b: &Buffer) -> Option<(usize, usize)> {
    let line = b.line_of(b.sel.head);
    let (from, to) = gutter::hunks(b.base.as_deref()?, &b.text.to_string())
        .into_iter()
        .find(|&(from, to)| from <= line && line < to)?;
    Some((b.line_start(from), lines_end(b, to)))
}

/// The last char before line `line`, its newline: the text's last char past the end.
pub(super) fn lines_end(b: &Buffer, line: usize) -> usize {
    let next = b.text.line_to_char(line.min(b.text.len_lines()));
    next.saturating_sub(1)
}

/// Chars `from..=to` as bytes, the end past them.
pub(super) fn byte_range(b: &Buffer, from: usize, to: usize) -> (usize, usize) {
    let text = &b.text;
    let start = text.char_to_byte(from.min(b.len()));
    let end = text.char_to_byte((to + 1).min(b.len()));
    (start, end)
}

/// Bytes `start..end` as chars, `to` included.
pub(super) fn char_range(b: &Buffer, (start, end): (usize, usize)) -> (usize, usize) {
    let from = b.text.byte_to_char(start);
    let to = b.text.byte_to_char(end).saturating_sub(1);
    (from, to.max(from))
}

/// The smallest named node bigger than the selection, for `Alt-o`.
pub fn grow(b: &Buffer) -> Option<(usize, usize)> {
    let (start, end) = byte_range(b, b.sel.from(), b.sel.to());
    nodes::grow(&b.name, &b.text.to_string(), start, end).map(|r| char_range(b, r))
}

/// The first named node inside the selection that's smaller than it, for `Alt-i` with no
/// grown selection to go back to.
pub fn shrink(b: &Buffer) -> Option<(usize, usize)> {
    let (start, end) = byte_range(b, b.sel.from(), b.sel.to());
    nodes::shrink(&b.name, &b.text.to_string(), start, end).map(|r| char_range(b, r))
}
