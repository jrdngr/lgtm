//! `space O`: shows a folder in Finder, or the folder a file is in with the file selected. Paths
//! are under the editor's root, the jj workspace or git working tree lgtm runs in.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use super::Editor;

/// What `open` takes to show `path` in Finder: a folder opens, a file is selected in its
/// folder.
fn open_args(path: &Path) -> Vec<OsString> {
    let mut args = vec![];
    if !path.is_dir() {
        args.push("-R".into());
    }
    args.push(path.into());
    args
}

impl Editor {
    /// The path `space O` shows: the tree's row while in the tree, else the file in view.
    fn reveal_target(&self) -> std::path::PathBuf {
        let name = match self.in_sidebar || self.open.is_empty() {
            true => self.sidebar.selected(),
            false => self.current().map(|b| b.name.as_str()),
        };
        match name {
            Some(name) => self.root.join(name),
            None => self.root.clone(),
        }
    }

    pub(super) fn reveal(&mut self) {
        let path = self.reveal_target();
        let shown = Command::new("open")
            .args(open_args(&path))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Err(e) = shown {
            self.notice = Some(format!("couldn't open Finder: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::edit::tests::{editor_on, press};

    #[test]
    fn a_folder_opens_and_a_file_is_selected_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("b")).unwrap();
        std::fs::write(dir.path().join("b/c.txt"), "").unwrap();
        let folder = dir.path().join("b");
        let file = folder.join("c.txt");
        assert_eq!(open_args(&folder), [folder.as_os_str()]);
        assert_eq!(open_args(&file), [OsString::from("-R"), file.into()]);
    }

    #[test]
    fn the_tree_row_is_shown_from_the_tree_and_the_file_in_view_from_the_text() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir(dir.path().join("b")).unwrap();
        std::fs::write(dir.path().join("b/c.txt"), "see\n").unwrap();
        e.set_files(crate::tui::walk::list(dir.path()));
        assert_eq!(e.reveal_target(), dir.path().join("a.txt"));
        e.sidebar.reveal("a.txt");
        press(&mut e, "<space>ek");
        assert_eq!(e.reveal_target(), dir.path().join("b"));
        press(&mut e, "lj");
        assert_eq!(e.reveal_target(), dir.path().join("b/c.txt"));
    }
}
