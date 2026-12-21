//! Drawing the screen that's up.

use super::App;
use crate::tui::drawer::Drawer;
use crate::tui::frame::{Chrome, Over};
use crate::tui::notes::draw_beside;
use crate::tui::paint::Canvas;
use crate::tui::{Screen, spinner};

impl App {
    pub(super) fn draw(&mut self, c: &mut Canvas) {
        if self.screen == Screen::Issues {
            self.draw_issues(c);
            return;
        }
        let in_editor = self.screen == Screen::Editor;
        let e = &mut self.buffers;
        if let Some(r) = self.review.as_mut().filter(|_| !in_editor) {
            r.unsaved = e.unsaved().into_iter().map(str::to_string).collect();
        }
        let mut chrome = match self.review.as_ref().filter(|_| !in_editor) {
            Some(r) => Chrome::review(r, self.shift),
            None if in_editor => Chrome::editor(e),
            None => return,
        };
        let r = self.review.as_mut().filter(|_| !in_editor);
        if self.drawer.is_open() {
            let d = &mut self.drawer;
            d.busy = self
                .busy
                .map(|(doing, since)| format!("{} {doing}…", spinner(since)));
            let over = Over {
                help: self.help.as_mut(),
                ..Over::default()
            };
            chrome.with_drawer(d).draw(c, over, |c, body| {
                match r {
                    Some(r) => r.draw_diff_only(c, Drawer::beside(body)),
                    None => e.draw(c, Drawer::beside(body)),
                }
                d.draw(c, body);
            });
            return;
        }
        let notes = self.notes.as_mut().filter(|n| n.open);
        if let Some(n) = notes.as_ref().filter(|n| n.focused) {
            let left = chrome.title.0;
            chrome = Chrome::editor(&n.editor);
            chrome.title.0 = left;
        }
        let over = Over {
            pick: self.agent_pick.as_ref(),
            help: self.help.as_mut(),
        };
        chrome.draw(c, over, |c, body| match (notes, r) {
            (None, Some(r)) => r.draw(c, body),
            (None, None) => e.draw(c, body),
            (Some(n), Some(r)) => draw_beside(c, n, body, |c, rest| r.draw_diff_only(c, rest)),
            (Some(n), None) => draw_beside(c, n, body, |c, rest| e.draw_without_tree(c, rest)),
        });
    }
}
