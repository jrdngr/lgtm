//! Brackets and quotes typed in pairs, and closers that line up with their opener.

use super::buffer::Buffer;
use super::surround::pair;

/// What typing a char does beyond putting it in.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    Plain,
    /// Put the closer after it too.
    Pair(char),
    /// Step over the same char already next.
    Skip,
}

fn closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}')
}

/// What typing `c` at the gap `at` does.
pub fn typed(b: &Buffer, at: usize, c: char) -> Typed {
    let next = b.char(at);
    let prev = at.checked_sub(1).and_then(|i| b.char(i));
    let quote = matches!(c, '"' | '\'' | '`');
    if next == Some(c) && (closer(c) || quote) {
        return Typed::Skip;
    }
    // Before space, the line's end, or a closer: not in front of a word.
    let open_after = next.is_none_or(|n| n.is_whitespace() || closer(n) || ",;".contains(n));
    match c {
        '(' | '[' | '{' if open_after => Typed::Pair(pair(c).1),
        // Not after a word, as in "don't", nor Rust's lifetimes.
        _ if quote
            && open_after
            && !prev.is_some_and(|p| p.is_alphanumeric() || p == '_' || p == c)
            && !(c == '\'' && b.name.ends_with(".rs"))
            && !unpaired_quote(b, at, c) =>
        {
            Typed::Pair(c)
        }
        _ => Typed::Plain,
    }
}

/// Whether `at`'s line already has a quote `c` without its partner, which the one typed
/// closes or opens.
fn unpaired_quote(b: &Buffer, at: usize, c: char) -> bool {
    !quotes(b, at, c).len().is_multiple_of(2)
}

/// Whether the gap `at` sits between an empty pair, which backspace takes out whole.
pub fn empty_pair(b: &Buffer, at: usize) -> bool {
    let (Some(prev), Some(next)) = (at.checked_sub(1).and_then(|i| b.char(i)), b.char(at)) else {
        return false;
    };
    matches!(prev, '(' | '[' | '{' | '"' | '\'' | '`') && pair(prev).1 == next
}

/// The indent for a line whose first char is the closer `c` typed at `at`: its opener's
/// line's. None when only spaces don't come before it, or no opener is found.
pub fn closer_indent(b: &Buffer, at: usize, c: char) -> Option<String> {
    if !closer(c) {
        return None;
    }
    let line = b.line_of(at);
    let start = b.line_start(line);
    if !b.slice(start, at).chars().all(|ch| ch == ' ' || ch == '\t') {
        return None;
    }
    let open = pair(c).0;
    let mut depth = 0usize;
    for i in (0..start).rev() {
        match b.char(i) {
            Some(x) if x == c => depth += 1,
            Some(x) if x == open && depth == 0 => return Some(b.indent(b.line_of(i))),
            Some(x) if x == open => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The farthest a bracket's match is looked for, in chars.
const MATCH_REACH: usize = 20_000;

/// The quotes `c` on `at`'s line that open or close a string, by char index: not after a
/// backslash, and for `'` not between two word chars, as in "don't". Rust's `'` is
/// lifetimes and chars, so it has none.
fn quotes(b: &Buffer, at: usize, c: char) -> Vec<usize> {
    if c == '\'' && b.name.ends_with(".rs") {
        return vec![];
    }
    let line = b.line_of(at);
    let start = b.line_start(line);
    let text: Vec<char> = b.slice(start, b.line_end(line)).chars().collect();
    let word = |i: Option<&char>| i.is_some_and(|ch| ch.is_alphanumeric() || *ch == '_');
    let mut out = vec![];
    let mut escaped = false;
    for (i, ch) in text.iter().enumerate() {
        let apostrophe =
            c == '\'' && word(i.checked_sub(1).and_then(|p| text.get(p))) && word(text.get(i + 1));
        if *ch == c && !escaped && !apostrophe {
            out.push(start + i);
        }
        escaped = *ch == '\\' && !escaped;
    }
    out
}

/// The bracket or quote that pairs with the one at `at`, if it's one. Quotes pair up in
/// order along their line.
pub fn matching(b: &Buffer, at: usize) -> Option<usize> {
    let c = b.char(at)?;
    if matches!(c, '"' | '\'' | '`') {
        let quotes = quotes(b, at, c);
        let k = quotes.iter().position(|&q| q == at)?;
        return quotes.get(k ^ 1).copied();
    }
    let (open, close) = match c {
        '(' | ')' | '[' | ']' | '{' | '}' => pair(c),
        _ => return None,
    };
    let forward = c == open;
    let mut depth = 0usize;
    let mut i = at;
    for _ in 0..MATCH_REACH {
        i = if forward {
            (i + 1 < b.len()).then_some(i + 1)?
        } else {
            i.checked_sub(1)?
        };
        let x = b.char(i)?;
        if x == c {
            depth += 1;
        } else if x == if forward { close } else { open } {
            if depth == 0 {
                return Some(i);
            }
            depth -= 1;
        }
    }
    None
}

/// The bracket the cursor is on, or in insert mode just before, and its match.
pub fn cursor_pair(b: &Buffer, insert: bool) -> Option<(usize, usize)> {
    let at = b.sel.head;
    let on = |i: usize| matching(b, i).map(|m| (i, m));
    if insert {
        on(at).or_else(|| on(at.checked_sub(1)?))
    } else {
        on(at)
    }
}

#[cfg(test)]
mod tests {
    use super::super::spec::buffer;
    use super::*;

    #[test]
    fn a_bracket_matches_its_partner_across_nested_ones() {
        let b = buffer("f(a{0}, (b)) {}");
        assert_eq!(matching(&b, 1), Some(11));
        assert_eq!(matching(&b, 11), Some(1));
        assert_eq!(matching(&b, 3), Some(5));
        assert_eq!(matching(&b, 13), Some(14));
        assert_eq!(matching(&b, 0), None);
        assert_eq!(matching(&buffer("((a)"), 0), None);
    }

    #[test]
    fn quotes_match_in_order_along_their_line() {
        let b = buffer(r#"f("a", "b\"c") // don't"#);
        assert_eq!(matching(&b, 2), Some(4));
        assert_eq!(matching(&b, 4), Some(2));
        assert_eq!(matching(&b, 7), Some(12));
        assert_eq!(matching(&b, 10), None);
        assert_eq!(matching(&b, 21), None);
        assert_eq!(matching(&buffer("say \"hi"), 4), None);
    }

    #[test]
    fn insert_mode_matches_the_bracket_before_the_gap() {
        assert_eq!(cursor_pair(&buffer("(a)|"), true), Some((2, 0)));
        assert_eq!(cursor_pair(&buffer("(a)|"), false), None);
    }
}
