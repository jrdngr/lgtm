//! Code actions: the fixes and refactors a server offers at the cursor, picked from a box
//! there, and the edits they make put into the buffers.

use std::path::Path;

use lgtm_lsp::{Action, FileEdit, pos};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Editor;
use crate::edit::buffer::{Buffer, Sel};

/// The actions offered, and the one picked.
pub struct Actions {
    pub items: Vec<Action>,
    pub sel: usize,
    /// The char the box shows under.
    pub at: usize,
    enc: pos::Encoding,
}

impl Editor {
    /// Asks the file's server for actions over the selection, or at the cursor.
    pub(super) fn ask_actions(&mut self) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let b = &o.buf;
        let (from, to) = match b.sel.anchor == b.sel.head {
            true => (b.sel.head, b.sel.head),
            false => (b.sel.from(), (b.sel.to() + 1).min(b.len())),
        };
        let at = lgtm_lsp::At {
            path: &o.real,
            text: &b.text,
            version: b.version,
            at: from,
        };
        self.servers.actions = self.servers.lsp.code_actions(at, to);
    }

    /// Shows the actions that came, or says there are none.
    pub(super) fn offered(&mut self, items: Vec<Action>, enc: pos::Encoding) {
        let Some(b) = self.current() else {
            return;
        };
        if items.is_empty() {
            self.notice = Some("no code actions".into());
            return;
        }
        let at = b.sel.head;
        self.actions = Some(Actions {
            items,
            sel: 0,
            at,
            enc,
        });
    }

    /// Takes a key while the actions show: moving, picking with `Enter` or a digit, or
    /// closing. Returns whether the key was theirs.
    pub(super) fn actions_key(&mut self, key: &KeyEvent) -> bool {
        let Some(a) = self.actions.as_mut() else {
            return false;
        };
        let n = a.items.len();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let pick = match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                a.sel = (a.sel + 1) % n;
                None
            }
            KeyCode::Char('n') if ctrl => {
                a.sel = (a.sel + 1) % n;
                None
            }
            KeyCode::Char('k') | KeyCode::Up => {
                a.sel = (a.sel + n - 1) % n;
                None
            }
            KeyCode::Char('p') if ctrl => {
                a.sel = (a.sel + n - 1) % n;
                None
            }
            KeyCode::Enter => Some(a.sel),
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                (i < n).then_some(i)
            }
            _ => {
                self.actions = None;
                return true;
            }
        };
        if let Some(i) = pick {
            let a = self.actions.take().expect("checked above");
            let enc = a.enc;
            let action = a.items.into_iter().nth(i).expect("in range");
            self.run_action(action, enc);
        }
        true
    }

    /// Makes `action`'s edits and runs its command, asking the server to fill it in first
    /// when it came without edits.
    fn run_action(&mut self, action: Action, enc: pos::Encoding) {
        let Some(path) = self.open.get(self.cur).map(|o| o.real.clone()) else {
            return;
        };
        match &action.edit {
            Some(edits) => {
                self.apply_edits(edits, enc);
                if let Some(c) = &action.command {
                    self.servers.lsp.execute(&path, c);
                }
            }
            None => self.servers.resolve = self.servers.lsp.resolve(&path, &action),
        }
    }

    /// Takes an action the server filled in.
    pub(super) fn resolved(&mut self, action: Option<Action>, enc: pos::Encoding) {
        match action {
            Some(a) if a.edit.is_some() || a.command.is_some() => {
                let a = Action {
                    edit: Some(a.edit.clone().unwrap_or_default()),
                    ..a
                };
                self.run_action(a, enc);
            }
            _ => self.notice = Some("the action made no edits".into()),
        }
    }

    /// Makes a server's edits, each file's as one undo step. Files not open open in the
    /// background, left unsaved.
    pub(super) fn apply_edits(&mut self, edits: &[FileEdit], enc: pos::Encoding) {
        for file in edits {
            let Some(i) = self.buffer_for(&file.path) else {
                self.notice = Some(format!("couldn't open {}", file.path.display()));
                continue;
            };
            let b = &mut self.open[i].buf;
            b.checkpoint();
            edit_buffer(b, &file.edits, enc);
            b.drop_empty_checkpoint();
        }
    }

    /// The buffer holding the file at `path`, opened without showing it when it isn't open.
    fn buffer_for(&mut self, path: &Path) -> Option<usize> {
        if let Some(i) = self.open.iter().position(|o| o.real == path) {
            return Some(i);
        }
        let name = self.name_for(path);
        let cur = self.cur;
        self.open(&name, 0).ok()?;
        self.cur = cur;
        self.open.iter().position(|o| o.buf.name == name)
    }
}

/// Makes `edits`, whose places are in the text as it was, keeping the selection on the same
/// text.
pub(super) fn edit_buffer(b: &mut Buffer, edits: &[(lgtm_lsp::Range, String)], enc: pos::Encoding) {
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|(r, t)| {
            let from = pos::to_char(&b.text, r.start, enc);
            (
                from,
                pos::to_char(&b.text, r.end, enc).max(from),
                t.as_str(),
            )
        })
        .collect();
    // From the last, so each edit's places hold, and those at one place end up in order.
    spans.reverse();
    spans.sort_by_key(|&(from, _, _)| std::cmp::Reverse(from));
    let (mut anchor, mut head) = (b.sel.anchor, b.sel.head);
    for (from, to, text) in spans {
        b.remove(from, to);
        b.insert(from, text);
        let len = text.chars().count();
        let shift = |p: usize| match p {
            p if p >= to => p + len - (to - from),
            p if p > from => from + len.min(p - from),
            p => p,
        };
        anchor = shift(anchor);
        head = shift(head);
    }
    b.sel = Sel::new(anchor, head);
    b.clamp();
}

#[cfg(test)]
mod tests {
    use super::*;
    use lgtm_lsp::{Pos, Range};

    fn range(l1: u32, c1: u32, l2: u32, c2: u32) -> Range {
        Range {
            start: Pos { line: l1, col: c1 },
            end: Pos { line: l2, col: c2 },
        }
    }

    #[test]
    fn edits_land_where_the_old_text_said_and_the_cursor_stays_on_its_text() {
        let mut b = crate::edit::spec::buffer("fn a() {\n    [f]oo();\n}\n");
        let edits = vec![
            (range(0, 0, 0, 0), "use x::foo;\n\n".to_string()),
            (range(1, 4, 1, 7), "bar".to_string()),
        ];
        edit_buffer(&mut b, &edits, pos::Encoding::default());
        assert_eq!(
            b.text.to_string(),
            "use x::foo;\n\nfn a() {\n    bar();\n}\n"
        );
        assert_eq!(b.line_of(b.sel.head), 3);
    }
}
