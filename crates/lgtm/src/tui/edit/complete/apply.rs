//! Putting a completion in at every cursor.

use lgtm_lsp::{Item, pos};

use crate::edit::buffer::{Buffer, Sel};
use crate::edit::repeat::Completed;
use crate::tui::edit::code::word_start;

/// Puts `item` in for the word at every cursor, the primary's word starting at `from`, and
/// with `more` the edits it brings elsewhere, like an import. Another cursor takes the same
/// span around it as the primary when its text there is the same, else its own word.
/// A selection's anchor stays on its text when the edits leave it there. Returns what went in
/// at the primary's gap.
pub fn put(b: &mut Buffer, item: &Item, from: usize, enc: pos::Encoding, more: bool) -> Completed {
    let head = b.sel.head;
    let (from, to, text) = match &item.edit {
        Some((range, text)) => {
            let from = pos::to_char(&b.text, range.start, enc).min(head);
            let to = pos::to_char(&b.text, range.end, enc).max(head);
            (from, to, text.as_str())
        }
        None => (from.min(head), head, item.insert.as_str()),
    };
    let replaced = b.slice(from, to);
    let (before, after) = (head - from, to - head);
    let done = Completed {
        before,
        after,
        text: text.to_string(),
    };
    let (sels, main) = b.all();
    let spans: Vec<(usize, usize)> = sels
        .iter()
        .enumerate()
        .map(|(n, s)| {
            let h = s.head;
            let same = h >= before && h + after <= b.len();
            if n == main {
                (from, to)
            } else if same && b.slice(h - before, h + after) == replaced {
                (h - before, h + after)
            } else {
                (word_start(b, h), h)
            }
        })
        .collect();
    let mut edits: Vec<(usize, usize, &str, Option<usize>)> = spans
        .iter()
        .enumerate()
        .map(|(n, &(f, t))| (f, t, text, Some(n)))
        .collect();
    if more {
        for (r, t) in &item.more {
            let start = pos::to_char(&b.text, r.start, enc);
            let end = pos::to_char(&b.text, r.end, enc);
            let (f, t_end) = (start.min(end), start.max(end));
            if spans.iter().all(|&(sf, st)| t_end <= sf || f >= st) {
                edits.push((f, t_end, t.as_str(), None));
            }
        }
    }
    // A span that overlaps one before it is left out, and so is its cursor.
    edits.sort_by_key(|&(f, t, _, _)| (f, t));
    let mut kept: Vec<(usize, usize, &str, Option<usize>)> = vec![];
    for e in edits {
        if kept.last().is_none_or(|k| k.1 <= e.0) {
            kept.push(e);
        }
    }
    for &(f, t, s, _) in kept.iter().rev() {
        b.remove(f, t);
        b.insert(f, s);
    }
    let mut ends = vec![None; sels.len()];
    let mut shift = 0isize;
    for &(f, t, s, cursor) in &kept {
        let len = s.chars().count() as isize;
        if let Some(n) = cursor {
            ends[n] = Some((f as isize + shift + len) as usize);
        }
        shift += len - (t - f) as isize;
    }
    // Where a place before the edits ends up after them; inside a replaced span, its end.
    let moved = |at: usize| {
        let mut shift = 0isize;
        for &(f, t, s, _) in &kept {
            let len = s.chars().count() as isize;
            if at < f || (at == f && t > f) {
                break;
            }
            if at < t {
                return (f as isize + shift + len) as usize;
            }
            shift += len - (t - f) as isize;
        }
        (at as isize + shift) as usize
    };
    let new: Vec<Sel> = sels
        .iter()
        .zip(&ends)
        .filter_map(|(s, end)| {
            let head = (*end)?;
            let anchor = moved(s.anchor);
            let kept = if s.head > s.anchor {
                anchor < head
            } else {
                anchor > head
            };
            Some(if kept {
                Sel::new(anchor, head)
            } else {
                Sel::point(head)
            })
        })
        .collect();
    let main = ends[..main].iter().flatten().count();
    b.set_all(new, main);
    done
}
