//! The app's keys, mouse and pastes.

use std::time::Instant;

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};

use super::App;
use crate::tui::{Screen, drawer, edit, help, review, settings, term};

impl App {
    /// Takes what the terminal sent. Returns whether to leave: to quit, or to move to the
    /// workspace picked.
    pub(super) fn event(&mut self, ev: Event) -> bool {
        match ev {
            Event::Key(key) if term::is_shift(&key) => {
                self.shift = key.kind != KeyEventKind::Release;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                return self.key(term::plain(key)) || self.switch_to.is_some();
            }
            Event::Paste(text) => self.paste(&text),
            Event::Mouse(ev) => {
                self.mouse(ev);
                return self.switch_to.is_some();
            }
            _ => {}
        }
        false
    }

    /// Pastes into whatever keys type into.
    fn paste(&mut self, text: &str) {
        if let Some(h) = self.help.as_mut() {
            return h.paste(text);
        }
        if self.agent_pick.is_some() {
            return;
        }
        if self.screen == Screen::Issues {
            return self.issues_paste(text);
        }
        if self.notes_active() {
            if let Some(n) = self.notes.as_mut() {
                n.editor.paste(text);
            }
            return;
        }
        if self.drawer.is_open() {
            return self.drawer.paste(text);
        }
        match self.screen {
            Screen::Editor => self.buffers.paste(text),
            _ => {
                if let Some(r) = self.review.as_mut() {
                    r.paste(text);
                }
            }
        }
    }

    fn mouse(&mut self, ev: MouseEvent) {
        if self.help.is_some() {
            return;
        }
        if self.screen == Screen::Issues {
            return self.issues_mouse(ev);
        }
        if self.drawer.is_open() {
            if self.drawer.contains(ev.column, ev.row) {
                let outcome = self.drawer.mouse(ev);
                self.drawer_outcome(outcome);
            }
            return;
        }
        if self.notes.as_mut().is_some_and(|n| n.mouse(ev)) {
            return;
        }
        match self.screen {
            Screen::Editor => self.buffers.mouse(ev),
            _ => {
                if let Some(r) = self.review.as_mut() {
                    r.mouse(ev, self.store.as_mut());
                }
            }
        }
    }

    /// Handles a key. Returns whether to quit.
    fn key(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Char('c')
            && key.modifiers.contains(KeyModifiers::SUPER)
            && let Some(text) = self.selection()
        {
            match lgtm_tui_kit::clipboard::copy(&text) {
                Ok(()) => self.notice("copied".into()),
                Err(e) => self.notice(format!("couldn't copy: {e}")),
            }
            return false;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        let over_text = self.screen == Screen::Editor && !self.drawer.is_open();
        if let Some(h) = self.help.as_mut() {
            if !h.key(&key) {
                self.help = None;
            }
            return false;
        }
        if let Some(pick) = self.agent_pick.take() {
            if let Some(n) = pick.key(key) {
                self.notice(n);
            }
            return false;
        }
        if self.screen == Screen::Issues {
            if key.code == KeyCode::Char('?') && self.issues_take_help() {
                self.help = Some(help::Help::default());
                return false;
            }
            return self.issues_key(key);
        }
        if self.notes_active() {
            return self.notes_key(key);
        }
        if key.code == KeyCode::Char('o')
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !(over_text && (self.buffers.takes_jumps() || self.buffers.prompting()))
        {
            self.back();
            return false;
        }
        if self.screen == Screen::Editor && self.drawer.is_open() {
            if key.code == KeyCode::Char('?') && !self.drawer.typing() {
                self.help = Some(help::Help::default());
                return false;
            }
            let outcome = self.drawer.key(key);
            self.drawer_outcome(outcome);
            return false;
        }
        if self.screen == Screen::Editor {
            if key.code == KeyCode::Char('?') && !self.buffers.typing() {
                self.help = Some(help::Help::default());
                return false;
            }
            let outcome = self.buffers.key(key);
            if self.buffers.files != self.settings.files
                || self.buffers.files_width != self.settings.editor_files_width
                || self.buffers.heat_on() != self.settings.heat
                || self.buffers.wrap != self.settings.editor_wrap
                || self.buffers.guides_on != self.settings.editor_guides
                || self.buffers.render_markdown != self.settings.render_markdown
            {
                self.settings.files = self.buffers.files;
                self.settings.editor_wrap = self.buffers.wrap;
                self.settings.editor_guides = self.buffers.guides_on;
                self.settings.render_markdown = self.buffers.render_markdown;
                self.settings.editor_files_width = self.buffers.files_width;
                self.settings.heat = self.buffers.heat_on();
                settings::save(&self.settings);
                if let Some(r) = self.review.as_mut() {
                    r.apply(&self.settings);
                }
            }
            return match outcome {
                edit::Outcome::None => false,
                edit::Outcome::Review(path, line, text) => {
                    self.show_review(&path, line, &text);
                    false
                }
                edit::Outcome::Mention(text) => {
                    self.mention(text);
                    false
                }
                edit::Outcome::Issues => {
                    self.show_issues(None);
                    false
                }
                edit::Outcome::Revisions => {
                    self.show_revisions();
                    false
                }
                edit::Outcome::Notes => {
                    self.toggle_notes();
                    false
                }
                edit::Outcome::Quit => true,
            };
        }
        let typing = match self.review.as_ref() {
            _ if self.drawer.is_open() => self.drawer.typing(),
            Some(r) => r.typing(),
            None => false,
        };
        if key.code == KeyCode::Char('?') && !typing {
            self.help = Some(help::Help::default());
            return false;
        }
        if self.drawer.is_open() {
            let outcome = self.drawer.key(key);
            self.drawer_outcome(outcome);
            return false;
        }
        if let Some(r) = self.review.as_mut() {
            let outcome = r.key(key, self.store.as_mut());
            let settings = r.settings(&self.settings);
            if settings != self.settings {
                settings::save(&settings);
                self.buffers.files = settings.files;
                self.settings = settings;
            }
            match outcome {
                review::Outcome::Quit { force: true } => return self.drop_unsaved(),
                review::Outcome::Quit { force: false } => return self.may_leave(),
                review::Outcome::Editor(at) => self.show_editor(at),
                review::Outcome::Pick(kind) => {
                    self.show_editor(None);
                    self.buffers.pick(kind);
                }
                review::Outcome::Pull => {
                    let pr = r.pr().map(|(_, n)| n.to_string()).or(self.pr.clone());
                    r.pulling = Some(Instant::now());
                    self.loader.pull(r.id, pr, r.bookmarks());
                }
                review::Outcome::Mention(text) => self.mention(text),
                review::Outcome::Issues => self.show_issues(None),
                review::Outcome::Revisions => self.show_revisions(),
                review::Outcome::Notes => self.toggle_notes(),
                review::Outcome::Yank(r) => self.yank(r),
                review::Outcome::None => {}
            }
        }
        false
    }

    /// Acts on what a key or click in the revisions drawer asked for.
    pub(super) fn drawer_outcome(&mut self, outcome: drawer::Outcome) {
        match outcome {
            drawer::Outcome::Open(target) => {
                if self.screen == Screen::Editor {
                    self.review_back = Some(Screen::Editor);
                }
                self.open(target);
            }
            drawer::Outcome::Versions(revs) => {
                for rev in revs {
                    self.loader.versions(rev);
                }
            }
            drawer::Outcome::Jj(action) => self.act(action),
            drawer::Outcome::Bookmarks(rev) => self.loader.bookmarks(rev),
            drawer::Outcome::PushPlan(revs) => {
                self.busy = Some(("checking the push", Instant::now()));
                self.loader.push_plan(revs);
            }
            drawer::Outcome::Mode(to) => self.switch(to),
            drawer::Outcome::ListWorkspaces => self.loader.workspaces(),
            drawer::Outcome::Workspace(root) => {
                if self.may_leave() {
                    self.switch_to = Some(root);
                }
            }
            drawer::Outcome::None => {}
        }
    }
}
