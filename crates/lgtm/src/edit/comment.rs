//! Commenting the selection's lines out, or back in, and carrying a line comment on.

use lgtm_core::syntax::editing::{self, Comment};

use super::buffer::{Buffer, Sel};

/// Comments the selection's lines, or uncomments them when they all are. False when the
/// file's language has no comments.
pub fn toggle(b: &mut Buffer) -> bool {
    let Some(comment) = editing::comment(&b.name, &b.text.to_string()) else {
        return false;
    };
    let first = b.line_of(b.sel.from());
    let last = b.line_of(b.sel.to());
    match comment {
        Comment::Line(token) => toggle_lines(b, first, last, token),
        Comment::Block(open, close) => toggle_block(b, first, last, open, close),
    }
    b.clamp();
    true
}

/// What a line opened next to `line` starts with when `line` is a line comment: its indent,
/// its token and a space.
pub fn carried(b: &Buffer, line: usize) -> Option<String> {
    let start = b.text.char_to_byte(b.line_start(line));
    let token = editing::line_comment(&b.name, &b.text.to_string(), start)?;
    Some(format!("{}{token} ", b.indent(line)))
}

fn line_text(b: &Buffer, line: usize) -> String {
    b.slice(b.line_start(line), b.line_end(line))
}

/// Inserts `s` at char `at`, moving the selection's ends after it. A selection that starts
/// at `at` grows to take `s` in.
fn insert(b: &mut Buffer, at: usize, s: &str) {
    let n = s.chars().count();
    let start = (b.sel.anchor != b.sel.head).then(|| b.sel.from());
    let shift = |i: usize| {
        if i > at || (i == at && start != Some(i)) {
            i + n
        } else {
            i
        }
    };
    let sel = Sel::new(shift(b.sel.anchor), shift(b.sel.head));
    b.insert(at, s);
    b.sel = sel;
}

/// Removes chars `from..to`, pulling the selection's ends after them back.
fn remove(b: &mut Buffer, from: usize, to: usize) {
    let shift = |i: usize| {
        if i >= to {
            i - (to - from)
        } else {
            i.min(from)
        }
    };
    let sel = Sel::new(shift(b.sel.anchor), shift(b.sel.head));
    b.remove(from, to);
    b.sel = sel;
}

fn toggle_lines(b: &mut Buffer, first: usize, last: usize, token: &str) {
    let lines: Vec<usize> = (first..=last)
        .filter(|&l| !line_text(b, l).trim().is_empty())
        .collect();
    let commented = |l: usize| line_text(b, l).trim_start().starts_with(token);
    if !lines.is_empty() && lines.iter().all(|&l| commented(l)) {
        for &l in lines.iter().rev() {
            let text = line_text(b, l);
            let indent = text.len() - text.trim_start().len();
            let rest = &text[indent + token.len()..];
            let space = usize::from(rest.starts_with(' '));
            let from = b.line_start(l) + text[..indent].chars().count();
            remove(b, from, from + token.chars().count() + space);
        }
        return;
    }
    let lines = if lines.is_empty() { vec![first] } else { lines };
    let column = lines
        .iter()
        .map(|&l| b.indent(l).chars().count())
        .min()
        .unwrap_or(0);
    for &l in lines.iter().rev() {
        insert(b, b.line_start(l) + column, &format!("{token} "));
    }
}

fn toggle_block(b: &mut Buffer, first: usize, last: usize, open: &str, close: &str) {
    let from = b.line_start(first) + b.indent(first).chars().count();
    let to = b.line_end(last);
    let text = b.slice(from, to);
    let trimmed = text.trim_end();
    if let Some(inner) = trimmed
        .strip_prefix(open)
        .and_then(|t| t.strip_suffix(close))
    {
        let lead = usize::from(inner.starts_with(' '));
        let trail = usize::from(inner.len() > lead && inner.ends_with(' '));
        let end = from + trimmed.chars().count();
        remove(b, end - close.chars().count() - trail, end);
        remove(b, from, from + open.chars().count() + lead);
        return;
    }
    let end = from + trimmed.chars().count();
    insert(b, end, &format!(" {close}"));
    insert(b, from, &format!("{open} "));
}
