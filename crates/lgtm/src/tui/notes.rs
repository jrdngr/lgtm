//! The notes: a scratch editor in a panel over the file list's side, kept until lgtm quits.

use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use super::edit::{Editor, Outcome};
use super::paint::Canvas;
use super::theme::{ACCENT, HAIR};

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
            Outcome::Quit => return self.may_leave(),
            Outcome::None | Outcome::Review(..) | Outcome::Issues => {}
        }
        false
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
