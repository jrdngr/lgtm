//! The file tree beside the text: its keys, and moving into and out of it.

use ratatui::crossterm::event::KeyEvent;

use super::{Editor, draw, prompt};
use crate::tui::width;

impl Editor {
    /// Moves the divider beside the file tree by `step`, and lets `<` and `>` move it again.
    pub(super) fn move_divider(&mut self, step: i32) {
        if self.sidebar_width > 0 {
            let step = crate::tui::side::toward_files(step);
            self.files_width = Some(width::moved(self.sidebar_width, step, draw::SIDEBAR_MIN));
            self.divider = width::Divider::Moving;
        }
    }

    /// Moves in the sidebar's tree, opens and closes its folders, and opens its files.
    pub(super) fn sidebar_key(&mut self, key: KeyEvent) {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(step) = crate::tui::side::files_step(&mut self.divider, &key) {
            if let Some(step) = step {
                self.files_width = Some(width::moved(self.sidebar_width, step, draw::SIDEBAR_MIN));
            }
            return;
        }
        let code = match key.code {
            KeyCode::Char('j') if !ctrl => KeyCode::Down,
            KeyCode::Char('k') if !ctrl => KeyCode::Up,
            KeyCode::Char('h') => KeyCode::Left,
            KeyCode::Char('l') => KeyCode::Right,
            KeyCode::Char('d') if ctrl => KeyCode::PageDown,
            KeyCode::Char('u') if ctrl => KeyCode::PageUp,
            KeyCode::Char('g') => KeyCode::Home,
            KeyCode::Char('G') => KeyCode::End,
            KeyCode::Esc | KeyCode::Tab => {
                if !self.open.is_empty() {
                    self.leave_sidebar();
                }
                return;
            }
            KeyCode::Char(':') => {
                self.open_prompt(prompt::Line::Command);
                return;
            }
            KeyCode::Char('n') => {
                self.open_prompt(prompt::Line::New);
                return;
            }
            KeyCode::Char('r') if !ctrl => return self.ask_move(),
            KeyCode::Char('d') => return self.ask_delete(),
            code @ (KeyCode::Up
            | KeyCode::Down
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::Enter) => code,
            _ => return,
        };
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        if let crate::tui::files::Outcome::Open(path) = self.sidebar.key(key) {
            match self.open(&path, 0) {
                Ok(()) => self.in_sidebar = false,
                Err(e) => self.notice = Some(format!("couldn't open {path}: {e}")),
            }
        }
    }

    /// Puts the keys in the sidebar, as when no file is open.
    pub fn browse(&mut self) {
        self.in_sidebar = true;
    }

    /// Back to the text, the tree's cursor back on the buffer in view.
    pub(super) fn leave_sidebar(&mut self) {
        self.in_sidebar = false;
        if let Some(name) = self.current().map(|b| b.name.clone()) {
            self.sidebar.reveal(&name);
        }
    }
}
