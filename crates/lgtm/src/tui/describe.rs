//! The box a commit's whole description is edited in, over the bottom of the revisions
//! drawer.

use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;

use super::field::{self, Field};
use super::keybar::Hint;
use super::paint::Canvas;
use super::theme::{ACCENT, BG};
use super::workspaces::frame;

/// Rows the box takes at the least, with its border.
const ROWS: u16 = 5;

pub struct Describe {
    field: Field,
    /// The first line shown.
    top: usize,
    /// Columns the text wraps at, and its first cell and rows, as last drawn.
    text: Rect,
}

impl Describe {
    /// Starts from the description `text`, the cursor at the end of its first line.
    pub fn new(text: &str) -> Self {
        let mut field = Field::new(text.trim_end());
        field.go(text.lines().next().map_or(0, |l| l.chars().count()));
        Self {
            field,
            top: 0,
            text: Rect::new(0, 0, 72, ROWS - 2),
        }
    }

    pub fn text(&self) -> &str {
        self.field.text()
    }

    pub fn key(&mut self, key: KeyEvent) {
        self.field.key(key, usize::from(self.text.width));
    }

    pub fn paste(&mut self, text: &str) {
        self.field.paste(text);
    }

    /// Puts the cursor where a click at `(x, y)` lands in the text.
    pub fn click(&mut self, x: u16, y: u16) {
        let t = self.text;
        if t.contains((x, y).into()) {
            let line = self.top + usize::from(y - t.y);
            self.field
                .place(usize::from(t.width), line, usize::from(x - t.x));
        }
    }

    pub fn hints() -> Vec<Hint<'static>> {
        vec![
            ("Enter", "save", false),
            ("S-Enter", "new line", false),
            ("Esc", "cancel", false),
        ]
    }

    /// Draws it over the bottom of `area`, as tall as the text when that fits.
    pub fn draw(&mut self, c: &mut Canvas, area: Rect) {
        if area.width < 8 || area.height < 3 {
            return;
        }
        // The border and a space on each side, and a cell for the cursor past the end.
        let width = area.width - 5;
        let lines = self.field.lines(usize::from(width));
        let height = (lines.len() as u16 + 2).max(ROWS).min(area.height);
        let r = Rect::new(area.x, area.bottom() - height, area.width, height);
        self.text = Rect::new(r.x + 2, r.y + 1, width, height - 2);
        for y in r.y..r.bottom() {
            c.fill(r.x, y, r.width, BG);
        }
        frame(c, r, "Describe", ACCENT);
        let rows = usize::from(self.text.height);
        let (line, col) = self.field.spot(usize::from(width));
        self.top = self
            .top
            .min(lines.len().saturating_sub(rows))
            .min(line)
            .max((line + 1).saturating_sub(rows));
        let shown = lines.into_iter().enumerate().skip(self.top).take(rows);
        for (n, range) in shown {
            let y = self.text.y + (n - self.top) as u16;
            let cursor = (n == line).then_some(col);
            field::draw_line(c, self.text.x, y, &self.field.chars(range), cursor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer;

    fn draw(d: &mut Describe) -> Vec<String> {
        let area = Rect::new(0, 0, 20, 8);
        let mut buf = Buffer::empty(area);
        d.draw(&mut Canvas::new(&mut buf, area), area);
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    fn press(d: &mut Describe, keys: &str) {
        for key in crate::edit::spec::keys(keys) {
            d.key(key);
        }
    }

    #[test]
    fn a_long_description_scrolls_to_keep_the_cursor_in_the_box() {
        let text: String = (0..12).map(|n| format!("line {n}\n")).collect();
        let mut d = Describe::new(&text);
        let rows = draw(&mut d);
        assert!(rows[0].starts_with("╭─ Describe ─"), "{rows:?}");
        assert!(rows[1].contains("line 0"), "{rows:?}");
        for _ in 0..11 {
            press(&mut d, "<down>");
        }
        let rows = draw(&mut d);
        assert!(rows[6].contains("line 11"), "{rows:?}");
        assert!(rows[1].contains("line 6"), "{rows:?}");
    }

    #[test]
    fn a_click_puts_the_cursor_where_it_lands() {
        let mut d = Describe::new("one\ntwo");
        let rows = draw(&mut d);
        let y = rows.iter().position(|r| r.contains("two")).unwrap() as u16;
        d.click(3, y);
        press(&mut d, "X");
        assert_eq!(d.text(), "one\ntXwo");
    }
}
