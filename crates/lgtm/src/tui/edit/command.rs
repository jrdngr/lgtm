//! The editor's `:` commands.

use std::path::Path;

use super::{Editor, Outcome};

impl Editor {
    pub(super) fn run_command(&mut self, line: &str) -> Outcome {
        if let Some(outcome) = self.scratch_command(line) {
            return outcome;
        }
        let (name, arg) = line.split_once(' ').unwrap_or((line, ""));
        let arg = Some(arg.trim()).filter(|a| !a.is_empty());
        match name {
            "vsplit" | "vs" => {
                self.split(arg, true);
                return Outcome::None;
            }
            "split" | "sp" => {
                self.split(arg, false);
                return Outcome::None;
            }
            "e" | "open" | "o" | "edit" => {
                match arg {
                    Some(path) => self.open_path(path),
                    None => self.pick(crate::edit::keymap::Pick::Files),
                }
                return Outcome::None;
            }
            "w" if arg.is_some() => {
                self.save_as(arg.unwrap_or_default());
                return Outcome::None;
            }
            _ => {}
        }
        match line {
            "w" | "w!" => {
                self.save();
            }
            "wa" => {
                self.save_all();
            }
            "wq" | "x" | "wq!" | "x!" => {
                if self.save() {
                    return self.quit(false);
                }
            }
            "wqa" | "xa" | "wqa!" | "xa!" => {
                if self.save_all() {
                    return self.quit(false);
                }
            }
            "heat" => self.sidebar.heat_on = !self.sidebar.heat_on,
            "side" => crate::tui::side::toggle(),
            "q" | "qa" => return self.quit(false),
            "q!" | "qa!" => return self.quit(true),
            "close" | "c" => return self.close(false),
            "close!" | "c!" => return self.close(true),
            "wc" | "wc!" | "wclose" => {
                if self.save() {
                    return self.close(false);
                }
            }
            "raw" => {
                if let Some(o) = self.open.get_mut(self.cur) {
                    if o.resolve.as_ref().is_some_and(|r| r.dirty()) {
                        self.notice = Some("unsaved picks: :w or :q! first".into());
                    } else {
                        o.resolve = None;
                    }
                }
            }
            "resolve" => {
                if let Some(o) = self.open.get_mut(self.cur)
                    && o.resolve.is_none()
                    && !o.buf.dirty()
                    && !o.start_resolving()
                {
                    self.notice = Some("no conflicts".into());
                }
            }
            "reload" => {
                if let Some(o) = self.open.get_mut(self.cur) {
                    match o.buf.reload() {
                        Ok(()) => o.conflict = false,
                        Err(e) => self.notice = Some(format!("couldn't read {}: {e}", o.buf.name)),
                    }
                }
            }
            "" => {}
            n if n.parse::<usize>().is_ok() => {
                self.push_jump();
                if let Some(o) = self.open.get_mut(self.cur) {
                    super::go_line(&mut o.buf, n.parse().unwrap_or(1));
                }
            }
            other => self.notice = Some(format!("no command {other}")),
        }
        Outcome::None
    }

    /// Saves the buffer in view. Returns whether it saved.
    fn save(&mut self) -> bool {
        self.save_at(self.cur)
    }

    fn save_at(&mut self, i: usize) -> bool {
        let Some(o) = self.open.get_mut(i) else {
            return false;
        };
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
    fn save_all(&mut self) -> bool {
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
                ok &= self.save_at(i);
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

    /// Opens `path`, from the current directory or whole.
    fn open_path(&mut self, path: &str) {
        self.push_jump();
        let name = self.name_of(path);
        if let Err(e) = self.open(&name, 0) {
            self.notice = Some(format!("couldn't open {name}: {e}"));
        }
    }

    /// Saves the buffer in view to `path`, from the current directory or whole, which it's
    /// then the file of.
    fn save_as(&mut self, path: &str) {
        let name = self.name_of(path);
        let full = self.root.join(&name);
        self.map_jumps();
        let Some(o) = self.open.get_mut(self.cur) else {
            return;
        };
        self.jumps.rename(&o.buf.name, &name);
        o.buf.path = full;
        o.buf.name = name;
        o.buf.base = None;
        o.base_asked = false;
        o.marks = None;
        o.colors = None;
        self.save();
    }

    /// `path`'s name in the root: from it when it's inside, else the whole path.
    pub(super) fn name_of(&self, path: &str) -> String {
        let cwd = std::env::current_dir().unwrap_or_else(|_| self.root.clone());
        crate::tui::workspace_name(&self.root, &cwd.join(path))
    }

    /// Closes the buffer in view unless it has unsaved edits. With the last one closed, keys
    /// go to the sidebar.
    /// Closes the file in view; with `force`, over unsaved edits.
    fn close(&mut self, force: bool) -> Outcome {
        let Some(o) = self.open.get(self.cur) else {
            return Outcome::None;
        };
        if o.dirty() && !force {
            self.notice = Some(format!("unsaved: {}", o.buf.name));
            return Outcome::None;
        }
        let closed = self.open.remove(self.cur);
        self.jumps.remove(&closed.buf.name);
        self.cur = self
            .cur
            .saturating_sub(1)
            .min(self.open.len().saturating_sub(1));
        match self.current().map(|b| b.name.clone()) {
            Some(name) if !Path::new(&name).is_absolute() => self.sidebar.reveal(&name),
            Some(_) => {}
            None => self.in_sidebar = true,
        }
        Outcome::None
    }

    /// Makes the file `path` in the sidebar's folder, with the folders it needs, and opens
    /// it. A file that's there already just opens.
    pub(super) fn new_file(&mut self, path: &str) {
        if path.is_empty() || path.ends_with('/') {
            return;
        }
        let name = match self.sidebar.selected_dir() {
            _ if Path::new(path).is_absolute() => self.name_of(path),
            Some(dir) => format!("{dir}/{path}"),
            None => path.to_string(),
        };
        let full = self.root.join(&name);
        let made = full
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| match std::fs::File::create_new(&full) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                r => r.map(drop),
            });
        if let Err(e) = made {
            self.notice = Some(format!("couldn't make {name}: {e}"));
            return;
        }
        self.sidebar.add(&name);
        match self.open(&name, 0) {
            Ok(()) => self.in_sidebar = false,
            Err(e) => self.notice = Some(format!("couldn't open {name}: {e}")),
        }
    }

    /// Quits unless a buffer has unsaved edits. `force` drops them.
    pub fn quit(&mut self, force: bool) -> Outcome {
        if force {
            self.open.retain(|o| !o.dirty());
            self.cur = 0;
            return Outcome::Quit;
        }
        if self.blocks_quit() {
            Outcome::None
        } else {
            Outcome::Quit
        }
    }
}
