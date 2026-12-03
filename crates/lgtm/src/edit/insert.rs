//! Insert mode: starting it, and the keys that type.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::buffer::{Buffer, Sel};
use super::indent;
use super::keys::{Keys, Mode};
use super::motion;
use super::pairs::{self, Typed};

impl Keys {
    pub(super) fn enter_insert(&mut self, b: &mut Buffer, at: usize) {
        b.checkpoint();
        b.sel = Sel::point(at);
        self.start_insert(b);
    }

    pub(super) fn start_insert(&mut self, b: &Buffer) {
        self.inserted_at = b.version;
        self.mode = Mode::Insert;
    }

    /// Opens a line below or above the selection's to type into: with its indent, and one more
    /// below a line that opens a bracket.
    pub(super) fn open_line(&mut self, b: &mut Buffer, below: bool) {
        b.checkpoint();
        let line = if below {
            b.line_of(b.sel.to())
        } else {
            b.line_of(b.sel.from())
        };
        let at = if below {
            let end = b.line_end(line);
            let indent = indent::line_break(b, end).0;
            b.insert(end, &format!("\n{indent}"));
            end + 1 + indent.chars().count()
        } else {
            let indent = b.indent(line);
            let start = b.line_start(line);
            b.insert(start, &format!("{indent}\n"));
            start + indent.chars().count()
        };
        b.sel = Sel::point(at);
        self.start_insert(b);
    }

    pub(super) fn insert_key(&mut self, b: &mut Buffer, key: KeyEvent) {
        let at = b.sel.head;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                super::keys::renumber(b);
                if let Some(start) = indent::clear_blank(b, b.line_of(b.sel.head)) {
                    b.sel = Sel::point(start);
                }
                let at = b.sel.head;
                // Once, for the first selection: the others' would drop older steps.
                if self.index == 0 {
                    b.drop_empty_checkpoint();
                }
                self.mode = Mode::Normal;
                // Back onto the last char typed, as vim does.
                let typed = b.version != self.inserted_at;
                let back = typed && at > b.line_start(b.line_of(at));
                b.sel = Sel::point(if back { at - 1 } else { at });
                b.clamp();
                return;
            }
            KeyCode::Char('w') if ctrl => {
                let from = motion::word_back_from(b, at);
                b.remove(from, at);
                b.sel = Sel::point(from);
            }
            KeyCode::Char(c) if !ctrl => self.type_char(b, at, c),
            KeyCode::Tab => {
                let tab = indent::tab(b, at);
                b.insert(at, &tab);
                b.sel = Sel::point(at + tab.chars().count());
            }
            KeyCode::Enter if self.markdown(b, super::markdown::enter) => {}
            KeyCode::BackTab => {
                self.markdown(b, super::markdown::smart);
            }
            KeyCode::Enter => b.sel = Sel::point(indent::break_line(b, at)),
            KeyCode::Backspace if at > 0 && pairs::empty_pair(b, at) => {
                b.remove(at - 1, at + 1);
                b.sel = Sel::point(at - 1);
            }
            KeyCode::Backspace if at > 0 => {
                let to = indent::backspace_to(b, at);
                b.remove(to, at);
                b.sel = Sel::point(to);
            }
            KeyCode::Delete if at < b.len() => b.remove(at, at + 1),
            KeyCode::Left => b.sel = Sel::point(at.saturating_sub(1)),
            KeyCode::Right => b.sel = Sel::point((at + 1).min(b.len())),
            KeyCode::Home => b.sel = Sel::point(b.line_start(b.line_of(at))),
            KeyCode::End => b.sel = Sel::point(b.line_end(b.line_of(at))),
            KeyCode::Up | KeyCode::Down => {
                let by = if key.code == KeyCode::Up { -1 } else { 1 };
                let (to, column) = motion::vertical(b, at, by, b.column);
                b.column = Some(column);
                b.sel = Sel::point(to);
                return;
            }
            _ => {}
        }
        b.column = None;
    }

    /// Types `c` at the gap `at`, with its closer when it opens a pair, over the same closer
    /// when that's next, and with a closer that starts a line lined up with its opener.
    fn type_char(&mut self, b: &mut Buffer, at: usize, c: char) {
        match pairs::typed(b, at, c) {
            Typed::Skip => b.sel = Sel::point(at + 1),
            Typed::Pair(close) => {
                b.insert(at, &format!("{c}{close}"));
                b.sel = Sel::point(at + 1);
            }
            Typed::Plain => {
                let start = b.line_start(b.line_of(at));
                let at = match pairs::closer_indent(b, at, c) {
                    Some(indent) => {
                        b.remove(start, at);
                        b.insert(start, &indent);
                        start + indent.chars().count()
                    }
                    None => at,
                };
                b.insert(at, &c.to_string());
                b.sel = Sel::point(at + 1);
            }
        }
    }
}
