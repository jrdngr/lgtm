//! The notes: an editor on one buffer that no file backs. Its lines go to agents as text, and
//! `:w` writes a copy.

use std::path::Path;

use super::{Editor, Open, Outcome};
use crate::edit::buffer::Buffer;
use crate::edit::keys::Action;

/// The note's name, which picks its highlighting.
const NAME: &str = "notes.md";

/// The `space` keys only the notes have.
const NOTE_ONLY: &[&str] = &["space y", "space A"];

/// The `space` keys the notes leave out.
const FILE_ONLY: &[&str] = &[
    "space o", "space /", "space '", "space f", "space b", "space O", "space m",
];

impl Editor {
    /// The notes, empty, for the workspace at `root`.
    pub fn notes(root: &Path) -> Self {
        let mut e = Self::new(root);
        e.scratch = true;
        e.files = false;
        e.modes = vec![];
        e.notice = None;
        let path = std::env::temp_dir().join(format!("lgtm-notes-{}.md", std::process::id()));
        e.open.push(Open::new(Buffer::with_text(&path, NAME, "")));
        e
    }

    /// Whether the keys `seq` do anything here.
    pub(super) fn has_key(&self, seq: &str) -> bool {
        let only = if self.scratch { FILE_ONLY } else { NOTE_ONLY };
        !only.contains(&seq)
    }

    /// The whole note.
    pub fn note(&self) -> String {
        self.open
            .first()
            .map(|o| o.buf.text.to_string())
            .unwrap_or_default()
    }

    /// What `action` comes to in the notes, where it differs from a file's: lines go to agents
    /// as text, and what opens or shows files does nothing. `None` elsewhere.
    pub(super) fn scratch_outcome(&mut self, action: &Action) -> Option<Outcome> {
        if *action == Action::Notes {
            return Some(Outcome::Notes);
        }
        if !self.scratch {
            return None;
        }
        match action {
            Action::SendToAgent => {
                let b = &self.open.first()?.buf;
                let (from, to) = (b.line_of(b.sel.from()), b.line_of(b.sel.to()));
                let end = if to < b.last_line() {
                    b.line_start(to + 1)
                } else {
                    b.len()
                };
                let text = b.slice(b.line_start(from), end);
                Some(Outcome::Mention(text.trim_end_matches('\n').to_string()))
            }
            Action::SendNote => Some(Outcome::Mention(self.note().trim_end().to_string())),
            Action::Pick(_)
            | Action::Sidebar
            | Action::ToggleSidebar
            | Action::Split { .. }
            | Action::Divider { .. }
            | Action::Reveal
            | Action::CycleFile { .. } => Some(Outcome::None),
            _ => None,
        }
    }

    /// Puts the whole note on the clipboard.
    pub(super) fn copy_note(&mut self) {
        if !self.scratch {
            return;
        }
        match lgtm_tui_kit::clipboard::copy(&self.note()) {
            Ok(()) => self.notice = Some("copied".into()),
            Err(e) => self.notice = Some(format!("couldn't copy: {e}")),
        }
    }

    /// Runs a `:` command in the notes. `None` for one that works as in a file.
    pub(super) fn scratch_command(&mut self, line: &str) -> Option<Outcome> {
        if !self.scratch {
            return None;
        }
        let (name, arg) = line.split_once(' ').unwrap_or((line, ""));
        let arg = arg.trim();
        match name {
            "w" | "w!" if !arg.is_empty() => self.write_note(arg, name == "w!"),
            "q" | "qa" | "q!" | "qa!" => return Some(Outcome::Quit),
            "w" | "w!" | "wa" | "wq" | "x" | "wq!" | "x!" | "wqa" | "xa" | "wqa!" | "xa!" => {
                self.notice = Some("no file name".into())
            }
            "e" | "open" | "o" | "edit" | "vsplit" | "vs" | "split" | "sp" | "close" | "c"
            | "close!" | "c!" | "wc" | "wc!" | "wclose" | "raw" | "resolve" | "reload" => {
                self.notice = Some(format!("no command {name}"))
            }
            _ => return None,
        }
        Some(Outcome::None)
    }

    /// Writes the note to `path`, from the current directory or whole. The note stays as it
    /// was, with no file. Asks first when the file is there, unless `force`.
    fn write_note(&mut self, path: &str, force: bool) {
        let name = self.name_of(path);
        match !force && self.root.join(&name).exists() {
            true => self.ask_overwrite(&name),
            false => self.write_note_to(&name),
        }
    }

    pub(super) fn write_note_to(&mut self, name: &str) {
        let full = self.root.join(name);
        let written = full
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&full, self.note()));
        self.notice = Some(match written {
            Ok(()) => {
                self.saved = true;
                format!("wrote {name}")
            }
            Err(e) => format!("couldn't write {name}: {e}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};
    use super::*;

    fn last(e: &mut Editor, keys: &str) -> Outcome {
        let mut out = Outcome::None;
        for key in crate::edit::spec::keys(keys) {
            out = e.key(key);
        }
        out
    }

    fn typed(text: &str) -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Editor::notes(dir.path());
        press(&mut e, &format!("i{}<esc>gg", text.replace('\n', "<ret>")));
        (dir, e)
    }

    #[test]
    fn space_a_sends_the_selected_lines_text_and_space_shift_a_the_whole_note() {
        let (_dir, mut e) = typed("one\ntwo\nthree\n");
        let out = last(&mut e, "j<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "two"));
        let out = last(&mut e, "xx<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "two\nthree"));
        let out = last(&mut e, "<space>A");
        assert!(matches!(out, Outcome::Mention(t) if t == "one\ntwo\nthree"));
    }

    #[test]
    fn colon_w_writes_a_copy_and_the_note_keeps_no_file() {
        let (dir, mut e) = typed("todo\n");
        press(&mut e, ":w<ret>");
        assert_eq!(e.notice.as_deref(), Some("no file name"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let file = dir.path().join("plan.md");
        press(&mut e, &format!(":w {}<ret>", file.display()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "todo\n");
        assert_eq!(e.current().unwrap().name, NAME);
        assert!(matches!(last(&mut e, ":q<ret>"), Outcome::Quit));
    }

    #[test]
    fn the_notes_offer_their_own_space_keys_and_leave_out_the_files() {
        let (_dir, mut e) = typed("x\n");
        press(&mut e, "<space>");
        let menu: Vec<String> = e.pending_menu().into_iter().map(|(k, _)| k).collect();
        assert!(menu.iter().any(|k| k == "y") && menu.iter().any(|k| k == "A"));
        assert!(!menu.iter().any(|k| k == "f" || k == "e"));
        assert!(matches!(last(&mut e, "f"), Outcome::None));
        assert!(e.finder.is_none());
        assert!(matches!(last(&mut e, "<space>n"), Outcome::Notes));

        let (_dir, mut e) = editor_on("x\n");
        press(&mut e, "<space>");
        let menu: Vec<String> = e.pending_menu().into_iter().map(|(k, _)| k).collect();
        assert!(menu.iter().any(|k| k == "n") && !menu.iter().any(|k| k == "y"));
        assert!(matches!(last(&mut e, "n"), Outcome::Notes));
    }
}
