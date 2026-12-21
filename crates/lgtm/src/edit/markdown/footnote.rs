//! Footnotes: from a reference to its note and back.

use super::{Edit, Lines, change, len};

/// A footnote note's label, when `line` starts one.
fn note_label(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("[^")?;
    let (label, after) = rest.split_once(']')?;
    (after.starts_with(':') && !label.is_empty() && !label.contains(char::is_whitespace))
        .then_some(label)
}

/// The footnote references in `line`: their labels and char spans.
fn refs(line: &str) -> Vec<(String, usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '['
            && chars[i + 1] == '^'
            && let Some(close) = chars[i + 2..].iter().position(|c| *c == ']')
        {
            let label: String = chars[i + 2..i + 2 + close].iter().collect();
            let end = i + 3 + close;
            if !label.is_empty()
                && !label.contains(char::is_whitespace)
                && chars.get(end) != Some(&':')
            {
                out.push((label, i, end));
            }
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

pub(super) fn footnote(text: &str, at: usize) -> Option<Edit> {
    let lines = Lines::new(text);
    let l = lines.of(at);
    let line = lines.get(l);
    let col = at - lines.starts[l];
    if let Some(label) = note_label(&line) {
        for n in 0..lines.text.len() {
            if let Some(&(_, _, end)) = refs(&lines.get(n)).iter().find(|r| r.0 == label) {
                return Some(Edit {
                    changes: vec![],
                    cursor: lines.starts[n] + end,
                });
            }
        }
        return None;
    }
    let (label, number) = match refs(&line)
        .into_iter()
        .find(|(_, from, to)| (*from..=*to).contains(&col))
    {
        Some((label, ..)) => (label, None),
        None => {
            let chars: Vec<char> = line.chars().collect();
            let bare = col >= 2 && chars[col - 2] == '[' && chars[col - 1] == '^';
            if !bare || chars.get(col) == Some(&']') {
                return None;
            }
            let next =
                (0..lines.text.len())
                    .flat_map(|n| refs(&lines.get(n)))
                    .filter_map(|(label, ..)| label.parse::<u64>().ok())
                    .chain((0..lines.text.len()).filter_map(|n| {
                        note_label(&lines.get(n)).and_then(|l| l.parse::<u64>().ok())
                    }))
                    .max()
                    .unwrap_or(0)
                    + 1;
            (next.to_string(), Some(next))
        }
    };
    for n in 0..lines.text.len() {
        let note = lines.get(n);
        if note_label(&note) == Some(label.as_str()) {
            let head = len(&label) + 4;
            let skip = note.chars().skip(head).take_while(|c| *c == ' ').count();
            return Some(Edit {
                changes: vec![],
                cursor: lines.starts[n] + head + skip,
            });
        }
    }
    // A new note at the bottom, after a blank line unless it follows other notes.
    let mut changes = vec![];
    let mut grew = 0;
    if let Some(n) = number {
        let fill = format!("{n}]");
        grew += len(&fill);
        changes.push(change(at, at, fill));
    }
    let ends_newline = text.ends_with('\n');
    let mut last = lines.text.len() - 1;
    if ends_newline && last > 0 {
        last -= 1;
    }
    let after_note = note_label(&lines.get(last)).is_some();
    let mut note = String::new();
    if !ends_newline && lines.len > 0 {
        note.push('\n');
    }
    if !after_note && lines.len > 0 && !lines.get(last).trim().is_empty() {
        note.push('\n');
    }
    note.push_str(&format!("[^{label}]: "));
    let cursor = lines.len + grew + len(&note);
    if ends_newline {
        note.push('\n');
    }
    changes.push(change(lines.len, lines.len, note));
    Some(Edit { changes, cursor })
}
