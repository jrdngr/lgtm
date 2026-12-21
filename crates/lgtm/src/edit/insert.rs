//! Insert mode: starting it, the keys that type, and leaving it.
//!
//! While inserting, a selection's head is the gap typing goes into and its anchor the other
//! end: typing before a selection leaves the anchor after the gap, typing after one leaves it
//! before.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::buffer::{Buffer, Sel};
use super::comment;
use super::indent;
use super::keys::{Keys, Mode};
use super::motion;
use super::pairs::{self, Typed};

/// Which way a selection lies from its gap while edits there move its anchor along.
pub struct Held {
    after: bool,
    /// The selection is only its gap, so it stays that: text the edits put after the gap,
    /// such as a paired closer, isn't taken in.
    gap: bool,
}

/// Keeps the selection's anchor moving with the edits at its gap, until `release`.
pub fn hold(b: &mut Buffer) -> Held {
    b.extra.push(Sel::point(b.sel.anchor));
    Held {
        after: b.sel.head > b.sel.anchor,
        gap: b.sel.head == b.sel.anchor,
    }
}

impl Held {
    /// Puts the anchor back where the edits moved it, or with `keep` false leaves the
    /// selection as only its gap. A selection the gap went past is only the gap too.
    pub fn release(self, b: &mut Buffer, keep: bool) {
        let anchor = b.extra.pop().map_or(b.sel.anchor, |s| s.anchor);
        let head = b.sel.head;
        let kept = if self.after {
            anchor < head
        } else {
            anchor >= head
        };
        b.sel = if keep && kept && !self.gap {
            Sel::new(anchor, head)
        } else {
            Sel::point(head)
        };
    }
}

impl Keys {
    /// Starts inserting with `sel`. With `append`, leaving steps the head back onto the last
    /// char of the selection.
    pub(super) fn enter_insert(&mut self, b: &mut Buffer, sel: Sel, append: bool) {
        b.checkpoint_keeping_redo();
        b.sel = sel;
        self.start_insert(append);
    }

    pub(super) fn start_insert(&mut self, append: bool) {
        self.append = append;
        self.mode = Mode::Insert;
    }

    /// `I` and `A`: inserts at the cursor's line's first non-blank, or its end, the
    /// selection stretching there in select mode. An empty line takes the indent a new line
    /// there would.
    pub(super) fn insert_at_line(&mut self, b: &mut Buffer, end: bool) {
        b.checkpoint();
        let line = b.line_of(b.sel.head);
        let start = b.line_start(line);
        if start == b.line_end(line) {
            let indent = indent::line_break(b, start).0;
            b.insert(start, &indent);
            b.sel = Sel::point(start + indent.chars().count());
        } else {
            let at = if end {
                b.line_end(line)
            } else {
                motion::first_non_blank(b, line)
            };
            let anchor = if self.mode == Mode::Select {
                b.sel.anchor
            } else {
                at
            };
            b.sel = Sel::new(anchor, at);
        }
        self.start_insert(false);
    }

    /// Opens a line below or above the selection's to type into: with its indent, and one more
    /// below a line that opens a bracket. A line comment carries on onto it.
    pub(super) fn open_line(&mut self, b: &mut Buffer, below: bool) {
        b.checkpoint();
        let line = if below {
            b.line_of(b.sel.to())
        } else {
            b.line_of(b.sel.from())
        };
        let carried = comment::carried(b, line);
        let at = if below {
            let end = b.line_end(line);
            let indent = carried.unwrap_or_else(|| indent::line_break(b, end).0);
            b.insert(end, &format!("\n{indent}"));
            end + 1 + indent.chars().count()
        } else {
            let indent = carried
                .or_else(|| indent::blank_indent(b, line))
                .unwrap_or_else(|| b.indent(line));
            let start = b.line_start(line);
            b.insert(start, &format!("{indent}\n"));
            start + indent.chars().count()
        };
        b.sel = Sel::point(at);
        self.start_insert(false);
    }

    pub(super) fn insert_key(&mut self, b: &mut Buffer, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.leave_insert(b);
            return;
        }
        let held = hold(b);
        let keep = self.type_key(b, key);
        held.release(b, keep);
    }

    /// Undo, or redo, without leaving insert mode. What's typed since is a step of its own.
    /// An insert that stepped isn't one `.` can repeat.
    pub(super) fn step_inserting(&mut self, b: &mut Buffer, back: bool) {
        if b.step_while_editing(back) {
            self.recording = None;
        }
    }

    /// Back to normal mode. The selection stays, after an append without the gap's char.
    fn leave_insert(&mut self, b: &mut Buffer) {
        super::keys::renumber(b);
        if let Some(start) = indent::clear_blank(b, b.line_of(b.sel.head)) {
            b.sel = Sel::point(start);
        }
        // Once, for the first selection: the others' would drop older steps.
        if self.index == 0 {
            b.drop_empty_checkpoint();
        }
        self.mode = Mode::Normal;
        let s = b.sel;
        if self.append && s.head > s.anchor {
            b.sel = Sel::new(s.anchor, s.head - 1);
        }
        b.clamp();
    }

    /// Makes a key's edit at the gap, or moves the gap. Returns whether the selection stays:
    /// it does through edits, and goes when the gap moves.
    fn type_key(&mut self, b: &mut Buffer, key: KeyEvent) -> bool {
        let at = b.sel.head;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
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
                return false;
            }
            _ => {}
        }
        b.column = None;
        !matches!(
            key.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
        )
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
