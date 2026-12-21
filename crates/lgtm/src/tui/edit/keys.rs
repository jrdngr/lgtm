//! The editor's keys and pastes, and what each action does.

use lgtm_tui_kit::{clipboard, markdown as preview, mode};
use ratatui::crossterm::event::KeyEvent;

use super::scroll::Place;
use super::{Editor, Outcome, jumps, prompt};
use crate::edit::buffer::Sel;
use crate::edit::keymap;
use crate::edit::keys::{Action, Mode, View};
use crate::tui::{resolve, width};

impl Editor {
    /// Takes text the terminal pasted: into the line being typed or the list's query, else
    /// the text.
    pub fn paste(&mut self, text: &str) {
        self.notice = None;
        if self.prompt.is_some() {
            self.type_in(text);
            return;
        }
        if let Some(f) = self.finder.as_mut() {
            f.paste(text);
            return;
        }
        if self.in_sidebar || self.previewing() {
            return;
        }
        if let Some(r) = self.open.get_mut(self.cur).and_then(|o| o.resolve.as_mut()) {
            r.paste(text);
            return;
        }
        self.close_menu();
        if let Some(open) = self.open.get_mut(self.cur) {
            self.keys
                .put_text(&mut open.buf, &text.replace("\r\n", "\n"));
        }
    }

    /// ⌘C copies the selection and ⌘V pastes, where the terminal passes them on.
    pub(super) fn command_key(&mut self, key: &KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        if !key.modifiers.contains(KeyModifiers::SUPER)
            || self.prompt.is_some()
            || self.resolver().is_some()
            || self.previewing()
        {
            return false;
        }
        match key.code {
            KeyCode::Char('c') => {
                if let Some(b) = self.current().filter(|b| b.len() > 0) {
                    let text = b.slice(b.sel.from(), b.sel.to() + 1);
                    self.act(Action::Copy(text));
                }
                true
            }
            KeyCode::Char('v') => {
                match clipboard::paste() {
                    Ok(text) => self.paste(&text),
                    Err(e) => self.notice = Some(format!("couldn't paste: {e}")),
                }
                true
            }
            _ => false,
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        self.notice = None;
        self.drop_stale_menu();
        if let Some(o) = self.open.get_mut(self.cur) {
            o.loose = false;
        }
        if self.hover_key(&key) || self.actions_key(&key) {
            return Outcome::None;
        }
        if self.finder.is_none() && !self.in_sidebar && self.command_key(&key) {
            return Outcome::None;
        }
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if self.finder.is_some() {
            return self.finder_key(key);
        }
        if self.bare() {
            match self.leader.key(&key, &self.modes) {
                mode::Press::Pass => {}
                mode::Press::Held => return Outcome::None,
                mode::Press::Switch(to) => return self.switch(to),
                mode::Press::Other(c) => {
                    match c {
                        'f' if self.in_sidebar && !self.open.is_empty() => self.leave_sidebar(),
                        'j' => return Outcome::Revisions,
                        'n' => return Outcome::Notes,
                        'O' => self.reveal(),
                        _ => {}
                    }
                    return Outcome::None;
                }
            }
        }
        if self.in_sidebar || self.open.is_empty() {
            self.in_sidebar = true;
            self.sidebar_key(key);
            return Outcome::None;
        }
        if std::mem::take(&mut self.divider) == width::Divider::Moving
            && let Some(step) = width::angle(&key)
        {
            self.move_divider(step);
            return Outcome::None;
        }
        if let Some(r) = self.open.get_mut(self.cur).and_then(|o| o.resolve.as_mut()) {
            match r.key(key) {
                resolve::Outcome::None => {}
                resolve::Outcome::Command => self.act(Action::Command),
                resolve::Outcome::Notice(n) => self.notice = Some(n),
                resolve::Outcome::Copy(text) => self.act(Action::Copy(text)),
            }
            return Outcome::None;
        }
        if self.previewing() && self.window_key(key) {
            return Outcome::None;
        }
        if self.previewing()
            && let Some(outcome) = self.preview_space_key(key)
        {
            return outcome;
        }
        if let Some(p) = self.open.get_mut(self.cur).and_then(|o| o.preview.as_mut()) {
            match p.key(key) {
                preview::Outcome::None => {}
                preview::Outcome::Command => self.act(Action::Command),
                preview::Outcome::Close => self.toggle_preview(),
            }
            return Outcome::None;
        }
        let inserting = self.keys.mode == Mode::Insert;
        if inserting && (self.signature_key(&key) || self.menu_key(&key)) {
            return Outcome::None;
        }
        self.map_jumps();
        let Some(open) = self.open.get_mut(self.cur) else {
            return Outcome::None;
        };
        open.derive();
        let hidden = open.folds.hidden();
        let view = View {
            height: self.height,
            hidden: &hidden,
            wrap: self.wrap.then_some(self.text_width),
        };
        let before = (open.buf.sel, open.buf.extra.clone());
        let action = self.keys.press(&mut open.buf, key, view);
        match self.keys.take_ran() {
            Some(cmd) if cmd.jumps() => {
                let b = &open.buf;
                self.jumps.push(jumps::Jump {
                    name: b.name.clone(),
                    sel: before.0,
                    extra: before.1,
                });
            }
            Some(keymap::Cmd::SearchNext | keymap::Cmd::SearchPrev) => {
                open.place = Some(Place::CenterIfHidden);
            }
            _ => {}
        }
        if let Some(outcome) = self.scratch_outcome(&action) {
            return outcome;
        }
        let Some(open) = self.open.get_mut(self.cur) else {
            return Outcome::None;
        };
        if action == Action::SendToAgent {
            let b = &open.buf;
            let (from, to) = (b.line_of(b.sel.from()), b.line_of(b.sel.to()));
            return Outcome::Mention(crate::tui::mention::lines(&b.name, from + 1, to + 1));
        }
        if inserting {
            self.after_insert_key(&key);
        } else if self.keys.mode == Mode::Insert {
            self.ask_signature();
        }
        if action == Action::Revisions {
            return Outcome::Revisions;
        }
        if let Action::Mode(to) = action {
            if !self.modes.contains(&to) {
                return Outcome::None;
            }
            return self.switch(to);
        }
        self.act(action);
        Outcome::None
    }

    /// Runs `C-w` and the key after it through the text's keys, which leave the text alone
    /// for those. False for any other key.
    pub(super) fn window_key(&mut self, key: KeyEvent) -> bool {
        let starts = keymap::name(&key).as_deref() == Some("C-w");
        if !starts && !self.keys.pending().starts_with("C-w") {
            return false;
        }
        let Some(open) = self.open.get_mut(self.cur) else {
            return false;
        };
        let view = View {
            height: self.height,
            hidden: &[],
            wrap: None,
        };
        let action = self.keys.press(&mut open.buf, key, view);
        self.act(action);
        true
    }

    /// Does what a key asked of the screen.
    pub(super) fn act(&mut self, action: Action) {
        match action {
            Action::None => {}
            Action::Command => self.open_prompt(prompt::Line::Command),
            Action::Search => self.open_prompt(prompt::Line::Search),
            Action::SelectMatches { split } => self.open_prompt(prompt::Line::Matches { split }),
            Action::Copy(text) => {
                if let Err(e) = clipboard::copy(&text) {
                    self.notice = Some(format!("couldn't copy: {e}"));
                }
            }
            Action::Notice(n) => self.notice = Some(n),
            Action::Pick(kind) => self.pick(kind),
            Action::CycleFile { forward } => self.cycle_file(forward),
            Action::Preview => self.toggle_preview(),
            Action::Reveal => self.reveal(),
            Action::Code(code) => self.code(code),
            Action::Mode(_) | Action::SendToAgent | Action::Revisions => {}
            Action::Notes | Action::SendNote => {}
            Action::CopyNote => self.copy_note(),
            Action::Sidebar => {
                self.files = true;
                self.in_sidebar = true;
            }
            Action::ToggleSidebar => {
                // It flips what shows: a sidebar hidden for want of room comes up.
                let shown = self.sidebar_width > 0;
                self.files = !shown;
                self.files_asked = (!shown).then_some(self.body_width);
                self.in_sidebar = false;
            }
            Action::ToggleWrap => self.wrap = !self.wrap,
            Action::ToggleGuides => self.guides_on = !self.guides_on,
            Action::Split { right } => self.split(None, right),
            Action::Divider { right } => {
                self.move_divider(if right { width::STEP } else { -width::STEP })
            }
            Action::Scroll { rows, moved } => self.scroll_by(rows, moved),
            Action::Align(align) => self.place(Place::Align(align)),
            Action::JumpBack(n) => self.jump_back(n),
            Action::JumpForward(n) => self.jump_forward(n),
            Action::SaveJump => {
                self.push_jump();
                self.notice = Some("selection saved".into());
            }
            Action::Fold(fold) => {
                if let Some(open) = self.open.get_mut(self.cur) {
                    let b = &mut open.buf;
                    let line = b.line_of(b.sel.head);
                    open.folds.apply(fold, line);
                    // A fold closed over the cursor takes it to the line it shows on.
                    let over = open
                        .folds
                        .hidden()
                        .into_iter()
                        .find(|&(s, e)| s < line && line <= e);
                    if let Some((start, _)) = over {
                        b.sel = Sel::point(b.line_start(start));
                        b.extra.clear();
                    }
                }
            }
        }
    }

    /// Whether keys are going into text, so screen-wide keys like `?` aren't theirs.
    pub fn typing(&self) -> bool {
        if self.leader.active() {
            return true;
        }
        if let Some(r) = self.resolver() {
            return self.prompt.is_some() || self.finder.is_some() || r.typing();
        }
        self.prompt.is_some()
            || self.finder.is_some()
            || self.keys.mode == Mode::Insert
            || self.keys.waiting()
    }

    /// Whether a line or a list is open over the text, which takes keys like `C-o`.
    pub fn prompting(&self) -> bool {
        self.prompt.is_some() || self.finder.is_some()
    }
}
