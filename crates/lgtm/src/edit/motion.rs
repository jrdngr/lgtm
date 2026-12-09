//! Where motions go: functions from the text and a position to a new position.

use super::buffer::Buffer;
use super::wrap;

/// The last char a normal-mode cursor can be on in `line`: before its newline, or the
/// newline itself on an empty line.
pub fn line_max(b: &Buffer, line: usize) -> usize {
    let start = b.line_start(line);
    let end = b.line_end(line);
    if end > start { end - 1 } else { start }
}

/// The char before `at`, across line ends: a `\r\n` counts as one.
pub fn left(b: &Buffer, at: usize) -> usize {
    off_crlf(b, at.saturating_sub(1))
}

/// The char after `at`, onto its line's end and then into the next line, up to the text's
/// last char.
pub fn right(b: &Buffer, at: usize) -> usize {
    let step = if b.char(at) == Some('\r') && b.char(at + 1) == Some('\n') {
        2
    } else {
        1
    };
    off_crlf(b, (at + step).min(b.last_char())).max(at)
}

/// `at`, or the `\r` before it when it's the `\n` of a `\r\n`: a cursor never splits one.
pub fn off_crlf(b: &Buffer, at: usize) -> usize {
    if at > 0 && b.char(at) == Some('\n') && b.char(at - 1) == Some('\r') {
        at - 1
    } else {
        at
    }
}

/// `by` lines down (up when negative) from `at`, at `column` or `at`'s own. Returns where
/// and the column to keep.
pub fn vertical(b: &Buffer, at: usize, by: isize, column: Option<usize>) -> (usize, usize) {
    vertical_folded(b, at, by, column, &[])
}

/// `vertical`, stepping over the lines that closed folds hide: going down past a fold, and up
/// onto the line it's shown on.
pub fn vertical_folded(
    b: &Buffer,
    at: usize,
    by: isize,
    column: Option<usize>,
    hidden: &[(usize, usize)],
) -> (usize, usize) {
    let mut line = b.line_of(at);
    let column = column.unwrap_or(at - b.line_start(line));
    for _ in 0..by.unsigned_abs() {
        let next = step_line(b, line, by > 0, hidden);
        if next == line {
            break;
        }
        line = next;
    }
    let to = (b.line_start(line) + column).min(line_max(b, line));
    (to, column)
}

/// The line shown after `line`, or before it, past what closed folds hide.
fn step_line(b: &Buffer, line: usize, down: bool, hidden: &[(usize, usize)]) -> usize {
    if down {
        let past = hidden
            .iter()
            .find(|&&(s, _)| s == line)
            .map_or(line, |&(_, e)| e);
        (past + 1).min(b.last_line())
    } else {
        let up = line.saturating_sub(1);
        hidden
            .iter()
            .find(|&&(s, e)| s < up && up <= e)
            .map_or(up, |&(s, _)| s)
    }
}

/// `vertical_folded` by screen rows of lines wrapped at `width` columns: within a line's rows,
/// then onto the next line's first row or the last row of the one before. `column` is the
/// column within a row to keep.
pub fn vertical_wrapped(
    b: &Buffer,
    at: usize,
    by: isize,
    column: Option<usize>,
    hidden: &[(usize, usize)],
    width: usize,
) -> (usize, usize) {
    let mut line = b.line_of(at);
    let mut starts = wrap::row_starts(b, line, width);
    let (mut row, here) = wrap::place(&starts, wrap::column(b, at));
    let column = column.unwrap_or(here);
    for _ in 0..by.unsigned_abs() {
        if by > 0 && row + 1 < starts.len() {
            row += 1;
        } else if by < 0 && row > 0 {
            row -= 1;
        } else {
            let next = step_line(b, line, by > 0, hidden);
            if next == line {
                break;
            }
            line = next;
            starts = wrap::row_starts(b, line, width);
            row = if by > 0 { 0 } else { starts.len() - 1 };
        }
    }
    // The row's last column, short of where the next row starts.
    let end = starts
        .get(row + 1)
        .map_or(usize::MAX, |&s| s.saturating_sub(1));
    let col = (starts[row] + column).min(end.max(starts[row]));
    let to = wrap::char_at(b, line, col).min(line_max(b, line));
    (to, column)
}

pub fn first_non_blank(b: &Buffer, line: usize) -> usize {
    b.line_start(line) + b.indent(line).chars().count()
}

/// Where Ctrl-w deletes back to from the gap `at`: past spaces, then a word or a run of
/// punctuation.
pub fn word_back_from(b: &Buffer, at: usize) -> usize {
    let start = b.line_start(b.line_of(at));
    let mut i = at;
    while i > start && b.char(i - 1).is_some_and(|c| c == ' ' || c == '\t') {
        i -= 1;
    }
    let kind = b.char(i.saturating_sub(1)).map(class);
    while i > start && b.char(i - 1).map(class) == kind {
        i -= 1;
    }
    i
}

/// One level of indent: a tab when the file indents with tabs, else the step its space
/// indents most often grow by after a line that opens a block, else after any line, else
/// the language's usual width. Steps after openers come first so that aligned text, such
/// as a string's lines, can't outvote the code's own blocks.
pub fn indent_unit(b: &Buffer) -> String {
    let mut after_open = [0usize; 9];
    let mut any = [0usize; 9];
    let mut last: Option<(usize, bool)> = None;
    for line in 0..=b.last_line() {
        let indent = b.indent(line);
        if indent.starts_with('\t') {
            return "\t".into();
        }
        let (start, end) = (b.line_start(line), b.line_end(line));
        if end == start + indent.chars().count() {
            continue;
        }
        let width = indent.chars().count();
        if let Some((prev, opens)) = last
            && width > prev
            && width - prev < any.len()
        {
            any[width - prev] += 1;
            if opens {
                after_open[width - prev] += 1;
            }
        }
        let text = b.slice(start, end);
        let text = text.trim_end();
        let opens = text.ends_with(['{', '(', '[', ':', '=']) || text.ends_with("=>");
        last = Some((width, opens));
    }
    let found = |steps: &[usize; 9]| {
        [2, 4, 8, 3]
            .into_iter()
            .filter(|&w| steps[w] > 0)
            .max_by_key(|&w| (steps[w], usize::from(w == 4)))
    };
    let width = found(&after_open)
        .or_else(|| found(&any))
        .unwrap_or_else(|| default_width(&b.name));
    " ".repeat(width)
}

/// The indent width a language's code usually has.
fn default_width(name: &str) -> usize {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "json" | "yaml" | "yml" | "html" | "css"
        | "scss" | "md" | "roc" | "nix" | "rb" | "lua" => 2,
        _ => 4,
    }
}

/// The display width of an indent: tabs to the next multiple of `tab`.
pub fn indent_width(indent: &str, tab: usize) -> usize {
    indent.chars().fold(0, |w, c| {
        if c == '\t' {
            w / tab * tab + tab
        } else {
            w + 1
        }
    })
}

/// What a char counts as, for word motions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Space,
    Eol,
    Word,
    Punct,
}

pub fn class(c: char) -> Class {
    match c {
        '\n' | '\r' => Class::Eol,
        c if c.is_whitespace() => Class::Space,
        c if c.is_alphanumeric() || c == '_' => Class::Word,
        _ => Class::Punct,
    }
}

/// What a char counts as for WORD motions, which only split at spaces.
fn class_big(c: char) -> Class {
    match class(c) {
        Class::Punct => Class::Word,
        other => other,
    }
}

fn class_at(b: &Buffer, i: usize, big: bool) -> Class {
    let c = b.char(i).unwrap_or('\n');
    if big { class_big(c) } else { class(c) }
}

/// `w`: from `at` to just before the next word's start, as `(anchor, head)`.
pub fn next_word_start(b: &Buffer, at: usize, big: bool) -> (usize, usize) {
    let n = b.len();
    if n == 0 {
        return (0, 0);
    }
    let cls = |i| class_at(b, i, big);
    let mut start = at;
    if at + 1 < n && cls(at) != cls(at + 1) {
        start = at + 1;
    }
    let mut i = start;
    while i < n && cls(i) == Class::Eol {
        i += 1;
        start = i;
    }
    if i >= n {
        return (at, at);
    }
    let kind = cls(i);
    while i < n && cls(i) == kind {
        i += 1;
    }
    while i < n && cls(i) == Class::Space {
        i += 1;
    }
    (start, i - 1)
}

/// `e`: from `at` to the end of the next word, as `(anchor, head)`.
pub fn next_word_end(b: &Buffer, at: usize, big: bool) -> (usize, usize) {
    let n = b.len();
    if n == 0 {
        return (0, 0);
    }
    let cls = |i| class_at(b, i, big);
    let mut start = at;
    if at + 1 < n && cls(at) != cls(at + 1) {
        start = at + 1;
    }
    let mut i = start;
    while i < n && matches!(cls(i), Class::Space | Class::Eol) {
        i += 1;
    }
    if i >= n {
        return (at, at);
    }
    let kind = cls(i);
    while i + 1 < n && cls(i + 1) == kind {
        i += 1;
    }
    (start, i)
}

/// `b`: from `at` back to the start of the word before, as `(anchor, head)`.
pub fn prev_word_start(b: &Buffer, at: usize, big: bool) -> (usize, usize) {
    if at == 0 {
        return (0, 0);
    }
    let cls = |i| class_at(b, i, big);
    let mut start = at;
    if cls(at) != cls(at - 1) {
        start = at - 1;
    }
    let mut i = start;
    while i > 0 && matches!(cls(i), Class::Space | Class::Eol) {
        i -= 1;
    }
    let kind = cls(i);
    while i > 0 && cls(i - 1) == kind {
        i -= 1;
    }
    (start, i)
}

/// `f` `t` `F` `T`: where `c` is after `at` or before it anywhere in the text, on it or next
/// to it.
pub fn find_char(b: &Buffer, at: usize, c: char, forward: bool, till: bool) -> Option<usize> {
    let to = if forward {
        let from = at + 1 + usize::from(till);
        let i = (from..b.len()).find(|&i| b.char(i) == Some(c))?;
        if till { i - 1 } else { i }
    } else {
        let to = at.saturating_sub(usize::from(till));
        let i = (0..to).rev().find(|&i| b.char(i) == Some(c))?;
        if till { i + 1 } else { i }
    };
    Some(off_crlf(b, to))
}

/// `x`: the selection's lines, newline and all, or one line more when it's that already.
pub fn line_select(b: &Buffer, from: usize, to: usize) -> (usize, usize) {
    let first = b.line_of(from);
    let last = b.line_of(to);
    let end_of = |line| b.line_end(line).min(b.last_char());
    let whole = from == b.line_start(first) && to == end_of(last);
    let last = if whole && last < b.last_line() {
        last + 1
    } else {
        last
    };
    (b.line_start(first), end_of(last))
}

/// The next match of `needle` after `at`, or before it going back, wrapping around, as
/// `(start, end)` with `end` past it. Matching ignores case unless `needle` has a capital.
pub fn search(b: &Buffer, at: usize, needle: &str, forward: bool) -> Option<(usize, usize)> {
    let fold = !needle.chars().any(char::is_uppercase);
    let norm = |c: char| {
        if fold {
            c.to_lowercase().next().unwrap_or(c)
        } else {
            c
        }
    };
    let hay: Vec<char> = b.text.chars().map(norm).collect();
    let pat: Vec<char> = needle.chars().map(norm).collect();
    if pat.is_empty() || pat.len() > hay.len() {
        return None;
    }
    let last = hay.len() - pat.len();
    let hit = |i: usize| hay[i..i + pat.len()] == pat[..];
    let found = if forward {
        (at + 1..=last).chain(0..=at.min(last)).find(|&i| hit(i))
    } else {
        (0..at.min(last + 1))
            .rev()
            .chain((at.min(last)..=last).rev())
            .find(|&i| hit(i))
    };
    found.map(|i| (i, i + pat.len()))
}
