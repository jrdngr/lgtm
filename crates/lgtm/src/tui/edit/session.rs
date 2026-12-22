//! The editor's open files and file tree as a [`Session`], and back.

use std::path::Path;

use super::Editor;
use crate::tui::session::{File, Session};

impl Editor {
    /// The files open in the root, where each was left, and the tree's open folders.
    pub fn session(&self) -> Session {
        let inside = |name: &String| !Path::new(name).is_absolute();
        Session {
            files: self
                .open
                .iter()
                .filter(|o| inside(&o.buf.name))
                .map(|o| File {
                    name: o.buf.name.clone(),
                    anchor: o.buf.sel.anchor,
                    head: o.buf.sel.head,
                    top: o.top,
                })
                .collect(),
            current: self.current().map(|b| b.name.clone()).filter(inside),
            folders: self.sidebar.open_folders(),
            ..Session::default()
        }
    }

    /// Opens the session's files in the root that are still there, as they were left, and its
    /// folders.
    pub fn resume(&mut self, session: &Session) {
        for f in &session.files {
            if Path::new(&f.name).is_absolute()
                || !self.root.join(&f.name).is_file()
                || self.open(&f.name, 0).is_err()
            {
                continue;
            }
            let o = &mut self.open[self.cur];
            o.buf.sel.anchor = f.anchor;
            o.buf.sel.head = f.head;
            o.buf.clamp();
            o.top = f.top.min(o.buf.last_line());
        }
        if let Some(at) = session
            .current
            .as_ref()
            .and_then(|name| self.open.iter().position(|o| &o.buf.name == name))
        {
            self.cur = at;
        }
        let folders: Vec<String> = session
            .folders
            .iter()
            .filter(|d| !Path::new(d).is_absolute())
            .cloned()
            .collect();
        self.sidebar.set_open_folders(&folders);
        if let Some(name) = self.current().map(|b| b.name.clone()) {
            self.sidebar.select(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};
    use crate::tui::session::File;

    #[test]
    fn a_session_brings_back_the_files_still_there_where_they_were_left() {
        let (dir, mut e) = editor_on("one\ntwo\nthree\n");
        std::fs::create_dir_all(dir.path().join("b/c")).unwrap();
        std::fs::write(dir.path().join("b/c/d.txt"), "x\ny\n").unwrap();
        std::fs::write(dir.path().join("gone.txt"), "z\n").unwrap();
        press(&mut e, "jjvk");
        e.open("gone.txt", 1).unwrap();
        e.open("b/c/d.txt", 2).unwrap();
        let mut session = e.session();
        assert_eq!(session.folders, ["b", "b/c"]);
        session.folders = vec!["b".into()];
        std::fs::remove_file(dir.path().join("gone.txt")).unwrap();

        let mut back = crate::tui::edit::Editor::new(dir.path());
        back.resume(&session);
        let names: Vec<&str> = back.open.iter().map(|o| o.buf.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "b/c/d.txt"]);
        assert_eq!(back.current().unwrap().name, "b/c/d.txt");
        let a = &back.open[0].buf;
        assert_eq!(
            (a.sel.anchor, a.sel.head),
            (session.files[0].anchor, session.files[0].head)
        );
        assert_ne!(a.sel.anchor, a.sel.head);
        assert_eq!(back.sidebar.open_folders(), ["b"]);
    }

    #[test]
    fn files_outside_the_root_are_neither_kept_nor_brought_back() {
        let (dir, mut e) = editor_on("one\n");
        let elsewhere = tempfile::tempdir().unwrap();
        let outside = elsewhere.path().join("out.json");
        std::fs::write(&outside, "{}\n").unwrap();
        let outside = outside.to_string_lossy().into_owned();
        e.open(&outside, 1).unwrap();
        assert_eq!(e.current().unwrap().name, outside);

        let session = e.session();
        let names: Vec<&str> = session.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["a.txt"]);
        assert_eq!(session.current, None);

        let mut old = session.clone();
        old.files.push(File {
            name: outside.clone(),
            ..File::default()
        });
        old.current = Some(outside);
        let mut back = crate::tui::edit::Editor::new(dir.path());
        back.resume(&old);
        let names: Vec<&str> = back.open.iter().map(|o| o.buf.name.as_str()).collect();
        assert_eq!(names, ["a.txt"]);
        assert_eq!(back.current().unwrap().name, "a.txt");
    }
}
