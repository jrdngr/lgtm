//! Moving and deleting what the file tree's cursor is on, with the files open from it.

use std::path::{Component, Path};

use super::prompt::Line;
use super::{Editor, Open};
use crate::tui::files::is_in;

/// Whether both paths are the one file, as when only the case of a name differs.
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| std::fs::symlink_metadata(p).map(|m| (m.dev(), m.ino()));
    matches!((id(a), id(b)), (Ok(a), Ok(b)) if a == b)
}

impl Editor {
    /// Asks where to move what the tree's cursor is on, starting from where it is.
    pub(super) fn ask_move(&mut self) {
        self.ask_about(Line::Move);
    }

    /// Asks whether to delete what the tree's cursor is on.
    pub(super) fn ask_delete(&mut self) {
        self.ask_about(Line::Delete);
    }

    fn ask_about(&mut self, line: Line) {
        let Some(path) = self.sidebar.selected().map(str::to_string) else {
            return;
        };
        self.open_prompt(line);
        if let Some(p) = self.prompt.as_mut() {
            p.input.set(&path);
            p.about = path;
        }
    }

    /// What deleting `path` asks.
    pub(super) fn delete_question(&self, path: &str) -> String {
        let files = match self.root.join(path).is_dir() {
            true => match self.sidebar.count_in(path) {
                1 => " and its file".into(),
                n => format!(" and its {n} files"),
            },
            false => String::new(),
        };
        let unsaved = self
            .open
            .iter()
            .any(|o| o.dirty() && is_in(&o.buf.name, path));
        let edits = if unsaved { ", unsaved edits too" } else { "" };
        format!("Delete {path}{files}{edits}? y/n")
    }

    /// Moves the file or folder `from` to the path `to`, or into it when it's a folder.
    pub(super) fn move_path(&mut self, from: &str, to: &str) {
        let mut to = match Path::new(to).is_absolute() {
            true => self.name_of(to),
            false => to.trim_start_matches("./").to_string(),
        };
        let into = to.ends_with('/') || (to != from && self.root.join(&to).is_dir());
        if into && !same_file(&self.root.join(from), &self.root.join(&to)) {
            let name = from.rsplit('/').next().unwrap_or(from);
            to = format!("{}/{name}", to.trim_end_matches('/'));
        }
        let to = to.trim_matches('/').to_string();
        if to.is_empty() || to == from {
            return;
        }
        if let Err(e) = self.rename_on_disk(from, &to) {
            self.notice = Some(format!("couldn't move {from}: {e}"));
            return;
        }
        self.map_jumps();
        for o in &mut self.open {
            if is_in(&o.buf.name, from) {
                let name = format!("{to}{}", &o.buf.name[from.len()..]);
                self.jumps.rename(&o.buf.name, &name);
                o.moved(&self.root, name);
            }
        }
        self.sidebar.moved(from, &to);
        self.sidebar.reveal(&to);
        self.saved = true;
    }

    fn rename_on_disk(&self, from: &str, to: &str) -> Result<(), String> {
        let resolving = |o: &Open| o.resolve.is_some() && is_in(&o.buf.name, from);
        if self.open.iter().any(resolving) {
            return Err("it has conflicts being resolved".into());
        }
        if Path::new(to)
            .components()
            .any(|c| c == Component::ParentDir)
        {
            return Err(format!("{to} is outside the folder"));
        }
        if is_in(to, from) {
            return Err(format!("{to} is in it"));
        }
        let (old, new) = (self.root.join(from), self.root.join(to));
        if std::fs::symlink_metadata(&new).is_ok() && !same_file(&old, &new) {
            return Err(format!("{to} is there already"));
        }
        new.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&old, &new))
            .map_err(|e| e.to_string())
    }

    /// Deletes the file or folder `path`, closing the files open from it.
    pub(super) fn delete_path(&mut self, path: &str) {
        let full = self.root.join(path);
        let gone = std::fs::symlink_metadata(&full).and_then(|m| match m.is_dir() {
            true => std::fs::remove_dir_all(&full),
            false => std::fs::remove_file(&full),
        });
        if let Err(e) = gone {
            self.notice = Some(format!("couldn't delete {path}: {e}"));
            return;
        }
        let before = self.open[..self.cur]
            .iter()
            .filter(|o| is_in(&o.buf.name, path))
            .count();
        for o in self.open.iter().filter(|o| is_in(&o.buf.name, path)) {
            self.jumps.remove(&o.buf.name);
        }
        self.open.retain(|o| !is_in(&o.buf.name, path));
        self.cur = (self.cur - before).min(self.open.len().saturating_sub(1));
        self.sidebar.remove(path);
        self.saved = true;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};
    use super::*;
    use crate::tui::walk;

    /// An editor on `a.txt` holding `one`, with `src/b.txt` and `src/c.txt` beside it, the
    /// keys in the tree on `path`.
    fn tree_on(path: &str) -> (tempfile::TempDir, Editor) {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir(dir.path().join("src")).unwrap();
        for f in ["src/b.txt", "src/c.txt"] {
            std::fs::write(dir.path().join(f), "two\n").unwrap();
        }
        e.set_files(walk::list(dir.path()));
        e.in_sidebar = true;
        e.sidebar.reveal(path);
        (dir, e)
    }

    fn names(e: &Editor) -> Vec<&str> {
        e.open.iter().map(|o| o.buf.name.as_str()).collect()
    }

    #[test]
    fn a_moved_file_keeps_its_unsaved_edits_and_saves_where_it_went() {
        let (dir, mut e) = tree_on("a.txt");
        e.in_sidebar = false;
        press(&mut e, "ix<esc>");
        e.in_sidebar = true;
        press(&mut e, "r<C-u>new/z.txt<ret>");
        assert_eq!(e.notice, None);
        assert_eq!(names(&e), ["new/z.txt"]);
        assert_eq!(e.sidebar.selected(), Some("new/z.txt"));
        assert!(!dir.path().join("a.txt").exists());
        e.leave_sidebar();
        press(&mut e, ":w<ret>");
        let saved = std::fs::read_to_string(dir.path().join("new/z.txt")).unwrap();
        assert_eq!(saved, "xone\n");
    }

    #[test]
    fn a_moved_folder_takes_its_open_files_along() {
        let (dir, mut e) = tree_on("src");
        e.open("src/c.txt", 1).unwrap();
        e.in_sidebar = true;
        e.sidebar.select("src");
        press(&mut e, "r<C-u>lib/<ret>");
        assert_eq!(names(&e), ["a.txt", "lib/src/c.txt"]);
        assert!(dir.path().join("lib/src/b.txt").exists());
        press(&mut e, "r<C-u>lib/src/deeper<ret>");
        assert!(e.notice.as_deref().is_some_and(|n| n.ends_with("is in it")));
    }

    #[test]
    fn a_move_onto_another_file_leaves_both() {
        let (dir, mut e) = tree_on("src/b.txt");
        press(&mut e, "r<C-u>a.txt<ret>");
        let notice = "couldn't move src/b.txt: a.txt is there already";
        assert_eq!(e.notice.as_deref(), Some(notice));
        assert!(dir.path().join("src/b.txt").exists());
        let a = std::fs::read_to_string(dir.path().join("a.txt")).unwrap();
        assert_eq!(a, "one\n");
    }

    #[test]
    fn delete_asks_and_closes_what_was_open_from_it() {
        let (dir, mut e) = tree_on("src");
        e.open("src/c.txt", 1).unwrap();
        e.in_sidebar = false;
        press(&mut e, "ix<esc>");
        e.in_sidebar = true;
        e.sidebar.select("src");
        press(&mut e, "d");
        let asked = "Delete src and its 2 files, unsaved edits too? y/n";
        assert_eq!(e.prompt().map(|p| p.0).as_deref(), Some(asked));
        press(&mut e, "n");
        assert!(dir.path().join("src/c.txt").exists());
        press(&mut e, "dy");
        assert!(!dir.path().join("src").exists());
        assert_eq!(names(&e), ["a.txt"]);
        assert_eq!(e.cur, 0);
        assert_eq!(e.sidebar.count_in("src"), 0);
    }
}
