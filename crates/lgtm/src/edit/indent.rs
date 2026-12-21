//! The indent a new line gets.

use lgtm_core::syntax::editing;

use super::buffer::Buffer;
use super::comment;
use super::motion;
use super::wrap::TAB;

/// A line break at the gap `at`: the new line's indent, and when the break goes between a
/// pair like `{}`, the indent of the line the closer moves to.
pub fn line_break(b: &Buffer, at: usize) -> (String, Option<String>) {
    let line = b.line_of(at);
    if let Some(indent) = blank_indent(b, line) {
        return (indent, None);
    }
    let start = b.line_start(line);
    // Not more indent than the cursor is into the line.
    let base: String = b.indent(line).chars().take(at - start).collect();
    let before = b.slice(start, at);
    let after = b.slice(at, b.line_end(line));
    let bracket = before.trim_end().ends_with(['{', '[', '(']);
    let opens = bracket || {
        let text = b.text.to_string();
        editing::opens(&b.name, &text, b.text.char_to_byte(at))
    };
    if !opens {
        return (base, None);
    }
    let indent = format!("{base}{}", motion::indent_unit(b));
    let closes = after.trim_start().starts_with([')', ']', '}']);
    (indent, closes.then_some(base))
}

/// The indent a blank `line` stands for, having lost its own: what a break at the end of
/// the last line above with text would give. None when `line` has text, or none is above.
pub fn blank_indent(b: &Buffer, line: usize) -> Option<String> {
    if !is_blank(b, line) {
        return None;
    }
    let above = (0..line).rev().find(|&l| !is_blank(b, l))?;
    Some(line_break(b, b.line_end(above)).0)
}

fn is_blank(b: &Buffer, line: usize) -> bool {
    b.slice(b.line_start(line), b.line_end(line))
        .chars()
        .all(|c| c == ' ' || c == '\t')
}

/// Breaks the line at the gap `at`, indenting the new line, and returns where typing goes.
/// Spaces after the gap go. A break after a line comment's text carries the comment on.
pub fn break_line(b: &mut Buffer, at: usize) -> usize {
    let line = b.line_of(at);
    let typed = !b.slice(b.line_start(line), at).trim().is_empty();
    let (indent, closer) = match typed.then(|| comment::carried(b, line)).flatten() {
        Some(carried) => (carried, None),
        None => line_break(b, at),
    };
    // A line left with only its indent loses it.
    let at = match clear_blank(b, b.line_of(at)) {
        Some(start) => start,
        None => at,
    };
    let end = b.line_end(b.line_of(at));
    let spaces = b
        .slice(at, end)
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .count();
    b.remove(at, at + spaces);
    let mut text = format!("\n{indent}");
    let cursor = at + text.chars().count();
    if let Some(base) = closer {
        text.push_str(&format!("\n{base}"));
    }
    b.insert(at, &text);
    cursor
}

/// Takes the spaces and tabs off `line` when that's all it has. Returns its start then.
pub fn clear_blank(b: &mut Buffer, line: usize) -> Option<usize> {
    let start = b.line_start(line);
    let end = b.line_end(line);
    let blank = end > start && b.slice(start, end).chars().all(|c| c == ' ' || c == '\t');
    blank.then(|| {
        b.remove(start, end);
        start
    })
}

/// The display column of the gap `at` on its line.
fn column(b: &Buffer, at: usize) -> usize {
    let start = b.line_start(b.line_of(at));
    motion::indent_width(&b.slice(start, at), TAB)
}

/// What Tab types at the gap `at`: a tab in a file indented with tabs, else spaces to the
/// next multiple of the indent.
pub fn tab(b: &Buffer, at: usize) -> String {
    let unit = motion::indent_unit(b);
    if unit == "\t" {
        return unit;
    }
    let width = unit.len();
    " ".repeat(width - column(b, at) % width)
}

/// Where backspace at the gap `at` deletes back to: the previous multiple of the indent
/// inside a line's leading spaces, else one char.
pub fn backspace_to(b: &Buffer, at: usize) -> usize {
    let start = b.line_start(b.line_of(at));
    let before = b.slice(start, at);
    let unit = motion::indent_unit(b);
    if at == start || unit == "\t" || !before.chars().all(|c| c == ' ') {
        return at - 1;
    }
    let width = unit.len();
    let col = before.chars().count();
    start + (col - 1) / width * width
}

/// `text` reindented to paste at the gap `at`: lines after the first take the indent at the
/// gap, keeping their indent relative to each other.
pub fn pasted(b: &Buffer, at: usize, text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let blank = |s: &str| s.trim().is_empty();
    let lead = |s: &str| s.chars().take_while(|c| *c == ' ' || *c == '\t').count();
    let rest: Vec<&str> = lines[1..].iter().copied().filter(|l| !blank(l)).collect();
    let Some(min) = rest.iter().map(|l| lead(l)).min() else {
        return text.to_string();
    };
    let first = lines[0];
    // A first line copied from its first non-blank has lost its indent; a closing line at
    // the least indent shows the rest still has it.
    let closes = rest
        .last()
        .is_some_and(|l| lead(l) == min && l.trim_start().starts_with(['}', ')', ']']));
    let base = if blank(first) || closes {
        min
    } else {
        lead(first).min(min)
    };
    let line = b.line_of(at);
    let start = b.line_start(line);
    let target: String = b.indent(line).chars().take(at - start).collect();
    let in_indent = b.slice(start, at).chars().all(|c| c == ' ' || c == '\t');
    let skip = if in_indent { lead(first).min(base) } else { 0 };
    let mut out: String = first.chars().skip(skip).collect();
    for (i, l) in lines.iter().enumerate().skip(1) {
        out.push('\n');
        // The last line also carries what was after the gap.
        if !blank(l) || i == lines.len() - 1 {
            out.push_str(&target);
            out.extend(l.chars().skip(base));
        }
    }
    out
}
