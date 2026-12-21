//! Markdown editing: lists and quotes that go on at Enter, ordered lists that keep their
//! numbers, checkboxes, and the smart key for tables and footnotes. Offsets are in chars.

mod footnote;
mod table;
#[cfg(test)]
mod tests;

use footnote::footnote;
use table::{cells, is_delimiter, is_row, table, width};

/// Whether `name` is a markdown file.
pub fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".md", ".markdown", ".mdx"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Text that replaces chars `from..to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub text: String,
}

/// Changes that don't overlap, in order, and where the cursor goes once they're made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub changes: Vec<Change>,
    pub cursor: usize,
}

#[cfg(test)]
impl Edit {
    /// `text` with the changes made.
    pub fn apply(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut at = 0;
        for c in &self.changes {
            out.extend(&chars[at..c.from]);
            out.push_str(&c.text);
            at = c.to;
        }
        out.extend(&chars[at..]);
        out
    }
}

fn change(from: usize, to: usize, text: impl Into<String>) -> Change {
    Change {
        from,
        to,
        text: text.into(),
    }
}

/// The text's lines, without their newlines, and where each starts.
struct Lines {
    text: Vec<Vec<char>>,
    starts: Vec<usize>,
    len: usize,
}

impl Lines {
    fn new(text: &str) -> Self {
        let mut lines = Lines {
            text: vec![vec![]],
            starts: vec![0],
            len: 0,
        };
        for c in text.chars() {
            lines.len += 1;
            if c == '\n' {
                lines.text.push(vec![]);
                lines.starts.push(lines.len);
            } else if let Some(l) = lines.text.last_mut() {
                l.push(c);
            }
        }
        lines
    }

    fn of(&self, at: usize) -> usize {
        self.starts.partition_point(|&s| s <= at).saturating_sub(1)
    }

    fn get(&self, line: usize) -> String {
        self.text[line].iter().collect()
    }

    fn end(&self, line: usize) -> usize {
        self.starts[line] + self.text[line].len()
    }
}

fn len(s: &str) -> usize {
    s.chars().count()
}

/// A list item's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Bullet(char),
    Number(u64, char),
    Letter(char, char),
}

impl Marker {
    fn next(self) -> Marker {
        match self {
            Marker::Bullet(_) => self,
            Marker::Number(n, d) => Marker::Number(n + 1, d),
            Marker::Letter(c, d) if c != 'z' && c != 'Z' => {
                Marker::Letter((c as u8 + 1) as char, d)
            }
            Marker::Letter(..) => self,
        }
    }

    /// Whether `other` is in the same ordered list as this.
    fn same_kind(self, other: Marker) -> bool {
        match (self, other) {
            (Marker::Number(_, a), Marker::Number(_, b)) => a == b,
            (Marker::Letter(x, a), Marker::Letter(y, b)) => {
                a == b && x.is_ascii_lowercase() == y.is_ascii_lowercase()
            }
            _ => false,
        }
    }

    fn text(self) -> String {
        match self {
            Marker::Bullet(c) => c.to_string(),
            Marker::Number(n, d) => format!("{n}{d}"),
            Marker::Letter(c, d) => format!("{c}{d}"),
        }
    }
}

/// A list item's line, split up.
struct Item {
    indent: String,
    marker: Marker,
    /// Where the marker ends.
    marker_end: usize,
    gap: String,
    /// The checkbox's mark, ' ' or 'x'.
    check: Option<char>,
    /// Where the item's own text starts.
    body: usize,
}

fn item(line: &str) -> Option<Item> {
    let chars: Vec<char> = line.chars().collect();
    let mut i = chars
        .iter()
        .take_while(|c| **c == ' ' || **c == '\t')
        .count();
    let indent: String = chars[..i].iter().collect();
    let marker = match chars.get(i)? {
        c @ ('-' | '*' | '+') => {
            i += 1;
            Marker::Bullet(*c)
        }
        c if c.is_ascii_digit() => {
            let digits: String = chars[i..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if digits.len() > 9 {
                return None;
            }
            i += digits.len();
            let d = *chars.get(i).filter(|d| matches!(d, '.' | ')'))?;
            i += 1;
            Marker::Number(digits.parse().ok()?, d)
        }
        c if c.is_ascii_alphabetic() => {
            let d = *chars.get(i + 1).filter(|d| matches!(d, '.' | ')'))?;
            i += 2;
            Marker::Letter(*c, d)
        }
        _ => return None,
    };
    let marker_end = i;
    let gap_len = chars[i..].iter().take_while(|c| **c == ' ').count();
    if gap_len == 0 && i < chars.len() {
        return None;
    }
    let gap = " ".repeat(gap_len.max(1));
    i += gap_len;
    let mut check = None;
    if chars.get(i) == Some(&'[')
        && chars.get(i + 2) == Some(&']')
        && matches!(chars.get(i + 3), None | Some(' '))
        && let Some(&m @ (' ' | 'x' | 'X')) = chars.get(i + 1)
    {
        check = Some(if m == ' ' { ' ' } else { 'x' });
        i += 3;
        i += chars[i..].iter().take_while(|c| **c == ' ').count();
    }
    Some(Item {
        indent,
        marker,
        marker_end,
        gap,
        check,
        body: i,
    })
}

/// The `>` marks starting a quote's line, with their spaces.
fn quote_prefix(line: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = line;
    loop {
        let t = rest.trim_start_matches([' ', '\t']);
        let Some(after) = t.strip_prefix('>') else {
            break;
        };
        out.push_str(&rest[..rest.len() - t.len()]);
        out.push('>');
        rest = after;
        if let Some(after) = rest.strip_prefix(' ') {
            out.push(' ');
            rest = after;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Enter at `at`: a list item or quote goes on to a new line with the same marker, the next
/// number or letter, and an empty checkbox where it had one. Enter on an empty one ends the
/// list or quote. Enter at the end of a table row starts a new row, and of a table's header,
/// its delimiter row first.
pub fn enter(text: &str, at: usize) -> Option<Edit> {
    let lines = Lines::new(text);
    let l = lines.of(at);
    let start = lines.starts[l];
    let col = at - start;
    let line = lines.get(l);
    if let Some(it) = item(&line).filter(|it| col >= it.body) {
        if line.chars().skip(it.body).all(char::is_whitespace) {
            return Some(Edit {
                changes: vec![change(start, lines.end(l), "")],
                cursor: start,
            });
        }
        let next = it.marker.next();
        let check = if it.check.is_some() { "[ ] " } else { "" };
        let prefix = format!("{}{}{}{check}", it.indent, next.text(), it.gap);
        let mut changes = vec![change(at, at, format!("\n{prefix}"))];
        changes.extend(renumber_after(&lines, l, &it.indent, next.next(), next));
        return Some(Edit {
            changes,
            cursor: at + 1 + len(&prefix),
        });
    }
    if let Some(prefix) = quote_prefix(&line).filter(|p| col >= len(p)) {
        if line.chars().skip(len(&prefix)).all(char::is_whitespace) {
            return Some(Edit {
                changes: vec![change(start, lines.end(l), "")],
                cursor: start,
            });
        }
        return Some(Edit {
            changes: vec![change(at, at, format!("\n{prefix}"))],
            cursor: at + 1 + len(&prefix),
        });
    }
    if is_row(&line) && col == line.chars().count() {
        let indent: String = line.chars().take_while(|c| *c == ' ').collect();
        let headed = l > 0 && is_row(&lines.get(l - 1));
        let delimited = l + 1 < lines.text.len() && is_delimiter(&lines.get(l + 1));
        let mut insert = String::from("\n");
        if !headed && !delimited {
            let cells = cells(&line);
            let row: Vec<String> = cells
                .iter()
                .map(|c| "-".repeat(width(c, true).max(3)))
                .collect();
            insert.push_str(&format!("{indent}| {} |\n", row.join(" | ")));
        }
        insert.push_str(&format!("{indent}| "));
        return Some(Edit {
            changes: vec![change(at, at, insert.clone())],
            cursor: at + len(&insert),
        });
    }
    None
}

/// Fixes the numbers of the items after line `l` in its ordered list, which has `indent`;
/// the first should be `expect`, and `first` is the marker before them.
fn renumber_after(
    lines: &Lines,
    l: usize,
    indent: &str,
    mut expect: Marker,
    first: Marker,
) -> Vec<Change> {
    let mut changes = vec![];
    if matches!(first, Marker::Bullet(_)) {
        return changes;
    }
    let deeper = |s: &str| {
        let ws: String = s.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        ws.len() > indent.len() && ws.starts_with(indent)
    };
    for n in l + 1..lines.text.len() {
        let line = lines.get(n);
        if line.trim().is_empty() || deeper(&line) {
            continue;
        }
        let Some(it) = item(&line).filter(|it| it.indent == indent && first.same_kind(it.marker))
        else {
            break;
        };
        if it.marker != expect {
            let at = lines.starts[n] + len(&it.indent);
            changes.push(change(at, lines.starts[n] + it.marker_end, expect.text()));
        }
        expect = expect.next();
    }
    changes
}

/// Fixes the numbers of the ordered list the line at `at` is in, from its first item.
pub fn renumber(text: &str, at: usize) -> Option<Edit> {
    let lines = Lines::new(text);
    let mut l = lines.of(at);
    // Up to the item the line belongs to.
    let mut it = loop {
        let line = lines.get(l);
        if let Some(it) = item(&line) {
            break it;
        }
        if l == 0 || !(line.trim().is_empty() || line.starts_with([' ', '\t'])) {
            return None;
        }
        l -= 1;
    };
    // Up to the list's first item.
    let mut n = l;
    while n > 0 {
        n -= 1;
        let line = lines.get(n);
        let ws: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        if line.trim().is_empty() || (ws.len() > it.indent.len() && ws.starts_with(&it.indent)) {
            continue;
        }
        match item(&line) {
            Some(up) if up.indent == it.indent && up.marker.same_kind(it.marker) => {
                l = n;
                it = up;
            }
            _ => break,
        }
    }
    let changes = renumber_after(&lines, l, &it.indent.clone(), it.marker.next(), it.marker);
    (!changes.is_empty()).then_some(Edit {
        changes,
        cursor: at,
    })
}

/// Checks or unchecks the checkbox on `at`'s line, or gives a list item without one an
/// empty one.
pub fn toggle_check(text: &str, at: usize) -> Option<Edit> {
    let lines = Lines::new(text);
    let l = lines.of(at);
    let start = lines.starts[l];
    let it = item(&lines.get(l))?;
    let box_at = start + it.marker_end + len(&it.gap);
    let (c, cursor) = match it.check {
        Some(m) => {
            let mark = if m == ' ' { "x" } else { " " };
            (change(box_at + 1, box_at + 2, mark), at)
        }
        None => {
            let c = change(box_at, box_at, "[ ] ");
            let cursor = if at >= box_at { at + 4 } else { at };
            (c, cursor)
        }
    };
    Some(Edit {
        changes: vec![c],
        cursor,
    })
}

/// The smart key: on a footnote reference, goes to its note, writing one at the bottom
/// when there's none; on a note, goes back to its reference; after a bare `[^`, numbers a
/// new footnote. In a table, lines up the columns and moves to the next cell, adding it.
pub fn smart(text: &str, at: usize) -> Option<Edit> {
    footnote(text, at).or_else(|| table(text, at))
}
