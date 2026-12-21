//! Drawing the screen that's up.

use lgtm_tui_kit::{flow, keybar};

use super::App;
use crate::tui::paint::Canvas;
use crate::tui::review::Review;
use crate::tui::theme::{self, CYAN, PANEL, RED};
use crate::tui::{Screen, drawer, frame, help, spinner};

impl App {
    pub(super) fn draw(&mut self, c: &mut Canvas) {
        if self.screen == Screen::Issues {
            self.draw_issues(c);
            return;
        }
        if self.screen == Screen::Editor && self.drawer.is_open() {
            self.drawer.busy = self
                .busy
                .map(|(doing, since)| format!("{} {doing}…", spinner(since)));
            frame::draw_editor_with_drawer(
                c,
                &mut self.buffers,
                &mut self.drawer,
                self.help.as_mut(),
            );
            return;
        }
        if self.screen == Screen::Editor {
            frame::draw_editor(
                c,
                &mut self.buffers,
                self.help.as_mut(),
                self.agent_pick.as_ref(),
                self.notes.as_mut(),
            );
            return;
        }
        let unsaved = self
            .buffers
            .unsaved()
            .into_iter()
            .map(str::to_string)
            .collect();
        let Some(r) = self.review.as_mut() else {
            return;
        };
        r.unsaved = unsaved;
        if self.drawer.is_open() {
            self.drawer.busy = self
                .busy
                .map(|(doing, since)| format!("{} {doing}…", spinner(since)));
            draw_with_drawer(c, r, &mut self.drawer, self.help.as_mut());
            return;
        }
        if self.notes.as_ref().is_some_and(|n| n.open) {
            self.draw_review_with_notes(c);
            return;
        }
        let Some(r) = self.review.as_mut() else {
            return;
        };
        let width = c.area.width;
        let bottom = c.area.bottom().saturating_sub(1);
        let (left, right) = r.title();
        let prompt = r.prompt().map(|(t, at, o)| (t, at, o.to_vec()));
        let hints = r.hints(self.shift);
        let badge = Some(("REV", CYAN));
        let foot = match prompt {
            Some(_) => 1,
            None => keybar::rows(width, badge, &hints),
        };
        let Some(body) = frame::frame(c, left, &right, foot) else {
            return;
        };
        r.draw(c, body);
        if let Some((text, cursor, offers)) = prompt {
            keybar::prompt_at(c, bottom, &text, cursor, &offers);
            keybar::menu(c, body, &r.command_menu());
            return;
        }
        keybar::draw_badged(c, bottom, badge, &hints);
        keybar::menu(c, body, &r.space_menu());
        if let Some(pick) = &self.agent_pick {
            keybar::menu(c, body, &pick.menu());
        }
        if let Some(h) = self.help.as_mut() {
            h.draw(c, body, &r.help_groups());
        }
    }
}

/// The review with the revisions drawer open in its file list's place, and the drawer's keys.
fn draw_with_drawer(
    c: &mut Canvas,
    r: &mut Review,
    d: &mut drawer::Drawer,
    help: Option<&mut help::Help>,
) {
    let bottom = c.area.bottom().saturating_sub(1);
    let (left, mut right) = r.title();
    if let Some(n) = &d.notice {
        right = vec![flow::Piece::new(2, n.clone(), theme::fg(RED).bg(PANEL))];
    }
    let prompt = d.prompt();
    let hints = d.hints();
    let badge = Some(("REV", CYAN));
    let foot = match prompt {
        Some(_) => 1,
        None => keybar::rows(c.area.width, badge, &hints),
    };
    let Some(body) = frame::frame(c, left, &right, foot) else {
        return;
    };
    r.draw_diff_only(c, drawer::Drawer::beside(body));
    d.draw(c, body);
    match prompt {
        Some((text, cursor)) => keybar::prompt_at(c, bottom, &text, cursor, &[]),
        None => {
            keybar::draw_badged(c, bottom, badge, &hints);
        }
    }
    keybar::menu(c, body, &d.leader_menu());
    if let Some(h) = help {
        h.draw(c, body, &drawer::help_groups(d.picker.git));
    }
}
