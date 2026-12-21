//! A line being typed: its text, the cursor in it, the keys that edit it, and the lines typed
//! before.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What a key did to the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The text changed.
    Changed,
    /// The text stayed: the cursor moved, or there was nothing to delete.
    Kept,
    /// The key isn't one of the line's.
    Ignored,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    text: String,
    /// The cursor's place, in chars.
    cursor: usize,
}

impl Input {
    /// `text`, the cursor at its end.
    pub fn new(text: &str) -> Self {
        let mut input = Self::default();
        input.set(text);
        input
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The cursor's place, in chars.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Puts `text` in place of the line, the cursor at its end.
    pub fn set(&mut self, text: &str) {
        self.text = text.to_string();
        self.cursor = self.len();
    }

    /// Types `s` at the cursor.
    pub fn insert(&mut self, s: &str) {
        let at = self.byte(self.cursor);
        self.text.insert_str(at, s);
        self.cursor += s.chars().count();
    }

    /// Pastes `s` at the cursor, all on one line.
    pub fn paste(&mut self, s: &str) {
        self.insert(
            &s.trim_end_matches(['\n', '\r'])
                .replace("\r\n", " ")
                .replace(['\n', '\r'], " "),
        );
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// The byte where char `i` starts.
    fn byte(&self, i: usize) -> usize {
        self.text
            .char_indices()
            .nth(i)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// Deletes the chars from `from` to `to`, and puts the cursor at `from`.
    pub fn delete(&mut self, from: usize, to: usize) -> Edit {
        if from >= to {
            return Edit::Kept;
        }
        let (a, z) = (self.byte(from), self.byte(to));
        self.text.replace_range(a..z, "");
        self.cursor = from;
        Edit::Changed
    }

    /// Where the word before the cursor starts: past the last separator before the char
    /// behind the cursor.
    fn word_back(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let before = self.cursor.saturating_sub(1);
        (0..before)
            .rev()
            .find(|&i| is_sep(chars[i]))
            .map_or(0, |i| i + 1)
    }

    /// Where the next word starts: past the rest of this one and the separators after it.
    fn word_forward(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.cursor;
        while i < chars.len() && !is_sep(chars[i]) {
            i += 1;
        }
        while i < chars.len() && is_sep(chars[i]) {
            i += 1;
        }
        i
    }

    /// Puts the cursor before char `to`, or at the end.
    pub fn go(&mut self, to: usize) -> Edit {
        self.cursor = to.min(self.len());
        Edit::Kept
    }

    /// Moves the cursor or edits the text for `key`, as a shell line does.
    pub fn key(&mut self, key: &KeyEvent) -> Edit {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let plain = !ctrl && !alt && !key.modifiers.contains(KeyModifiers::SUPER);
        let end = self.len();
        match key.code {
            KeyCode::Left if ctrl => self.go(self.word_back()),
            KeyCode::Right if ctrl => self.go(self.word_forward()),
            KeyCode::Left => self.go(self.cursor.saturating_sub(1)),
            KeyCode::Right => self.go(self.cursor + 1),
            KeyCode::Home => self.go(0),
            KeyCode::End => self.go(end),
            KeyCode::Backspace if ctrl || alt => self.delete(self.word_back(), self.cursor),
            KeyCode::Backspace => self.delete(self.cursor.saturating_sub(1), self.cursor),
            KeyCode::Delete if ctrl || alt => self.delete(self.cursor, self.word_forward()),
            KeyCode::Delete => self.delete(self.cursor, (self.cursor + 1).min(end)),
            KeyCode::Char(c) if ctrl && !alt => match c {
                'a' => self.go(0),
                'e' => self.go(end),
                'b' => self.go(self.cursor.saturating_sub(1)),
                'f' => self.go(self.cursor + 1),
                'w' => self.delete(self.word_back(), self.cursor),
                'u' => self.delete(0, self.cursor),
                'k' => self.delete(self.cursor, end),
                'h' => self.delete(self.cursor.saturating_sub(1), self.cursor),
                'd' => self.delete(self.cursor, (self.cursor + 1).min(end)),
                _ => Edit::Ignored,
            },
            KeyCode::Char(c) if alt && !ctrl => match c {
                'b' => self.go(self.word_back()),
                'f' => self.go(self.word_forward()),
                'd' => self.delete(self.cursor, self.word_forward()),
                _ => Edit::Ignored,
            },
            KeyCode::Char(c) if plain => {
                self.insert(c.encode_utf8(&mut [0; 4]));
                Edit::Changed
            }
            _ => Edit::Ignored,
        }
    }
}

/// What words in a line end at: spaces and path separators.
fn is_sep(c: char) -> bool {
    c == '/' || c.is_whitespace()
}

/// Lines typed before, oldest first.
#[derive(Clone, Debug, Default)]
pub struct History {
    lines: Vec<String>,
}

impl History {
    /// Keeps `line`, unless it's empty or the same as the last.
    pub fn push(&mut self, line: &str) {
        if !line.is_empty() && self.last() != Some(line) {
            self.lines.push(line.to_string());
        }
    }

    pub fn last(&self) -> Option<&str> {
        self.lines.last().map(String::as_str)
    }

    /// The line a step older than the one at `at`, or newer, as Up and Down step: from no
    /// line Up starts at the newest and Down at the oldest, and both stop at the ends.
    pub fn step(&self, at: Option<usize>, older: bool) -> Option<(usize, &str)> {
        let last = self.lines.len().checked_sub(1)?;
        let i = match (at, older) {
            (Some(i), true) => i.saturating_sub(1),
            (None, true) => last,
            (Some(i), false) => (i + 1).min(last),
            (None, false) => 0,
        };
        Some((i, &self.lines[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line after typing `typed` and then pressing `keys`, with `|` at the cursor.
    fn after(typed: &str, keys: &[KeyEvent]) -> String {
        let mut i = Input::default();
        i.set(typed);
        for k in keys {
            i.key(k);
        }
        let mut out = i.text().to_string();
        out.insert(i.byte(i.cursor()), '|');
        out
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn alt(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn the_cursor_moves_by_chars_words_and_ends_and_typing_goes_in_at_it() {
        let left = key(KeyCode::Left);
        assert_eq!(
            after("abc", &[left, left, key(KeyCode::Char('x'))]),
            "ax|bc"
        );
        assert_eq!(after("abc", &[ctrl('a'), ctrl('f')]), "a|bc");
        assert_eq!(after("abc", &[key(KeyCode::Home), ctrl('e')]), "abc|");
        assert_eq!(after("abc", &[ctrl('b'), key(KeyCode::Right)]), "abc|");
        assert_eq!(after("e src/main.rs", &[alt('b')]), "e src/|main.rs");
        assert_eq!(
            after("e src/main.rs", &[alt('b'), alt('b')]),
            "e |src/main.rs"
        );
        assert_eq!(
            after("e src/main.rs", &[ctrl('a'), alt('f')]),
            "e |src/main.rs"
        );
        let ctrl_left = KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL);
        assert_eq!(after("ab cd", &[ctrl_left]), "ab |cd");
        // `é` is two bytes: the cursor counts chars.
        assert_eq!(after("é", &[left, key(KeyCode::Char('x'))]), "x|é");
    }

    #[test]
    fn deleting_takes_chars_words_and_runs_to_either_end_around_the_cursor() {
        let left = key(KeyCode::Left);
        assert_eq!(after("ab cd", &[ctrl('w')]), "ab |");
        let alt_bs = KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT);
        assert_eq!(after("ab cd", &[alt_bs, alt_bs]), "|");
        assert_eq!(after("ab cd", &[ctrl('a'), alt('d')]), "|cd");
        let alt_del = KeyEvent::new(KeyCode::Delete, KeyModifiers::ALT);
        assert_eq!(after("ab cd", &[ctrl('a'), alt_del]), "|cd");
        assert_eq!(after("abcd", &[left, left, ctrl('u')]), "|cd");
        assert_eq!(after("abcd", &[left, left, ctrl('k')]), "ab|");
        assert_eq!(after("abc", &[left, ctrl('h')]), "a|c");
        assert_eq!(after("abc", &[left, key(KeyCode::Backspace)]), "a|c");
        assert_eq!(after("abc", &[left, ctrl('d')]), "ab|");
        assert_eq!(after("abc", &[left, key(KeyCode::Delete)]), "ab|");
    }

    #[test]
    fn chars_with_ctrl_or_alt_never_type() {
        let mut i = Input::default();
        for k in [ctrl('o'), alt('x'), ctrl('r'), ctrl('c')] {
            assert_eq!(i.key(&k), Edit::Ignored);
        }
        let shifted = KeyEvent::new(KeyCode::Char('A'), KeyModifiers::SHIFT);
        assert_eq!(i.key(&shifted), Edit::Changed);
        assert_eq!(i.text(), "A");
    }

    #[test]
    fn history_steps_back_from_the_newest_and_stops_at_the_ends() {
        let mut h = History::default();
        assert_eq!(h.step(None, true), None);
        for l in ["a", "b", "b", "", "c"] {
            h.push(l);
        }
        assert_eq!(h.step(None, true), Some((2, "c")));
        assert_eq!(h.step(Some(2), true), Some((1, "b")));
        assert_eq!(h.step(Some(0), true), Some((0, "a")));
        assert_eq!(h.step(Some(1), false), Some((2, "c")));
        assert_eq!(h.step(Some(2), false), Some((2, "c")));
        assert_eq!(h.step(None, false), Some((0, "a")));
    }
}
