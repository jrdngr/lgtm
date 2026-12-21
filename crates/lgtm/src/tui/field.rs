//! Text of several lines being written, like a comment, with a cursor: the arrows, Home and End move it, a
//! click puts it where it lands, and Shift+Enter starts a new line.

use std::ops::Range;

use lgtm_tui_kit::cols;
use lgtm_tui_kit::input::{Edit, Input};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::paint::Canvas;
use super::review::wrap::code_parts;
use super::theme::{self, BG, FG};

#[derive(Default)]
pub struct Field {
    input: Input,
}

/// What a key did to a field.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    Changed,
    Moved,
    /// Not a key the field takes.
    No,
}

impl Field {
    pub fn new(text: &str) -> Self {
        Self {
            input: Input::new(text),
        }
    }

    pub fn text(&self) -> &str {
        self.input.text()
    }

    /// Pastes `text` at the cursor, line breaks and all.
    pub fn paste(&mut self, text: &str) {
        self.input
            .insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
    }

    /// The screen lines the text takes at `width` columns, as ranges of its chars. A line
    /// that wraps keeps its last space; a line break ends a line without being in it.
    pub fn lines(&self, width: usize) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        for para in self.text().split('\n') {
            let len = para.chars().count();
            for part in code_parts(para, width) {
                out.push(start + part.start..start + part.end);
            }
            start += len + 1;
        }
        out
    }

    /// The cursor's screen line and column at `width` columns.
    pub fn spot(&self, width: usize) -> (usize, usize) {
        let lines = self.lines(width);
        let line = lines
            .iter()
            .rposition(|l| l.start <= self.input.cursor())
            .unwrap_or(0);
        let before = self.chars(lines[line].start..self.input.cursor());
        (line, cols::text(&before))
    }

    /// The text of the chars in `r`.
    pub fn chars(&self, r: Range<usize>) -> String {
        self.text().chars().skip(r.start).take(r.len()).collect()
    }

    /// Puts the cursor before char `at`.
    pub fn go(&mut self, at: usize) {
        self.input.go(at);
    }

    /// Puts the cursor on screen line `line` at column `col`, or at the line's end.
    pub fn place(&mut self, width: usize, line: usize, col: usize) {
        let lines = self.lines(width);
        let Some(l) = lines.get(line) else {
            self.input.go(usize::MAX);
            return;
        };
        let line_text = self.chars(l.clone());
        let mut at = l.start + cols::fit(&line_text, col).chars().count();
        // The end of a line that wraps is the start of the next one.
        if at == l.end && at > l.start && lines.get(line + 1).is_some_and(|n| n.start == l.end) {
            at -= 1;
        }
        self.input.go(at);
    }

    /// Handles `key` with the text wrapped at `width` columns.
    pub fn key(&mut self, key: KeyEvent, width: usize) -> Typed {
        let (line, col) = self.spot(width);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let newline = key
            .modifiers
            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        match key.code {
            KeyCode::Enter if newline => {
                self.input.insert("\n");
                Typed::Changed
            }
            KeyCode::Up => {
                if line > 0 {
                    self.place(width, line - 1, col);
                }
                Typed::Moved
            }
            KeyCode::Down => {
                if line + 1 < self.lines(width).len() {
                    self.place(width, line + 1, col);
                }
                Typed::Moved
            }
            KeyCode::Home => self.line_to(width, line, 0),
            KeyCode::Char('a') if ctrl => self.line_to(width, line, 0),
            KeyCode::End => self.line_to(width, line, usize::MAX / 2),
            KeyCode::Char('e') if ctrl => self.line_to(width, line, usize::MAX / 2),
            KeyCode::Char('u') if ctrl => {
                let start = self.lines(width)[line].start;
                self.input.delete(start, self.input.cursor()).into()
            }
            KeyCode::Char('k') if ctrl => {
                let end = self.lines(width)[line].end;
                self.input.delete(self.input.cursor(), end).into()
            }
            _ => self.input.key(&key).into(),
        }
    }

    fn line_to(&mut self, width: usize, line: usize, col: usize) -> Typed {
        self.place(width, line, col);
        Typed::Moved
    }
}

/// Draws a screen line of a field at `(x, y)`, with a block on column `cursor` when it's there.
pub fn draw_line(c: &mut Canvas, x: u16, y: u16, text: &str, cursor: Option<usize>) {
    c.put(x, y, text, theme::fg(FG).bg(BG));
    if let Some(col) = cursor {
        let before = cols::fit(text, col).len();
        let under = text[before..].chars().next().unwrap_or(' ');
        c.put(x + col as u16, y, &under.to_string(), theme::fg(BG).bg(FG));
    }
}

impl From<Edit> for Typed {
    fn from(e: Edit) -> Self {
        match e {
            Edit::Changed => Typed::Changed,
            Edit::Kept => Typed::Moved,
            Edit::Ignored => Typed::No,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(f: &mut Field, code: KeyCode, mods: KeyModifiers) {
        f.key(KeyEvent::new(code, mods), 10);
    }

    fn keys(f: &mut Field, codes: &[KeyCode]) {
        for &c in codes {
            press(f, c, KeyModifiers::NONE);
        }
    }

    #[test]
    fn typing_goes_in_at_the_cursor_and_shift_enter_breaks_the_line() {
        let mut f = Field::new("helo");
        keys(&mut f, &[KeyCode::Left, KeyCode::Left, KeyCode::Char('l')]);
        assert_eq!(f.text(), "hello");
        keys(&mut f, &[KeyCode::End]);
        press(&mut f, KeyCode::Enter, KeyModifiers::SHIFT);
        keys(
            &mut f,
            &[KeyCode::Char('x'), KeyCode::Home, KeyCode::Backspace],
        );
        assert_eq!(f.text(), "hellox");
        keys(&mut f, &[KeyCode::Home, KeyCode::Delete]);
        assert_eq!(f.text(), "ellox");
    }

    #[test]
    fn up_and_down_keep_the_column_across_wrapped_and_broken_lines() {
        // "aaaa bbbb " wraps after its space at 10 columns, then "cc" is its own line.
        let mut f = Field::new("aaaa bbbb cccc\ncc");
        assert_eq!(f.lines(10), vec![0..10, 10..14, 15..17]);
        assert_eq!(f.spot(10), (2, 2));
        keys(&mut f, &[KeyCode::Up]);
        assert_eq!(f.spot(10), (1, 2));
        keys(&mut f, &[KeyCode::Up, KeyCode::End]);
        // The end of a wrapped line stays on it, before the next line's first char.
        assert_eq!(f.spot(10), (0, 9));
        f.place(10, 1, 99);
        assert_eq!(f.spot(10), (1, 4));
    }
}
