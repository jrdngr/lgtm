//! A table's rows: padding cells to their columns, and starting columns and rows.

use super::{Edit, Lines, change, len};

pub(super) fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

pub(super) fn is_delimiter(line: &str) -> bool {
    let t = line.trim();
    is_row(line) && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// A row's cells, as written between its pipes. Escaped pipes stay in their cell.
pub(super) fn cells(line: &str) -> Vec<String> {
    let t = line.trim_start();
    let t = t.strip_prefix('|').unwrap_or(t);
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in t.chars() {
        if c == '|' && !escaped {
            out.push(String::new());
        } else if let Some(cell) = out.last_mut() {
            cell.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    // A closing pipe leaves an empty cell after it.
    if out.len() > 1
        && out.last().is_some_and(|c| c.trim().is_empty())
        && t.trim_end().ends_with('|')
    {
        out.pop();
    }
    out
}

/// How wide a cell's text is. A header cell's spaces count, since they set its column's
/// width; one space each side is the pipe's padding.
pub(super) fn width(cell: &str, header: bool) -> usize {
    let text = len(cell.trim());
    if !header {
        return text;
    }
    let mut w = len(cell);
    if cell.starts_with(' ') {
        w -= 1;
    }
    if cell.ends_with(' ') && w > 0 {
        w -= 1;
    }
    w.max(text)
}

/// A delimiter cell's alignment colons: left, right.
fn align(cell: &str) -> (bool, bool) {
    let t = cell.trim();
    (t.starts_with(':'), t.len() > 1 && t.ends_with(':'))
}

pub(super) fn table(text: &str, at: usize) -> Option<Edit> {
    let lines = Lines::new(text);
    let l = lines.of(at);
    let line = lines.get(l);
    if !is_row(&line) {
        return None;
    }
    let col = at - lines.starts[l];
    let mut first = l;
    while first > 0 && is_row(&lines.get(first - 1)) {
        first -= 1;
    }
    let mut last = l;
    while last + 1 < lines.text.len() && is_row(&lines.get(last + 1)) {
        last += 1;
    }
    // The cell the cursor is in.
    let before: String = line.chars().take(col).collect();
    let cell = cells(&before).len() - 1;
    let delimited = first < last && is_delimiter(&lines.get(first + 1));
    if !delimited {
        let pad = if before.ends_with(' ') { "| " } else { " | " };
        return Some(Edit {
            changes: vec![change(at, at, pad)],
            cursor: at + len(pad),
        });
    }
    let indent: String = lines.get(first).chars().take_while(|c| *c == ' ').collect();
    let mut rows: Vec<Vec<String>> = (first..=last).map(|n| cells(&lines.get(n))).collect();
    let columns = rows[0].len();
    let row = l - first;
    if row == 1 {
        return None;
    }
    let at_end = cell + 1 >= columns.max(rows[row].len());
    if !at_end {
        while rows[row].len() < cell + 2 {
            rows[row].push(String::new());
        }
    }
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..count)
        .map(|c| {
            rows.iter()
                .enumerate()
                .filter(|(r, _)| *r != 1)
                .filter_map(|(r, cells)| cells.get(c).map(|cell| width(cell, r == 0)))
                .max()
                .unwrap_or(0)
                .max(3)
        })
        .collect();
    let aligns: Vec<(bool, bool)> = (0..count)
        .map(|c| rows[1].get(c).map(|c| align(c)).unwrap_or((false, false)))
        .collect();
    let mut out = String::new();
    let mut cursor = None;
    for (r, cells) in rows.iter().enumerate() {
        if r > 0 {
            out.push('\n');
        }
        out.push_str(&indent);
        out.push('|');
        let n = if r == 1 {
            count.max(cells.len())
        } else {
            cells.len()
        };
        for c in 0..n {
            let w = widths[c];
            if r == 1 {
                let (left, right) = aligns[c];
                let dashes = w - usize::from(left) - usize::from(right);
                out.push(' ');
                if left {
                    out.push(':');
                }
                out.push_str(&"-".repeat(dashes));
                if right {
                    out.push(':');
                }
                out.push_str(" |");
                continue;
            }
            out.push(' ');
            let t = cells[c].trim();
            if r == row && c == cell + 1 {
                cursor = Some(len(&out));
                // The cell just started stays open to type into.
                if t.is_empty() && c + 1 == cells.len() {
                    break;
                }
            }
            out.push_str(t);
            out.push_str(&" ".repeat(w - len(t)));
            out.push_str(" |");
        }
        if r == row && cursor.is_none() {
            // The last cell: a new row to type into.
            out.push('\n');
            out.push_str(&indent);
            out.push_str("| ");
            cursor = Some(len(&out));
        }
    }
    let from = lines.starts[first];
    Some(Edit {
        changes: vec![change(from, lines.end(last), out)],
        cursor: from + cursor.unwrap_or(0),
    })
}
