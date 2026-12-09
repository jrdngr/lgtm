//! `.`: the last insert again, from the command that started insert mode through what was
//! typed until it ended.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::buffer::{Buffer, Sel};
use super::insert;
use super::keymap::Cmd;
use super::keys::{Action, Keys, Mode, View};

/// A completion put in for the word at the gap: the chars it took before and after the
/// gap, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completed {
    pub before: usize,
    pub after: usize,
    pub text: String,
}

#[derive(Clone, Debug)]
pub enum Entry {
    Key(KeyEvent),
    Completion(Completed),
}

/// The command that started insert mode, and what came after it.
#[derive(Clone, Debug)]
pub struct LastInsert {
    cmd: Cmd,
    entries: Vec<Entry>,
}

impl Keys {
    pub(super) fn record(&mut self, cmd: Cmd) {
        self.recording = Some(LastInsert {
            cmd,
            entries: vec![],
        });
    }

    pub(super) fn recorded(&mut self, entry: Entry) {
        if let Some(r) = self.recording.as_mut() {
            r.entries.push(entry);
        }
    }

    pub(super) fn stop_recording(&mut self) {
        if let Some(r) = self.recording.take() {
            self.last_insert = Some(r);
        }
    }

    /// Keeps a completion put in while inserting, for `.`.
    pub fn completed(&mut self, c: Completed) {
        self.recorded(Entry::Completion(c));
    }

    /// Runs the last insert again, as many times as the count says, each an undo step.
    pub(super) fn repeat_insert(&mut self, b: &mut Buffer, view: View) -> Action {
        let Some(last) = self.last_insert.clone() else {
            return Action::None;
        };
        let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let times = self.times;
        for _ in 0..times {
            self.command(b, last.cmd, view, None);
            for entry in &last.entries {
                if self.mode != Mode::Insert {
                    break;
                }
                match entry {
                    Entry::Key(key) => {
                        self.press(b, *key, view);
                    }
                    Entry::Completion(c) => {
                        self.each(b, false, |_, b| {
                            complete_again(b, c);
                            Action::None
                        });
                    }
                }
            }
            if self.mode == Mode::Insert {
                self.press(b, esc, view);
            }
        }
        self.recording = None;
        self.last_insert = Some(last);
        Action::None
    }
}

/// Puts a completion in again at the selection, as it went in at first.
fn complete_again(b: &mut Buffer, c: &Completed) {
    let head = b.sel.head;
    let from = head.saturating_sub(c.before);
    let held = insert::hold(b);
    b.remove(from, (head + c.after).min(b.len()));
    b.insert(from, &c.text);
    b.sel = Sel::point(from + c.text.chars().count());
    held.release(b, true);
}

#[cfg(test)]
mod tests {
    use super::super::spec::{buffer, keys, marked};
    use super::*;

    #[test]
    fn dot_puts_a_completion_in_again_where_it_went_in() {
        let mut b = buffer("[x]\ny");
        let mut k = Keys::default();
        let view = View {
            height: 10,
            hidden: &[],
            wrap: None,
        };
        let press = |k: &mut Keys, b: &mut Buffer, spec: &str| {
            for key in keys(spec) {
                k.press(b, key, view);
            }
        };
        press(&mut k, &mut b, "A<space>pr");
        let done = Completed {
            before: 2,
            after: 0,
            text: "print".into(),
        };
        complete_again(&mut b, &done);
        k.completed(done);
        press(&mut k, &mut b, "(<esc>j.");
        assert_eq!(marked(&b, k.mode), "x print()\ny print([)]");
    }
}
