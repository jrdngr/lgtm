//! Saving files: over one something else wrote only when told to, and to another path.

use super::Editor;
use super::derived::Derived;
use super::prompt::Line;

impl Editor {
    /// Saves the buffer in view; with `force`, over what something else wrote to its file.
    /// Returns whether it saved.
    pub(super) fn save(&mut self, force: bool) -> bool {
        self.save_at(self.cur, force)
    }

    fn save_at(&mut self, i: usize, force: bool) -> bool {
        let Some(o) = self.open.get_mut(i) else {
            return false;
        };
        o.conflict |= o.dirty() && o.buf.disk_text().is_some();
        if o.conflict && !force {
            self.notice = Some(format!("{} changed on disk", o.buf.name));
            return false;
        }
        if o.resolve.is_some() {
            return self.save_resolved(i);
        }
        match o.buf.save() {
            Ok(()) => {
                o.conflict = false;
                self.servers.lsp.saved(&o.real);
                let name = o.buf.name.clone();
                self.sidebar.add(&name);
                self.saved = true;
                true
            }
            Err(e) => {
                self.notice = Some(format!("couldn't save {}: {e}", o.buf.name));
                false
            }
        }
    }

    /// Saves every buffer with unsaved edits. Returns whether all saved.
    pub(super) fn save_all(&mut self, force: bool) -> bool {
        let dirty: Vec<String> = self
            .open
            .iter()
            .filter(|o| o.dirty())
            .map(|o| o.buf.name.clone())
            .collect();
        let mut ok = true;
        // Saving a resolved file can close it, so each is found by name.
        for name in dirty {
            if let Some(i) = self.open.iter().position(|o| o.buf.name == name) {
                ok &= self.save_at(i, force);
            }
        }
        ok
    }

    /// Writes what's resolved in buffer `i`, then reads the file back. A file saving removed
    /// closes, and a file edits were carried to that came out with conflicts opens.
    fn save_resolved(&mut self, i: usize) -> bool {
        let root = self.root.clone();
        let Some(o) = self.open.get_mut(i) else {
            return false;
        };
        let Some(r) = o.resolve.as_mut() else {
            return false;
        };
        let saved = match r.save(&root) {
            Ok(saved) => saved,
            Err(e) => {
                self.notice = Some(format!("couldn't save {}: {e}", o.buf.name));
                return false;
            }
        };
        self.saved = true;
        o.conflict = false;
        if saved.removed {
            let name = o.buf.name.clone();
            self.open.remove(i);
            self.jumps.remove(&name);
            self.cur = self.cur.min(self.open.len().saturating_sub(1));
            self.sidebar.remove(&name);
            if self.open.is_empty() {
                self.in_sidebar = true;
            }
        } else if let Err(e) = o.buf.reload() {
            self.notice = Some(format!("couldn't read {}: {e}", o.buf.name));
        }
        if let Some(to) = saved.clash {
            match self.open(&to, 1) {
                Ok(()) => self.notice = Some(format!("{to} has conflicts")),
                Err(e) => self.notice = Some(format!("couldn't open {to}: {e}")),
            }
        }
        true
    }

    /// Saves the buffer in view to `path`, from the current directory or whole, which it's
    /// then the file of. Asks first when that's another file, unless `force`.
    pub(super) fn save_as(&mut self, path: &str, force: bool) {
        let name = self.name_of(path);
        let full = self.root.join(&name);
        let there = self.current().is_some_and(|b| b.path != full) && full.exists();
        if there && !force {
            self.ask_overwrite(&name);
            return;
        }
        self.write_as(&name);
    }

    /// Asks whether to write over the file `name`.
    pub(super) fn ask_overwrite(&mut self, name: &str) {
        self.open_prompt(Line::Overwrite);
        if let Some(p) = self.prompt.as_mut() {
            p.input.set(name);
        }
    }

    /// Makes the buffer in view the file `name` and saves it, closing the file `name` had
    /// open.
    pub(super) fn write_as(&mut self, name: &str) {
        let other = (0..self.open.len()).find(|&i| i != self.cur && self.open[i].buf.name == name);
        if let Some(i) = other {
            if self.open[i].dirty() {
                self.notice = Some(format!("unsaved: {name}"));
                return;
            }
            self.open.remove(i);
            self.cur -= usize::from(i < self.cur);
        }
        self.map_jumps();
        let full = self.root.join(name);
        let Some(o) = self.open.get_mut(self.cur) else {
            return;
        };
        let was = (o.buf.path.clone(), o.buf.name.clone());
        o.buf.path = full;
        o.buf.name = name.to_string();
        if !self.save(true) {
            if let Some(o) = self.open.get_mut(self.cur) {
                (o.buf.path, o.buf.name) = was;
            }
            return;
        }
        self.jumps.rename(&was.1, name);
        if let Some(o) = self.open.get_mut(self.cur) {
            o.real = o.buf.path.canonicalize().unwrap_or(o.buf.path.clone());
            o.buf.base = None;
            o.base_asked = false;
            o.derived = Derived::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};

    #[test]
    fn a_file_changed_on_disk_is_saved_over_only_when_forced() {
        let (dir, mut e) = editor_on("one\n");
        let path = dir.path().join("a.txt");
        press(&mut e, "ix<esc>");
        std::fs::write(&path, "theirs\n").unwrap();
        for save in [":w<ret>", ":wa<ret>", ":wq<ret>"] {
            press(&mut e, save);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "theirs\n");
            assert_eq!(e.notice.as_deref(), Some("a.txt changed on disk"));
        }
        press(&mut e, ":w!<ret>");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xone\n");
        press(&mut e, "iy<esc>:w<ret>");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xyone\n");
    }

    #[test]
    fn saving_as_a_file_that_is_there_asks_first() {
        let (dir, mut e) = editor_on("one\n");
        let b = dir.path().join("b.txt");
        std::fs::write(&b, "two\n").unwrap();
        let to = format!(":w {}<ret>", b.display());
        press(&mut e, &to);
        assert_eq!(e.prompt().unwrap().0, "Overwrite b.txt? y/n");
        press(&mut e, "n");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "two\n");
        assert_eq!(e.current().unwrap().name, "a.txt");
        press(&mut e, &to);
        press(&mut e, "y");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "one\n");
        assert_eq!(e.current().unwrap().name, "b.txt");
        assert!(e.prompt().is_none());
    }

    #[test]
    fn a_save_as_that_fails_leaves_the_file_its_own() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir(dir.path().join("d")).unwrap();
        press(
            &mut e,
            &format!(":w! {}<ret>", dir.path().join("d").display()),
        );
        assert!(e.notice.is_some());
        assert_eq!(e.current().unwrap().name, "a.txt");
    }
}
