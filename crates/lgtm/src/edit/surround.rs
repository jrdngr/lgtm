//! The pairs `mi`, `ma`, `md`, `mr` and `mm` work on: brackets, quotes, or any char that
//! isn't a letter or digit, around the cursor or under it.

use lgtm_core::syntax::objects;

use super::buffer::Buffer;
use super::objects::byte_range;

/// The brackets that nest, open and close.
const BRACKETS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// Chars that pair with themselves for `mm`.
const PAIRED: [char; 4] = ['"', '\'', '`', '|'];

/// The pair a surround char stands for, open and close.
pub fn pair(c: char) -> (char, char) {
    BRACKETS
        .into_iter()
        .find(|&(o, x)| c == o || c == x)
        .unwrap_or((c, c))
}

/// The `n`th pair for `c` out from the cursor, open and close, counting the one the cursor
/// is on. `m` is the closest pair of any kind.
pub fn find(b: &Buffer, c: char, n: usize) -> Option<(usize, usize)> {
    if c == 'm' {
        return closest(b, n);
    }
    let (open, close) = pair(c);
    let at = b.sel.head;
    if at >= b.len() {
        return None;
    }
    if open != close {
        return Some((
            nth_open(b, open, close, at, n)?,
            nth_close(b, open, close, at, n)?,
        ));
    }
    if b.char(at) == Some(open) {
        return same_at(b, at);
    }
    let mut back = (0..at).rev().filter(|&i| b.char(i) == Some(open));
    let mut ahead = (at + 1..b.len()).filter(|&i| b.char(i) == Some(open));
    Some((back.nth(n - 1)?, ahead.nth(n - 1)?))
}

/// The `n`th unclosed `open` back from `at`, `at` itself counting when it's one.
fn nth_open(b: &Buffer, open: char, close: char, at: usize, n: usize) -> Option<usize> {
    let mut left = if b.char(at) == Some(open) { n - 1 } else { n };
    let mut i = at;
    while left > 0 {
        let mut depth = 0;
        loop {
            i = i.checked_sub(1)?;
            match b.char(i) {
                Some(x) if x == close => depth += 1,
                Some(x) if x == open && depth == 0 => break,
                Some(x) if x == open => depth -= 1,
                _ => {}
            }
        }
        left -= 1;
    }
    Some(i)
}

/// The `n`th unopened `close` on from `at`, `at` itself counting when it's one.
fn nth_close(b: &Buffer, open: char, close: char, at: usize, n: usize) -> Option<usize> {
    let mut left = if b.char(at) == Some(close) { n - 1 } else { n };
    let mut i = at;
    while left > 0 {
        let mut depth = 0;
        loop {
            i += 1;
            match b.char(i)? {
                x if x == open => depth += 1,
                x if x == close && depth == 0 => break,
                x if x == close => depth -= 1,
                _ => {}
            }
        }
        left -= 1;
    }
    Some(i)
}

/// The pairs of delimiters the syntax tree has around chars `from..=to`, innermost first.
/// None when the file has no grammar.
fn syntax_pairs(b: &Buffer, from: usize, to: usize) -> Option<Vec<(usize, usize)>> {
    let (start, end) = byte_range(b, from, to);
    let pairs = objects::pairs(&b.name, &b.text.to_string(), start, end)?;
    let char_of = |i: usize| b.text.byte_to_char(i);
    Some(
        pairs
            .into_iter()
            .map(|(o, c)| (char_of(o), char_of(c)))
            .collect(),
    )
}

/// The pair whose open and close are the same char, like quotes, that the char at `at` is
/// one end of: by syntax, else by whether an odd number of them come before it on its line.
fn same_at(b: &Buffer, at: usize) -> Option<(usize, usize)> {
    let c = b.char(at)?;
    let by_syntax = syntax_pairs(b, at, at)
        .unwrap_or_default()
        .into_iter()
        .find(|&(o, x)| (o == at || x == at) && b.char(o) == Some(c) && b.char(x) == Some(c));
    if by_syntax.is_some() {
        return by_syntax;
    }
    let line = b.line_of(at);
    let (start, end) = (b.line_start(line), b.line_end(line));
    let before = (start..at).filter(|&i| b.char(i) == Some(c)).count();
    if before % 2 == 1 {
        let open = (start..at).rev().find(|&i| b.char(i) == Some(c))?;
        Some((open, at))
    } else {
        let close = (at + 1..end).find(|&i| b.char(i) == Some(c))?;
        Some((at, close))
    }
}

/// The `n`th closest pair of any kind around the selection: by syntax, which knows quotes
/// too, else brackets. A pair that is the selection doesn't count, so it grows.
fn closest(b: &Buffer, n: usize) -> Option<(usize, usize)> {
    let (from, to) = (b.sel.from(), b.sel.to());
    if let Some(pairs) = syntax_pairs(b, from, to).filter(|p| !p.is_empty()) {
        return pairs.into_iter().filter(|&p| p != (from, to)).nth(n - 1);
    }
    let is_open = |c: char| BRACKETS.iter().any(|&(o, _)| o == c);
    let is_close = |c: char| BRACKETS.iter().any(|&(_, x)| x == c);
    let mut stack = Vec::new();
    let mut left = n;
    for i in from..b.len() {
        let c = b.char(i)?;
        if is_open(c) {
            // The bracket the selection starts on is a candidate, not one to step over.
            if i > from {
                stack.push(c);
            }
            continue;
        }
        if !is_close(c) {
            continue;
        }
        let (open, close) = pair(c);
        if stack.last() == Some(&open) {
            stack.pop();
            continue;
        }
        let Some(o) = nth_open(b, open, close, i, 1) else {
            continue;
        };
        if o <= from && i >= to && (o, i) != (from, to) {
            if left > 1 {
                left -= 1;
                continue;
            }
            return Some((o, i));
        }
    }
    None
}

/// Where the bracket or quote at `at` pairs up, or with a grammar, off a bracket, the close
/// of the pair around it.
pub fn matching(b: &Buffer, at: usize) -> Option<usize> {
    let other = |(o, c): (usize, usize)| if at == c { o } else { c };
    let around = syntax_pairs(b, at, at).and_then(|p| p.first().copied());
    if let Some(p) = around.filter(|&(o, c)| o == at || c == at) {
        return Some(other(p));
    }
    let c = b.char(at)?;
    let (open, close) = pair(c);
    let on = if open != close {
        match c == open {
            true => nth_close(b, open, close, at, 1),
            false => nth_open(b, open, close, at, 1),
        }
    } else if PAIRED.contains(&c) {
        same_at(b, at).map(other)
    } else {
        None
    };
    on.or(around.map(|(_, c)| c))
}
