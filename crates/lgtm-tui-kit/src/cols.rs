//! How many columns text takes on screen: an emoji or a CJK char two, a tab in code four.

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Columns a tab takes in code.
pub const TAB: usize = 4;

/// Columns a char of code takes, drawn on its own. A char with no width of its own, like a
/// combining accent, still gets a column, for the cursor to stand on.
pub fn of(c: char) -> usize {
    match c {
        '\t' => TAB,
        _ if c.is_ascii() => 1,
        _ => c.width().unwrap_or(1).max(1),
    }
}

/// Columns `s` takes, put down whole.
pub fn text(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.width() }
}

/// The start of `s` that fits in `w` columns.
pub fn fit(s: &str, w: usize) -> &str {
    if text(s) <= w {
        return s;
    }
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let next = i + c.len_utf8();
        if text(&s[..next]) > w {
            break;
        }
        end = next;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_never_splits_a_char_two_columns_wide() {
        assert_eq!(fit("ab", 5), "ab");
        assert_eq!(fit("日本語", 5), "日本");
        assert_eq!(fit("a🚀b", 2), "a");
        assert_eq!(fit("a🚀b", 3), "a🚀");
    }
}
