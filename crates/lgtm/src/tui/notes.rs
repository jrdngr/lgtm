//! The notes: a scratch editor in a panel over the file list's side, kept until lgtm quits.

use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use super::edit::{Editor, Outcome};
use super::paint::Canvas;
use super::theme::{ACCENT, CYAN, HAIR};
use super::{frame, keybar};

pub struct Notes {
    pub editor: Editor,
    /// Whether the panel shows.
    pub open: bool,
    /// Whether keys go to it, while it shows.
    pub focused: bool,
    /// Where it was last drawn.
    area: Rect,
}

impl Notes {
    pub fn new(root: &Path) -> Self {
        Self {
            editor: Editor::notes(root),
            open: false,
            focused: false,
            area: Rect::default(),
        }
    }

    /// Whether keys go to the notes.
    pub fn active(&self) -> bool {
        self.open && self.focused
    }

    /// `space n`: shows the notes and gives them keys, or hides them when they have keys.
    pub fn toggle(&mut self) {
        let hide = self.active();
        self.open = !hide;
        self.focused = !hide;
    }

    /// The panel's place in `body`, half of it on the file list's side, and the rest.
    pub fn split(body: Rect) -> (Rect, Rect) {
        let (side, _, rest) = super::side::split(body, body.width / 2);
        (side, rest)
    }

    /// Draws the notes framed in `area`.
    pub fn draw(&mut self, c: &mut Canvas, area: Rect) {
        self.area = area;
        let color = if self.focused { ACCENT } else { HAIR };
        super::workspaces::frame(c, area, "Notes", color);
        if area.width < 4 || area.height < 3 {
            return;
        }
        let inner = Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 2);
        self.editor.draw(c, inner);
    }

    /// Takes a click or the wheel: over the panel it goes to the notes, which take keys
    /// after a click. Returns whether it was theirs; a click elsewhere gives keys back.
    pub fn mouse(&mut self, ev: MouseEvent) -> bool {
        if !self.open {
            return false;
        }
        let over = self.area.contains((ev.column, ev.row).into());
        let click = matches!(ev.kind, MouseEventKind::Down(_));
        if click {
            self.focused = over;
        }
        if over {
            self.editor.mouse(ev);
        }
        over
    }
}

/// Draws the unfocused of the notes and `main` first, then the focused one, so only its
/// cursor shows.
pub fn draw_beside(
    c: &mut Canvas,
    notes: &mut Notes,
    body: Rect,
    mut main: impl FnMut(&mut Canvas, Rect),
) {
    let (panel, rest) = Notes::split(body);
    if notes.focused {
        main(c, rest);
        c.bar = None;
        notes.draw(c, panel);
    } else {
        notes.draw(c, panel);
        c.bar = None;
        main(c, rest);
    }
}

impl super::App {
    /// The notes, when they show and take keys.
    pub(super) fn notes_active(&self) -> bool {
        self.notes.as_ref().is_some_and(Notes::active) && !self.drawer.is_open()
    }

    /// `space n`: shows the notes, made on first use, or hides them.
    pub(super) fn toggle_notes(&mut self) {
        self.notes
            .get_or_insert_with(|| Notes::new(&self.root))
            .toggle();
    }

    /// Handles a key while the notes have keys. Returns whether to quit.
    pub(super) fn notes_key(&mut self, key: KeyEvent) -> bool {
        let Some(n) = self.notes.as_mut() else {
            return false;
        };
        if key.code == KeyCode::Char('?') && !n.editor.typing() {
            self.help = Some(super::help::Help::default());
            return false;
        }
        let outcome = n.editor.key(key);
        if std::mem::take(&mut n.editor.saved) {
            self.loader.decor();
        }
        match outcome {
            Outcome::Notes => self.toggle_notes(),
            Outcome::Mention(text) => self.mention(text),
            Outcome::Revisions => self.show_revisions(),
            Outcome::Quit => {
                if !self.buffers.blocks_quit() {
                    return true;
                }
                self.screen = super::Screen::Editor;
                if let Some(n) = self.notes.as_mut() {
                    n.focused = false;
                }
            }
            Outcome::None | Outcome::Review(..) | Outcome::Issues => {}
        }
        false
    }
}

impl super::App {
    /// The review with the notes over its file list's side.
    pub(super) fn draw_review_with_notes(&mut self, c: &mut Canvas) {
        let (Some(r), Some(n)) = (self.review.as_mut(), self.notes.as_mut()) else {
            return;
        };
        let bottom = c.area.bottom().saturating_sub(1);
        let (left, right) = r.title();
        if !n.focused {
            let hints = r.hints(self.shift);
            let badge = Some(("REV", CYAN));
            let prompt = r.prompt().map(|(t, o)| (t, o.to_vec()));
            let foot = match prompt {
                Some(_) => 1,
                None => keybar::rows(c.area.width, badge, &hints),
            };
            let Some(body) = frame::frame(c, left, &right, foot) else {
                return;
            };
            draw_beside(c, n, body, |c, rest| r.draw_diff_only(c, rest));
            if let Some((text, offers)) = prompt {
                keybar::prompt(c, bottom, &text, &offers);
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
            return;
        }
        let e = &n.editor;
        let (prompt, badge, hints) = (e.prompt(), Some(e.badge()), e.hints());
        let (pending, groups) = (e.pending_menu(), e.help_groups());
        let foot = match prompt {
            Some(_) => 1,
            None => keybar::rows(c.area.width, badge, &hints),
        };
        let Some(body) = frame::frame(c, left, &e.title().1, foot) else {
            return;
        };
        draw_beside(c, n, body, |c, rest| r.draw_diff_only(c, rest));
        if let Some((text, cursor)) = prompt {
            keybar::prompt_at(c, bottom, &text, cursor, &[]);
            let (menu, picked) = n.editor.command_menu();
            keybar::menu_picked(c, body, &menu, picked);
            return;
        }
        keybar::draw_badged(c, bottom, badge, &hints);
        keybar::menu(c, body, &pending);
        if let Some(pick) = &self.agent_pick {
            keybar::menu(c, body, &pick.menu());
        }
        if let Some(h) = self.help.as_mut() {
            h.draw(c, body, &groups);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton};

    fn click(column: u16) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row: 2,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn clicks_and_space_n_move_keys_to_the_notes_and_space_n_in_them_hides_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut n = Notes::new(dir.path());
        n.toggle();
        assert!(n.active());
        n.area = Rect::new(0, 0, 10, 10);
        assert!(!n.mouse(click(20)));
        assert!(n.open && !n.focused);
        n.toggle();
        assert!(n.active());
        n.mouse(click(20));
        assert!(n.mouse(click(3)));
        assert!(n.active());
        n.toggle();
        assert!(!n.open && !n.mouse(click(3)));
    }
}
