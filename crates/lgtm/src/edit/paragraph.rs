//! Paragraphs, runs of lines with text between blank lines: `mip`, `map`, `]p` and `[p`.

use super::buffer::Buffer;
use super::objects::lines_end;

fn blank(b: &Buffer, line: usize) -> bool {
    let (start, end) = (b.line_start(line), b.line_end(line));
    start == end || (end == start + 1 && b.char(start) == Some('\r'))
}

/// The `n` paragraphs from the cursor's, as `(from, to)` with `to` included: their lines,
/// and around them the blank lines after, or before the last paragraph. On a blank line
/// it's the paragraph after, else the one before.
pub fn object(b: &Buffer, around: bool, n: usize) -> Option<(usize, usize)> {
    let lines = b.last_line() + 1;
    let mut line = b.line_of(b.sel.head);
    if blank(b, line) {
        let after = (line..lines).find(|&l| !blank(b, l));
        line = after.or_else(|| (0..line).rev().find(|&l| !blank(b, l)))?;
    }
    let mut first = line;
    while first > 0 && !blank(b, first - 1) {
        first -= 1;
    }
    let (mut inner, mut end) = (line, line);
    for _ in 0..n {
        if end == lines {
            break;
        }
        while end < lines && !blank(b, end) {
            end += 1;
        }
        inner = end;
        while end < lines && blank(b, end) {
            end += 1;
        }
    }
    if !around {
        return Some((b.line_start(first), lines_end(b, inner)));
    }
    if end == inner {
        while first > 0 && blank(b, first - 1) {
            first -= 1;
        }
    }
    Some((b.line_start(first), lines_end(b, end)))
}

/// `]p`: from the cursor to the start of the next paragraph, as `(anchor, head)`. From the
/// blank line right before a paragraph, it takes that paragraph.
pub fn next(b: &Buffer) -> Option<(usize, usize)> {
    let lines = b.last_line() + 1;
    let at = b.sel.head;
    let line = b.line_of(at);
    let into = blank(b, line) && line + 1 < lines && !blank(b, line + 1);
    let mut to = if into { line + 1 } else { line };
    while to < lines && !blank(b, to) {
        to += 1;
    }
    while to < lines && blank(b, to) {
        to += 1;
    }
    let head = lines_end(b, to);
    let anchor = if into { b.line_start(line + 1) } else { at };
    (head > at).then_some((anchor, head))
}

/// `[p`: from the cursor back to the start of its paragraph, or from there to the start of
/// the one before, as `(anchor, head)`.
pub fn prev(b: &Buffer) -> Option<(usize, usize)> {
    let at = b.sel.head;
    let line = b.line_of(at);
    let first = at == b.line_start(line);
    let starts = line > 0 && blank(b, line - 1) && !blank(b, line);
    let mut to = if starts && !first { line + 1 } else { line };
    while to > 0 && blank(b, to - 1) {
        to -= 1;
    }
    while to > 0 && !blank(b, to - 1) {
        to -= 1;
    }
    let head = b.line_start(to);
    let anchor = if starts && first { at - 1 } else { at };
    (head < at).then_some((anchor, head))
}
