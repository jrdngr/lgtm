//! The indent a new line gets.

use lgtm_core::syntax::editing;

use super::buffer::Buffer;
use super::motion;
use super::wrap::TAB;

/// A line break at the gap `at`: the new line's indent, and when the break goes between a
/// pair like `{}`, the indent of the line the closer moves to.
pub fn line_break(b: &Buffer, at: usize) -> (String, Option<String>) {
    let line = b.line_of(at);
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

/// Breaks the line at the gap `at`, indenting the new line, and returns where typing goes.
/// Spaces after the gap go.
pub fn break_line(b: &mut Buffer, at: usize) -> usize {
    let (indent, closer) = line_break(b, at);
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
