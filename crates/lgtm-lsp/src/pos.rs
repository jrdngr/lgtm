//! Between char offsets in a text and the line and column a server counts in.

use ropey::Rope;
use serde_json::{Value, json};

/// What a server's columns count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    #[default]
    Utf16,
    Utf32,
}

impl Encoding {
    pub fn from_name(name: &str) -> Self {
        match name {
            "utf-8" => Encoding::Utf8,
            "utf-32" => Encoding::Utf32,
            _ => Encoding::Utf16,
        }
    }
}

/// A line and a column from 0, in the server's units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            line: v.get("line")?.as_u64()? as u32,
            col: v.get("character")?.as_u64()? as u32,
        })
    }

    pub fn json(self) -> Value {
        json!({"line": self.line, "character": self.col})
    }
}

/// From `start` to `end`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
}

impl Range {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            start: Pos::parse(v.get("start")?)?,
            end: Pos::parse(v.get("end")?)?,
        })
    }
}

/// Where char `at` of `text` is.
pub fn to_pos(text: &Rope, at: usize, enc: Encoding) -> Pos {
    let at = at.min(text.len_chars());
    let line = text.char_to_line(at);
    let start = text.line_to_char(line);
    let col = match enc {
        Encoding::Utf32 => at - start,
        Encoding::Utf8 => text.char_to_byte(at) - text.char_to_byte(start),
        Encoding::Utf16 => text.char_to_utf16_cu(at) - text.char_to_utf16_cu(start),
    };
    Pos {
        line: line as u32,
        col: col as u32,
    }
}

/// The char of `text` at `pos`, kept inside its line and the text.
pub fn to_char(text: &Rope, pos: Pos, enc: Encoding) -> usize {
    let line = pos.line as usize;
    if line >= text.len_lines() {
        return text.len_chars();
    }
    let start = text.line_to_char(line);
    let slice = text.line(line);
    let mut len = slice.len_chars();
    // The column stops before the line's break.
    while len > 0 && matches!(slice.char(len - 1), '\n' | '\r') {
        len -= 1;
    }
    let col = pos.col as usize;
    let chars = match enc {
        Encoding::Utf32 => col,
        Encoding::Utf8 => {
            let first = text.line_to_byte(line);
            let byte = (first + col).min(text.char_to_byte(start + len));
            text.byte_to_char(byte) - start
        }
        Encoding::Utf16 => {
            let first = text.char_to_utf16_cu(start);
            let cu = (first + col).min(text.char_to_utf16_cu(start + len));
            text.utf16_cu_to_char(cu) - start
        }
    };
    start + chars.min(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_in_the_servers_units_past_wide_chars() {
        let text = Rope::from_str("a\n😀é x\n");
        let x = 5;
        assert_eq!(text.char(x), 'x');
        let at = |line, col| Pos { line, col };
        assert_eq!(to_pos(&text, x, Encoding::Utf16), at(1, 4));
        assert_eq!(to_pos(&text, x, Encoding::Utf8), at(1, 7));
        assert_eq!(to_pos(&text, x, Encoding::Utf32), at(1, 3));
        for enc in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            assert_eq!(to_char(&text, to_pos(&text, x, enc), enc), x);
        }
    }

    #[test]
    fn positions_past_a_line_or_the_text_stay_inside() {
        let text = Rope::from_str("ab\ncd");
        let at = |line, col| Pos { line, col };
        assert_eq!(to_char(&text, at(0, 9), Encoding::Utf16), 2);
        assert_eq!(to_char(&text, at(1, 9), Encoding::Utf8), 5);
        assert_eq!(to_char(&text, at(7, 0), Encoding::Utf16), 5);
    }
}
