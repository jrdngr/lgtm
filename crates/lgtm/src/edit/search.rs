//! Searching by regex: `/`, `n` and `N`, `*`, and the patterns `s` and `S` take.

use regex::{Regex, RegexBuilder};

use super::buffer::Buffer;

/// `pattern` as a regex for `b`: `^` and `$` match at each line's ends, `\r\n` ones too
/// when `b`'s lines end that way, and case only matters when it has a capital.
pub fn regex(b: &Buffer, pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .case_insensitive(!pattern.chars().any(char::is_uppercase))
        .multi_line(true)
        .crlf(crlf(b))
        .build()
}

/// Whether `b`'s first line ends in `\r\n`.
fn crlf(b: &Buffer) -> bool {
    let line = b.text.line(0);
    let n = line.len_chars();
    n >= 2 && line.char(n - 2) == '\r' && line.char(n - 1) == '\n'
}

/// A match, in chars, `to` past its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub from: usize,
    pub to: usize,
    /// Whether it was found past the end of the file, from its start, or back past its start.
    pub wrapped: bool,
}

/// The first match of `re` after the selection `from..=to`, or going back the last before
/// it, wrapping around. Empty matches don't count.
pub fn find(b: &Buffer, re: &Regex, (from, to): (usize, usize), forward: bool) -> Option<Found> {
    let text = b.text.to_string();
    let found = |m: regex::Match, wrapped| Found {
        from: b.text.byte_to_char(m.start()),
        to: b.text.byte_to_char(m.end()),
        wrapped,
    };
    if forward {
        let start = b.text.char_to_byte((to + 1).min(b.len()));
        if let Some(m) = first_from(re, &text, start) {
            return Some(found(m, false));
        }
        return first_from(re, &text, 0).map(|m| found(m, true));
    }
    let start = b.text.char_to_byte(from.min(b.len()));
    let all: Vec<regex::Match> = re.find_iter(&text).filter(|m| !m.is_empty()).collect();
    match all.iter().rfind(|m| m.end() <= start) {
        Some(&m) => Some(found(m, false)),
        None => all.last().map(|&m| found(m, true)),
    }
}

/// The first non-empty match of `re` in `text` starting at byte `start` or after.
fn first_from<'t>(re: &Regex, text: &'t str, mut start: usize) -> Option<regex::Match<'t>> {
    while start <= text.len() {
        let m = re.find_at(text, start)?;
        if !m.is_empty() {
            return Some(m);
        }
        start = m.end() + text[m.end()..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// `*`: a pattern for the text of each selection, as is. With `words`, a selection that
/// starts or ends where a word does only matches there.
pub fn selection_pattern(b: &Buffer, words: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    for s in b.all().0 {
        let (from, end) = (s.from(), s.to() + 1);
        let start = if words && word_starts(b, from) {
            "\\b"
        } else {
            ""
        };
        let stop = if words && word_ends(b, end) {
            "\\b"
        } else {
            ""
        };
        let part = format!("{start}{}{stop}", regex::escape(&b.slice(from, end)));
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    parts.join("|")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether a word starts at char `i`.
fn word_starts(b: &Buffer, i: usize) -> bool {
    let Some(c) = b.char(i) else {
        return false;
    };
    is_word(c) && (i == 0 || b.char(i - 1).is_some_and(|p| !is_word(p)))
}

/// Whether a word ends just before char `i`.
fn word_ends(b: &Buffer, i: usize) -> bool {
    if i == 0 || i >= b.len() {
        return false;
    }
    b.char(i - 1).is_some_and(is_word) && b.char(i).is_some_and(|c| !is_word(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::spec::buffer;

    fn at(start: &str, pattern: &str, forward: bool) -> Option<(usize, usize, bool)> {
        let b = buffer(start);
        let re = regex(&b, pattern).unwrap();
        find(&b, &re, (b.sel.from(), b.sel.to()), forward).map(|f| (f.from, f.to, f.wrapped))
    }

    #[test]
    fn find_goes_past_the_selection_and_wraps_around_either_way() {
        assert_eq!(at("[a]b ab ab", "ab", true), Some((3, 5, false)));
        assert_eq!(at("ab ab [a]b", "ab", true), Some((0, 2, true)));
        assert_eq!(at("ab [a]b ab", "ab", false), Some((0, 2, false)));
        assert_eq!(at("[a]b ab ab", "ab", false), Some((6, 8, true)));
        assert_eq!(at("[a]b", "x", true), None);
    }

    #[test]
    fn patterns_match_lines_ends_and_case_only_with_a_capital() {
        assert_eq!(at("[x]\nfoo\nbar\n", "^bar$", true), Some((6, 9, false)));
        // In a file with `\r\n` line ends, `$` matches before them and `.` doesn't match `\r`.
        assert_eq!(at("[x]\r\nfoo\r\n", "^foo$", true), Some((3, 6, false)));
        assert_eq!(at("[x]\r\nfo\r\n", "o.", true), None);
        assert_eq!(at("[x] FOO", "foo", true), Some((2, 5, false)));
        assert_eq!(at("[x] FOO Foo", "Foo", true), Some((6, 9, false)));
        // A match that's empty, like `x*` between chars, is skipped for one with chars.
        assert_eq!(at("[a]bxx", "x*", true), Some((2, 4, false)));
    }

    #[test]
    fn star_escapes_each_selection_and_bounds_whole_words() {
        let words = |s: &str| selection_pattern(&buffer(s), true);
        assert_eq!(words("a [foo] b\n"), "\\bfoo\\b");
        assert_eq!(words("a [fo]o b\n"), "\\bfo");
        assert_eq!(words("[a.b]\n"), "\\ba\\.b\\b");
        assert_eq!(words("[x] «x» «y»\n"), "\\bx\\b|\\by\\b");
        assert_eq!(selection_pattern(&buffer("a [foo] b\n"), false), "foo");
    }
}
