//! Markdown shown rendered in place of its text.

use lgtm_tui_kit::markdown as preview;
use ratatui::crossterm::event::KeyEvent;

use super::{Editor, Outcome, go_line};
use crate::edit::keymap;
use crate::edit::keys::{Action, Mode, View};

/// The `space` keys that work on the text, so the markdown preview leaves them out.
const TEXT_ONLY: &[&str] = &[
    "space c", "space x", "space k", "space w", "space i", "space .", "space r", "space z",
];

/// Whether the `space` keys `seq` do anything over the markdown preview.
pub(super) fn has_key(seq: &str) -> bool {
    !TEXT_ONLY.contains(&seq)
}

impl Editor {
    /// Shows the markdown file in view rendered, or its text again at the line that was at
    /// the top.
    pub(super) fn toggle_preview(&mut self) {
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        if let Some(p) = open.preview.take() {
            let line = p.src_line();
            open.top = line;
            go_line(&mut open.buf, line + 1);
            self.render_markdown = false;
            return;
        }
        if !crate::edit::markdown::is_markdown(&open.buf.name) {
            self.notice = Some("not markdown".into());
            return;
        }
        self.keys.mode = Mode::Normal;
        open.preview = Some(Box::new(preview::Preview::new(open.top)));
        self.render_markdown = true;
    }

    /// Whether the file in view shows rendered.
    pub fn previewing(&self) -> bool {
        self.open.get(self.cur).is_some_and(|o| o.preview.is_some())
    }

    /// Runs `space` and the keys after it through the text's keys, over the markdown
    /// preview, leaving out what works on the text. `None` for any other key.
    pub(super) fn preview_space_key(&mut self, key: KeyEvent) -> Option<Outcome> {
        let pending = self.keys.pending();
        let name = keymap::name(&key)?;
        if !(pending.is_empty() && name == "space" || pending.starts_with("space")) {
            return None;
        }
        let seq = if pending.is_empty() {
            name
        } else {
            format!("{pending} {name}")
        };
        if !has_key(&seq) {
            self.keys.cancel();
            return Some(Outcome::None);
        }
        let open = self.open.get_mut(self.cur)?;
        let view = View {
            height: self.height,
            hidden: &[],
            wrap: None,
        };
        match self.keys.press(&mut open.buf, key, view) {
            Action::Mode(to) if self.modes.contains(&to) => Some(self.switch(to)),
            Action::Revisions => Some(Outcome::Revisions),
            Action::SendToAgent => Some(self.send_preview_selection()),
            action => {
                if let Some(outcome) = self.scratch_outcome(&action) {
                    return Some(outcome);
                }
                self.act(action);
                Some(Outcome::None)
            }
        }
    }

    /// `space a` over the markdown preview: where the selected text is in the file, or the
    /// text itself in the notes. Nothing when none is selected.
    pub(super) fn send_preview_selection(&self) -> Outcome {
        let Some(open) = self.open.get(self.cur) else {
            return Outcome::None;
        };
        let Some(p) = &open.preview else {
            return Outcome::None;
        };
        if self.scratch {
            let text = p.selection();
            return if text.is_empty() {
                Outcome::None
            } else {
                Outcome::Mention(text)
            };
        }
        match p.selected_src() {
            Some((from, to)) => {
                Outcome::Mention(crate::tui::mention::lines(&open.buf.name, from + 1, to + 1))
            }
            None => Outcome::None,
        }
    }
}
