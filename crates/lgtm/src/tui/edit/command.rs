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
            "w" | "w!" if arg.is_some() => {
                self.save_as(arg.unwrap_or_default(), name == "w!");
                return Outcome::None;
            }
            _ => {}
        }
        let force = line.ends_with('!');
        match line {
            "w" | "w!" => {
                self.save(force);
            }
            "wa" | "wa!" => {
                self.save_all(force);
            }
            "wq" | "x" | "wq!" | "x!" => {
                if self.save(force) {
                    return self.quit(false);
                }
            }
            "wqa" | "xa" | "wqa!" | "xa!" => {
                if self.save_all(force) {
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
                if self.save(force) {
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
            "fmt" | "format" => self.format(),
            "lsp-restart" => {
                if let Some(o) = self.open.get(self.cur)
                    && !self.servers.lsp.restart(&o.real)
                {
                    self.notice = Some(self.servers.lsp.why_none(&o.real));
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

    /// Opens `path`, from the current directory or whole.
    fn open_path(&mut self, path: &str) {
        self.push_jump();
        let name = self.name_of(path);
        if let Err(e) = self.open(&name, 0) {
            self.notice = Some(format!("couldn't open {name}: {e}"));
        }
    }

    /// `path`'s name in the root: from it when it's inside, else the whole path.
    pub(super) fn name_of(&self, path: &str) -> String {
        let cwd = std::env::current_dir().unwrap_or_else(|_| self.root.clone());
        crate::tui::workspace_name(&self.root, &cwd.join(path))
    }

    /// Closes the file in view; with `force`, over unsaved edits. With the last one closed,
    /// keys go to the sidebar.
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

    /// Makes the file `path`, from the root, with the folders it needs, and opens it. A file
    /// that's there already just opens.
    pub(super) fn new_file(&mut self, path: &str) {
        if path.is_empty() || path.ends_with('/') {
            return;
        }
        let name = if Path::new(path).is_absolute() {
            self.name_of(path)
        } else {
            path.to_string()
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
