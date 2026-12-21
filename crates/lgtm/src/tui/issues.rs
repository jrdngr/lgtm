//! The issues screen inside lgtm: opened with `space m i` or `lgtm issues`, on the folder lgtm
//! started in when it's an issues folder, else the one last picked for the repo, else a pick.

use std::path::Path;

use lgtm_issues::folder::Folder;
use lgtm_issues::tui::picker::{self, Picker};
use lgtm_issues::tui::{Issues, Outcome};
use lgtm_tui_kit::mode::Mode;
use lgtm_tui_kit::paint::Canvas;
use ratatui::crossterm::event::{KeyEvent, MouseEvent};

use super::help::{Group, Help};
use super::{App, Screen, settings};

/// The keys, for `?`.
fn help_groups() -> Vec<Group> {
    vec![
        Group::new(
            "List",
            &[
                ("j k", "move"),
                ("g G", "first, last"),
                ("Enter", "open; list a folded status"),
                ("/", "filter"),
                ("Esc", "clear the filter"),
                ("n", "new issue"),
                ("s", "status"),
                ("C-z C-r", "undo, redo"),
            ],
        ),
        Group::new(
            "Issue",
            &[
                ("j k", "scroll"),
                ("Enter", "answer its question"),
                ("e", "edit the file"),
                ("s", "status"),
                ("Esc", "list"),
            ],
        ),
        Group::new(
            "Question",
            &[
                ("⌥1-9", "pick an option"),
                ("BS", "unpick"),
                ("Enter", "send"),
                ("Tab", "next question"),
                ("C-o", "its issue"),
                ("C-d C-u", "scroll"),
                ("Esc", "list"),
            ],
        ),
        Group::new(
            "Commands",
            &[(":q", "quit"), ("space m", "mode"), ("?", "keys")],
        ),
    ]
}

impl App {
    /// Goes to the issues screen, trying `from` first for its folder.
    pub(super) fn show_issues(&mut self, from: Option<&Path>) {
        if self.issues.is_none() {
            let remembered = self.settings.issues_folders.get(&self.repo_key()).cloned();
            let folder = from
                .map(Path::to_path_buf)
                .into_iter()
                .chain([self.root.clone()])
                .chain(remembered)
                .find_map(|dir| Folder::open(&dir).ok());
            match folder {
                Some(f) => self.open_issues(f),
                None => self.folders = Some(Picker::new(&self.root)),
            }
        }
        self.screen = Screen::Issues;
    }

    fn open_issues(&mut self, folder: Folder) {
        let mut issues = Issues::new(folder, lgtm_issues::user());
        if !self.loader.has_repo() {
            issues.set_modes(vec![Mode::Editor]);
        }
        self.issues = Some(Box::new(issues));
    }

    /// Whether keys go to the list or an opened issue, where `?` shows the keys.
    pub(super) fn issues_take_help(&self) -> bool {
        self.folders.is_none() && self.issues.as_ref().is_some_and(|i| !i.typing())
    }

    fn repo_key(&self) -> String {
        self.root.display().to_string()
    }

    /// A key on the issues screen. Returns whether lgtm quits.
    pub(super) fn issues_key(&mut self, key: KeyEvent) -> bool {
        if let Some(p) = self.folders.as_mut() {
            match p.key(key) {
                picker::Outcome::Open(f) => {
                    self.settings
                        .issues_folders
                        .insert(self.repo_key(), f.root.clone());
                    settings::save(&self.settings);
                    self.open_issues(f);
                    self.folders = None;
                }
                picker::Outcome::Cancel => {
                    self.folders = None;
                    if self.issues.is_none() {
                        self.screen = Screen::Editor;
                    }
                }
                picker::Outcome::None => {}
            }
            return false;
        }
        let Some(issues) = self.issues.as_mut() else {
            self.screen = Screen::Editor;
            return false;
        };
        match issues.key(key) {
            Outcome::None => {}
            Outcome::Quit { force: true } => return self.drop_unsaved(),
            Outcome::Quit { force: false } => return self.may_leave(),
            Outcome::Mode(mode) => self.switch(mode),
            Outcome::Folders => self.folders = Some(Picker::new(&self.root)),
            Outcome::Edit(path) => {
                let name = path
                    .strip_prefix(&self.root)
                    .map_or_else(|_| path.display().to_string(), |p| p.display().to_string());
                match self.buffers.open(&name, 1) {
                    Ok(()) => {
                        self.screen = Screen::Editor;
                        self.editor_back = Some(Screen::Issues);
                    }
                    Err(e) => issues.notice(format!("couldn't open {name}: {e}")),
                }
            }
        }
        false
    }

    pub(super) fn issues_paste(&mut self, text: &str) {
        if self.folders.is_none()
            && let Some(i) = self.issues.as_mut()
        {
            i.paste(text);
        }
    }

    pub(super) fn issues_mouse(&mut self, ev: MouseEvent) {
        if let Some(i) = self.issues.as_mut().filter(|_| self.folders.is_none()) {
            i.mouse(ev);
        }
    }

    pub(super) fn issues_tick(&mut self) {
        if let Some(i) = self.issues.as_mut() {
            i.tick();
        }
    }

    pub(super) fn draw_issues(&mut self, c: &mut Canvas) {
        if let Some(p) = self.folders.as_mut() {
            p.draw(c);
        } else if let Some(i) = self.issues.as_mut() {
            i.draw(c, self.help.as_ref().map(Help::hints));
        }
        if let Some(h) = self.help.as_mut() {
            let area = c.area;
            h.draw(c, area, &help_groups());
        }
    }
}
