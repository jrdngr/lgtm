//! Renaming the symbol at the cursor and formatting the file, by the edits its server makes.

use std::path::PathBuf;

use lgtm_lsp::{At, FileEdit, pos};

use super::Editor;
use super::prompt::Line;
use crate::edit::buffer::{Buffer, Sel};

/// Edits asked for, and the open buffers' versions then, which they're for.
pub struct Edits {
    ticket: u64,
    versions: Vec<(PathBuf, u64)>,
    /// What a symbol is being renamed to, or `None` for formatting.
    name: Option<String>,
}

/// The word at the cursor, or at the end of the selection when that ends in space, as `w`
/// leaves it: its first char and its text.
fn symbol(b: &Buffer) -> Option<(usize, String)> {
    let is_word = |i: usize| b.char(i).is_some_and(|c| c.is_alphanumeric() || c == '_');
    let head = b.sel.head;
    let at = match is_word(head) {
        true => head,
        false => (b.sel.from()..=b.sel.to()).rev().find(|&i| is_word(i))?,
    };
    let from = (0..at)
        .rev()
        .take_while(|&i| is_word(i))
        .last()
        .unwrap_or(at);
    let to = (at..b.len())
        .take_while(|&i| is_word(i))
        .last()
        .unwrap_or(at);
    Some((from, b.slice(from, to + 1)))
}

impl Editor {
    /// Whether the file in view has a server. Says why when it has none.
    pub(super) fn has_server(&mut self) -> bool {
        let Some(o) = self.open.get(self.cur) else {
            return false;
        };
        let has = self.servers.lsp.has(&o.real);
        if !has {
            self.notice = Some(self.servers.lsp.why_none(&o.real));
        }
        has
    }

    /// Puts the cursor on the first word from it on in its line that's in the symbol name
    /// `name`: a server can place a symbol at its keyword.
    pub(super) fn find_name(&mut self, name: &str) {
        let Some(b) = self.open.get_mut(self.cur).map(|o| &mut o.buf) else {
            return;
        };
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let head = b.sel.head;
        let line: Vec<char> = (head..b.len())
            .map_while(|i| b.char(i).filter(|c| *c != '\n'))
            .collect();
        let mut at = head;
        for word in line.chunk_by(|a, b| is_word(*a) == is_word(*b)) {
            let text: String = word.iter().collect();
            if is_word(word[0]) && name.split(|c| !is_word(c)).any(|w| w == text) {
                b.sel = Sel::point(at);
                return;
            }
            at += word.len();
        }
    }

    /// Asks for the new name of the symbol at the cursor.
    pub(super) fn ask_rename(&mut self) {
        let Some((_, word)) = self.current().and_then(symbol) else {
            self.notice = Some("no symbol here".into());
            return;
        };
        self.open_prompt(Line::Rename);
        if let Some(p) = self.prompt.as_mut() {
            p.input.set(&word);
            p.about = word;
        }
    }

    /// Renames the symbol at the cursor, `was`, to `name`.
    pub(super) fn rename_symbol(&mut self, was: &str, name: &str) {
        if name.is_empty() || name == was {
            return;
        }
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let Some((at, _)) = symbol(&o.buf) else {
            return;
        };
        let at = At {
            path: &o.real,
            text: &o.buf.text,
            version: o.buf.version,
            at,
        };
        let ticket = self.servers.lsp.rename(at, name);
        self.expect_edits(ticket, Some(name.to_string()));
    }

    pub(super) fn format(&mut self) {
        if !self.has_server() {
            return;
        }
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let unit = crate::edit::motion::indent_unit(&o.buf);
        let tab = match unit.starts_with('\t') {
            true => 4,
            false => unit.chars().count(),
        };
        let ticket = self.servers.lsp.format(
            &o.real,
            (&o.buf.text, o.buf.version),
            (tab, !unit.starts_with('\t')),
        );
        self.expect_edits(ticket, None);
    }

    fn expect_edits(&mut self, ticket: Option<u64>, name: Option<String>) {
        let versions = self.open.iter().map(|o| (o.real.clone(), o.buf.version));
        self.servers.edits = ticket.map(|ticket| Edits {
            ticket,
            versions: versions.collect(),
            name,
        });
    }

    /// Makes the edits a rename or formatting asked for, unless a file they're in changed
    /// since.
    pub(super) fn edits_came(&mut self, ticket: u64, edits: &[FileEdit], enc: pos::Encoding) {
        let Some(asked) = self.servers.edits.take_if(|e| e.ticket == ticket) else {
            return;
        };
        let edits: Vec<FileEdit> = edits
            .iter()
            .filter(|f| !f.edits.is_empty())
            .cloned()
            .collect();
        let changed = edits.iter().any(|f| {
            let now = self.open.iter().find(|o| o.real == f.path);
            let then = asked.versions.iter().find(|(path, _)| *path == f.path);
            now.is_some_and(|o| then.is_none_or(|(_, v)| *v != o.buf.version))
        });
        if changed {
            self.notice = Some("the text changed meanwhile, so nothing was edited".into());
            return;
        }
        self.apply_edits(&edits, enc);
        let Some(name) = asked.name.filter(|_| self.notice.is_none()) else {
            return;
        };
        self.notice = match edits.as_slice() {
            [] => Some(format!("nothing to rename to {name}")),
            [_] => None,
            files => Some(format!("renamed in {} files, not saved", files.len())),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};
    use super::*;
    use lgtm_lsp::{Pos, Range};

    fn first_word(path: PathBuf, text: &str) -> FileEdit {
        let range = Range {
            start: Pos { line: 0, col: 0 },
            end: Pos { line: 0, col: 3 },
        };
        FileEdit {
            path,
            edits: vec![(range, text.into())],
        }
    }

    #[test]
    fn a_rename_edits_every_file_and_leaves_them_unsaved() {
        let (dir, mut e) = editor_on("one\n");
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("b.txt"), "one two\n").unwrap();
        e.expect_edits(Some(7), Some("uno".into()));
        let edits = ["a.txt", "b.txt"].map(|f| first_word(root.join(f), "uno"));
        e.edits_came(7, &edits, pos::Encoding::default());
        assert_eq!(e.notice.as_deref(), Some("renamed in 2 files, not saved"));
        let texts: Vec<String> = e.open.iter().map(|o| o.buf.text.to_string()).collect();
        assert_eq!(texts, ["uno\n", "uno two\n"]);
        assert!(e.open.iter().all(|o| o.dirty()));
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("a.txt"));
    }

    #[test]
    fn a_symbol_placed_at_its_keyword_is_found_by_its_name() {
        let (_dir, mut e) = editor_on("class Classy(class_of)\n");
        let head = |e: &Editor| e.current().unwrap().sel.head;
        e.find_name("Gone");
        assert_eq!(head(&e), 0);
        e.find_name("Classy(int)");
        assert_eq!(head(&e), 6);
        e.find_name("Classy(int)");
        assert_eq!(head(&e), 6);
    }

    #[test]
    fn the_symbol_is_the_word_at_the_cursor_or_the_one_w_selected() {
        let at = |text: &str| symbol(&crate::edit::spec::buffer(text));
        assert_eq!(at("a so[m]e_name b"), Some((2, "some_name".into())));
        assert_eq!(at("a [some ]b"), Some((2, "some".into())));
        assert_eq!(at("a[ ]b"), None);
    }

    #[test]
    fn edits_for_text_that_changed_since_are_dropped() {
        let (dir, mut e) = editor_on("one\n");
        let root = dir.path().canonicalize().unwrap();
        e.expect_edits(Some(7), None);
        press(&mut e, "ix<esc>");
        let edits = [first_word(root.join("a.txt"), "uno")];
        e.edits_came(7, &edits, pos::Encoding::default());
        assert_eq!(
            e.current().map(|b| b.text.to_string()).as_deref(),
            Some("xone\n")
        );
        assert!(e.notice.is_some());
    }
}
