//! Picking from the finder, and going to what was picked.

use ratatui::crossterm::event::KeyEvent;

use super::scroll::Place;
use super::{Editor, Outcome, finder, split};
use crate::edit::keymap::{self, Pick};

impl Editor {
    /// Opens a list of `kind` to pick from.
    pub fn pick(&mut self, kind: Pick) {
        if kind == Pick::Last {
            if let Some(mut f) = self.last_finder.take() {
                f.forget_peeks();
                self.finder = Some(f);
            }
            return;
        }
        let paths: Vec<(String, bool)> = match kind {
            Pick::Files | Pick::Grep => self.listed(),
            _ => vec![],
        };
        self.finder = Some(finder::Finder::new(kind, &self.root, paths));
    }

    /// Closes the list, keeping it for `space '`.
    pub(super) fn close_finder(&mut self) {
        self.last_finder = self.finder.take();
    }

    pub(super) fn finder_key(&mut self, key: KeyEvent) -> Outcome {
        let Some(f) = self.finder.as_mut() else {
            return Outcome::None;
        };
        let outcome = f.key(key);
        self.query_symbols();
        match outcome {
            finder::Outcome::None => {}
            finder::Outcome::Close => {
                self.close_finder();
                if self.open.is_empty() {
                    self.in_sidebar = true;
                }
            }
            finder::Outcome::Pick(it, finder::How::Here) => {
                self.close_finder();
                self.go_to(&it);
            }
            finder::Outcome::Pick(it, finder::How::Behind) => self.go_to(&it),
            finder::Outcome::Pick(it, finder::How::Rename) => {
                self.close_finder();
                self.go_to(&it);
                if self.current().is_some_and(|b| b.name == it.path) {
                    self.find_name(&it.text);
                    self.ask_rename();
                }
            }
            finder::Outcome::Pick(it, finder::How::Split { right }) => {
                let Some(host) = split::host() else {
                    self.notice = Some("no pane to split".into());
                    return Outcome::None;
                };
                self.close_finder();
                let line = it.line.unwrap_or_else(|| {
                    self.open
                        .iter()
                        .find(|o| o.buf.name == it.path)
                        .map_or(1, |o| o.buf.line_of(o.buf.sel.head) as u32 + 1)
                });
                if let Err(e) = split::open(&host, &self.root.join(&it.path), line, right) {
                    self.notice = Some(format!("couldn't open {}: {e}", it.path));
                }
            }
        }
        Outcome::None
    }

    /// Opens a picked item: a place found at its char, else a file at its line.
    pub(super) fn go_to(&mut self, it: &finder::Item) {
        // A file gone since the list was made isn't opened as a new one.
        if !self.open.iter().any(|o| o.buf.name == it.path)
            && let Err(e) = std::fs::metadata(self.root.join(&it.path))
        {
            self.notice = Some(format!("couldn't open {}: {e}", it.path));
            return;
        }
        let line = it.line.unwrap_or(0);
        match it.col {
            Some(col) => self.jump(&it.path, line.saturating_sub(1) as usize, col),
            None => {
                self.push_jump();
                match self.open(&it.path, line) {
                    Ok(()) if line > 0 => self.place(Place::Align(keymap::Align::Center)),
                    Ok(()) => {}
                    Err(e) => self.notice = Some(format!("couldn't open {}: {e}", it.path)),
                }
            }
        }
    }
}
