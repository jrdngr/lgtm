//! The labels rustc puts under the code a problem is about, read out of the text it printed,
//! which rust-analyzer hands over with each problem, and drawn the same way under the
//! cursor's line.

use std::path::Path;

use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::edit::buffer::Buffer;
use crate::tui::paint::Canvas;
use crate::tui::review::wrap::wrap;
use crate::tui::theme::{self, ACCENT, PANEL};

/// Marks under the code from `from` up to `to`, with what rustc said about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub from: usize,
    pub to: usize,
    pub text: String,
    /// The problem's own code, not code one of its notes points at.
    pub main: bool,
    /// Drawn with `^`, as what its part of the message is about, else `-`.
    pub caret: bool,
}

/// The labels in `rendered` on code in `path`, whose text is `b`. Labels on code that
/// doesn't match `b` any more, or spanning lines, are left out.
pub fn parse(rendered: &str, path: &Path, b: &Buffer) -> Vec<Label> {
    let mut out: Vec<Label> = Vec::new();
    let mut section = 0usize;
    let mut here = false;
    let lines: Vec<&str> = rendered.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        i += 1;
        if !l.is_empty() && !l.starts_with(' ') && !l.starts_with('.') {
            if !out.is_empty() || i > 1 {
                section += 1;
            }
            continue;
        }
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix("--> ").or_else(|| t.strip_prefix("::: ")) {
            here = same_file(rest, path);
            continue;
        }
        let Some((num, bar, code)) = source_line(l) else {
            continue;
        };
        let mut rows = Vec::new();
        while let Some(row) = lines.get(i).and_then(|r| annotation(r, bar)) {
            rows.push(row);
            i += 1;
        }
        if !here || num == 0 || num > b.last_line() + 1 {
            continue;
        }
        let line = num - 1;
        if expand(&line_text(b, line)).trim_end() != code.trim_end() {
            continue;
        }
        for (col, len, text, caret) in marks(&rows) {
            let (Some(from), Some(to)) = (char_at(b, line, col), char_at(b, line, col + len))
            else {
                continue;
            };
            if out.iter().any(|o| o.from == from && o.to == to) {
                continue;
            }
            out.push(Label {
                from,
                to,
                text,
                main: section == 0 && caret,
                caret,
            });
        }
    }
    out
}

/// Whether `loc`, rustc's `path:line:col`, names `path`.
fn same_file(loc: &str, path: &Path) -> bool {
    let mut parts = loc.rsplitn(3, ':');
    let (_, _, file) = (parts.next(), parts.next(), parts.next());
    file.is_some_and(|f| path.ends_with(f))
}

/// A line of code in a snippet: its number, where its bar is and the code after it.
fn source_line(l: &str) -> Option<(usize, usize, &str)> {
    let bar = l.find(" |")? + 1;
    let num = l[..bar].trim();
    if num.is_empty() || !num.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let code = l.get(bar + 2..).unwrap_or("");
    Some((num.parse().ok()?, bar, code))
}

/// The marks under a line of code, after its bar at `bar`.
fn annotation(l: &str, bar: usize) -> Option<&str> {
    (l.get(..bar)?.trim().is_empty() && l[bar..].starts_with('|'))
        .then(|| l.get(bar + 2..).unwrap_or(""))
        .filter(|r| !r.trim().is_empty())
}

/// Each run of `^` or `-` on the first row, as its column, length, label and whether it's
/// `^`. A run's label follows it on the first row, else starts at its column on a later one.
fn marks(rows: &[&str]) -> Vec<(usize, usize, String, bool)> {
    let Some(first) = rows.first() else {
        return vec![];
    };
    let chars: Vec<char> = first.chars().collect();
    let mut runs = Vec::new();
    let mut c = 0;
    while c < chars.len() {
        let ch = chars[c];
        if ch == '^' || ch == '-' {
            let start = c;
            while c < chars.len() && chars[c] == ch {
                c += 1;
            }
            runs.push((start, c - start, String::new(), ch == '^'));
        } else if ch == ' ' {
            c += 1;
        } else {
            break;
        }
    }
    if runs.is_empty() || chars[..c].iter().any(|ch| !matches!(ch, '^' | '-' | ' ')) {
        return vec![];
    }
    if let Some(last) = runs.last_mut() {
        last.2 = chars[c..].iter().collect::<String>().trim().to_string();
    }
    for row in &rows[1..] {
        let row: Vec<char> = row.chars().collect();
        for run in runs.iter_mut().filter(|r| r.2.is_empty()) {
            if let Some(&ch) = row.get(run.0)
                && ch != '|'
                && ch != ' '
            {
                run.2 = row[run.0..].iter().collect::<String>().trim().to_string();
            }
        }
    }
    runs
}

fn line_text(b: &Buffer, line: usize) -> String {
    b.slice(b.line_start(line), b.line_end(line))
}

/// rustc's tabs are four spaces.
fn expand(s: &str) -> String {
    s.replace('\t', "    ")
}

/// The char at display column `col` of `line`, or the line's end just after its last.
fn char_at(b: &Buffer, line: usize, col: usize) -> Option<usize> {
    let start = b.line_start(line);
    let mut w = 0;
    for (i, ch) in line_text(b, line).chars().enumerate() {
        if w == col {
            return Some(start + i);
        }
        w += if ch == '\t' { 4 } else { 1 };
        if w > col {
            return None;
        }
    }
    (w == col).then(|| b.line_end(line))
}

/// Draws `labels` hanging under their code at `xs` on row `y`, rustc's way, then `message`
/// under them, over the text in `body`. False when they don't fit below.
pub fn draw(
    c: &mut Canvas,
    body: Rect,
    y: u16,
    labels: &[(u16, u16, &Label)],
    message: &str,
    fg: Color,
) -> bool {
    let mut runs: Vec<(u16, u16, &Label)> = labels.to_vec();
    runs.sort_by_key(|r| r.0);
    let Some(&(left, _, _)) = runs.first() else {
        return false;
    };
    let right = body.right().saturating_sub(1);
    let color = |l: &Label| if l.main { fg } else { ACCENT };
    // Rows of (x, text, color).
    let mut rows: Vec<Vec<(u16, String, Color)>> = Vec::new();
    let mut first: Vec<(u16, String, Color)> = runs
        .iter()
        .map(|&(x, w, l)| {
            let mark = if l.caret { '^' } else { '-' };
            (x, mark.to_string().repeat(w.max(1) as usize), color(l))
        })
        .collect();
    let bars = |n: usize| -> Vec<(u16, String, Color)> {
        runs[..n]
            .iter()
            .filter(|r| !r.2.text.is_empty())
            .map(|&(x, _, l)| (x, "|".to_string(), color(l)))
            .collect()
    };
    let n = runs.len();
    let (lx, lw, last) = runs[n - 1];
    let after = lx + lw.max(1) + 1;
    let mut rest = n;
    if !last.text.is_empty() && right > after + 8 {
        let lines = wrap(&last.text, (right - after) as usize);
        for (i, t) in lines.into_iter().enumerate() {
            if i == 0 {
                first.push((after, t, color(last)));
                rows.push(std::mem::take(&mut first));
            } else {
                let mut row = bars(n - 1);
                row.push((after, t, color(last)));
                rows.push(row);
            }
        }
        rest = n - 1;
    } else {
        rows.push(std::mem::take(&mut first));
    }
    for i in (0..rest).rev() {
        let (x, _, l) = runs[i];
        if l.text.is_empty() || right <= x + 8 {
            continue;
        }
        for t in wrap(&l.text, (right - x) as usize) {
            let mut row = bars(i);
            row.push((x, t, color(l)));
            rows.push(row);
        }
    }
    rows.push(vec![]);
    if right > left + 8 {
        for t in message
            .trim_end()
            .lines()
            .flat_map(|m| wrap(m, (right - left) as usize))
        {
            rows.push(vec![(left, t, fg)]);
        }
    }
    if y + 1 + rows.len() as u16 > body.bottom() {
        return false;
    }
    let x0 = left.saturating_sub(1).max(body.x);
    for (i, row) in rows.iter().enumerate() {
        let ry = y + 1 + i as u16;
        c.fill(x0, ry, right - x0, PANEL);
        for (x, t, col) in row {
            c.put(*x, ry, t, theme::fg(*col).bg(PANEL));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::spec::buffer_named;

    const RENDERED: &str = "error[E0277]: a value of type `u32` cannot be made by summing an iterator over elements of type `&u64`
    --> src/main.rs:2:30
     |
   2 |     let sum: u32 = v.iter().sum();
     |                             ^^^ value of type `u32` cannot be made by summing
     |
     = help: the trait `Sum<&u64>` is not implemented for `u32`
help: `u32` implements trait `Sum<A>`
    --> /rust/library/core/src/iter/traits/accum.rs:50:9
     |
  50 |         impl Sum for $a {
     |         ^^^^^^^^^^^^^^^ `Sum`
note: the method call chain might not have had the expected associated types
    --> src/main.rs:2:21
     |
   2 |     let sum: u32 = v.iter().sum();
     |                    - ^^^^^^ `Iterator::Item` is `&u64` here
     |                    |
     |                    this expression has type `Vec<u64>`
";

    #[test]
    fn rustcs_labels_land_on_the_code_they_point_at() {
        let text = "fn f(v: Vec<u64>) {\n    let sum: u32 = v.iter().sum();\n}\n";
        let b = buffer_named(text, "main.rs");
        let got: Vec<(String, String, bool)> = parse(RENDERED, Path::new("/w/src/main.rs"), &b)
            .into_iter()
            .map(|l| (b.slice(l.from, l.to), l.text, l.main))
            .collect();
        let s = |a: &str, t: &str, m| (a.to_string(), t.to_string(), m);
        assert_eq!(
            got,
            [
                s("sum", "value of type `u32` cannot be made by summing", true),
                s("v", "this expression has type `Vec<u64>`", false),
                s("iter()", "`Iterator::Item` is `&u64` here", false),
            ]
        );
    }

    #[test]
    fn labels_on_changed_code_or_other_files_are_left_out() {
        let b = buffer_named(
            "fn f(v: Vec<u64>) {\n    let s: u32 = v.iter().sum();\n}\n",
            "main.rs",
        );
        assert!(parse(RENDERED, Path::new("/w/src/main.rs"), &b).is_empty());
        let b = buffer_named(
            "fn f(v: Vec<u64>) {\n    let sum: u32 = v.iter().sum();\n}\n",
            "lib.rs",
        );
        assert!(parse(RENDERED, Path::new("/w/src/lib.rs"), &b).is_empty());
    }
}
