//! The issues screen: waiting questions, the issue list, answering, and opened issues.

mod draw;
mod keys;
mod list;
mod marks;
mod mouse;
pub mod picker;
pub(crate) mod qq;
mod question;
#[cfg(test)]
mod tests;
mod undo;
mod view;
mod wrap;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lgtm_tui_kit::input::Input;
use lgtm_tui_kit::mode::Mode;
use list::Row;
use question::Draft;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use view::View;

use crate::folder::{Folder, Stamp};
use crate::issue::Issue;
use crate::workflow::Workflow;
use crate::{lgterm, ops};

/// How often the folder is checked for changes.
const POLL: Duration = Duration::from_millis(500);

enum Screen {
    List,
    Question { id: u32, qid: String, top: usize },
    View(Box<View>),
}

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    New,
    Filter,
    Command,
}

/// What a key asks of whatever hosts the screen.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    None,
    /// Open this file in the editor.
    Edit(PathBuf),
    /// Pick another issues folder.
    Folders,
    /// Switch to another screen.
    Mode(Mode),
    /// Quit, dropping unsaved edits when `force`.
    Quit {
        force: bool,
    },
}

pub struct Issues {
    folder: Folder,
    who: String,
    issues: Vec<Issue>,
    wf: Workflow,
    bad: Vec<String>,
    stamp: Stamp,
    screen: Screen,
    sel: usize,
    top: usize,
    /// Whether the wheel moved the list, which leaves the selected row until the next key.
    loose: bool,
    filter: String,
    prompt: Option<(Ask, Input)>,
    notice: Option<String>,
    drafts: HashMap<(u32, String), Draft>,
    /// What the last key asked of the host.
    outcome: Outcome,
    /// Whether Space was pressed, for the space menu.
    space: bool,
    /// Whether `space m` waits for a mode's key.
    mode_menu: bool,
    /// The screens `space m` can switch to.
    modes: Vec<Mode>,
    /// The issue whose status `s` is about to set, while its menu waits for a key.
    status_for: Option<u32>,
    history: undo::History,
    polled: Instant,
    /// Rows the body had at the last draw.
    height: usize,
    /// Where the list was drawn last, for clicks.
    list_area: Rect,
    /// The last click's row and when, to tell a double click.
    click: Option<(usize, Instant)>,
    /// Folding statuses whose issues are listed.
    expanded: Vec<String>,
}

impl Issues {
    pub fn new(folder: Folder, who: String) -> Issues {
        let mut issues = Issues {
            who,
            folder,
            issues: Vec::new(),
            wf: Workflow::default(),
            bad: Vec::new(),
            stamp: Vec::new(),
            screen: Screen::List,
            sel: 0,
            top: 0,
            loose: false,
            filter: String::new(),
            prompt: None,
            notice: None,
            drafts: HashMap::new(),
            outcome: Outcome::None,
            space: false,
            mode_menu: false,
            modes: vec![Mode::Editor, Mode::Review],
            status_for: None,
            history: undo::History::default(),
            polled: Instant::now(),
            height: 0,
            list_area: Rect::default(),
            click: None,
            expanded: Vec::new(),
        };
        issues.reload();
        issues
    }

    pub fn root(&self) -> &std::path::Path {
        &self.folder.root
    }

    /// Picks up changes to the folder, every so often.
    pub fn tick(&mut self) {
        if self.polled.elapsed() >= POLL {
            self.polled = Instant::now();
            if self.folder.stamp() != self.stamp {
                self.reload();
            }
        }
    }

    /// Shows `n` over the key bar until the next key.
    pub fn notice(&mut self, n: String) {
        self.notice = Some(n);
    }

    /// Whether keys are going into a line being typed.
    pub fn typing(&self) -> bool {
        self.prompt.is_some() || matches!(self.screen, Screen::Question { .. })
    }

    pub fn reload(&mut self) {
        self.stamp = self.folder.stamp();
        match self.folder.load() {
            Ok((issues, bad)) => {
                self.issues = issues;
                self.bad = bad;
            }
            Err(e) => self.notice = Some(format!("couldn't read the folder: {e:#}")),
        }
        match self.folder.workflow() {
            Ok(wf) => self.wf = wf,
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        if let Screen::View(v) = &mut self.screen
            && let Some(i) = self.issues.iter().find(|i| i.id == v.id)
        {
            v.refresh(i);
        }
        self.clamp();
    }

    fn issue(&self, id: u32) -> Option<&Issue> {
        self.issues.iter().find(|i| i.id == id)
    }

    fn rows(&self) -> Vec<Row> {
        list::rows(&self.issues, &self.wf, &self.filter, &self.expanded)
    }

    fn clamp(&mut self) {
        let rows = self.rows();
        if rows.get(self.sel).is_none_or(|r| !r.pickable()) {
            self.sel = rows.iter().position(Row::pickable).unwrap_or(0);
        }
    }

    /// The waiting question after `after` in list order, wrapping, or the first.
    fn next_question(&self, after: Option<(u32, &str)>) -> Option<(u32, String)> {
        let all: Vec<(u32, String)> = list::questions(&self.issues, "")
            .into_iter()
            .map(|(i, q)| (i.id, q))
            .collect();
        let start = after
            .and_then(|(id, q)| all.iter().position(|(i, x)| *i == id && x == q))
            .map_or(0, |p| p + 1);
        all.iter()
            .cycle()
            .skip(start)
            .take(all.len())
            .find(|(id, q)| after != Some((*id, q.as_str())))
            .cloned()
    }

    pub fn scroll(&mut self, by: isize) {
        match &mut self.screen {
            Screen::Question { top, .. } => *top = top.saturating_add_signed(by),
            Screen::View(v) => {
                let code = if by > 0 {
                    KeyCode::Char('j')
                } else {
                    KeyCode::Char('k')
                };
                for _ in 0..by.unsigned_abs() {
                    v.key(KeyEvent::new(code, KeyModifiers::NONE));
                }
            }
            Screen::List => {
                let last = self.rows().len().saturating_sub(self.height);
                self.top = self.top.saturating_add_signed(by).min(last);
                self.loose = true;
            }
        }
    }

    /// Sets the screens `space m` can switch to.
    pub fn set_modes(&mut self, modes: Vec<Mode>) {
        self.modes = modes;
    }

    fn select_issue(&mut self, id: u32) {
        if let Some(p) = self.rows().iter().position(|r| *r == Row::Issue(id)) {
            self.sel = p;
        }
    }

    fn move_sel(&mut self, by: isize) {
        let rows = self.rows();
        let mut i = self.sel as isize;
        loop {
            i += by;
            match rows.get(i as usize) {
                _ if i < 0 => return,
                None => return,
                Some(r) if r.pickable() => break,
                Some(_) => {}
            }
        }
        self.sel = i as usize;
    }

    fn open(&mut self, id: u32) {
        if let Some(issue) = self.issue(id) {
            self.screen = Screen::View(Box::new(View::new(issue)));
        }
    }

    /// Sets an issue's status, which moves its file to the folder for it, without a note in
    /// its log, so setting it back leaves the file as it was. A status whose requirements
    /// the issue doesn't meet refuses it.
    fn set_status(&mut self, id: u32, status: String) {
        let mut sent = None;
        let set = self.history.record(&self.folder, Some(id), || {
            sent = ops::move_to(&self.folder, id, &status, false, None)?;
            Ok(id)
        });
        if let Err(e) = set {
            self.notice = Some(format!("{e:#}"));
        }
        self.deliver(sent);
        self.reload();
        self.select_issue(id);
    }

    /// Tells a status's terminal that an issue moved there.
    fn deliver(&mut self, d: Option<ops::Delivery>) {
        if let Some(d) = d
            && let Err(e) = lgterm::send(&d.to, &d.text)
        {
            self.notice = Some(format!("moved; couldn't tell {}: {e:#}", d.to));
        }
    }

    fn undo(&mut self, redo: bool) {
        let done = if redo {
            self.history.redo(&self.folder)
        } else {
            self.history.undo(&self.folder)
        };
        match done {
            Ok(Some(id)) => {
                self.reload();
                self.select_issue(id);
            }
            Ok(None) => {
                self.notice = Some(
                    if redo {
                        "nothing to redo"
                    } else {
                        "nothing to undo"
                    }
                    .into(),
                )
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
    }

    fn send(&mut self, id: u32, qid: &str) {
        let Some(draft) = self.drafts.get(&(id, qid.to_owned())) else {
            return;
        };
        let text = draft.input.text().trim().to_owned();
        let response = match draft.pick {
            Some(option) => ops::Response::Pick {
                option,
                notes: text,
            },
            None if text.is_empty() => return,
            None => ops::Response::Reply(text),
        };
        match ops::answer(&self.folder, id, qid, &self.who, &response) {
            Ok(delivery) => {
                self.drafts.remove(&(id, qid.to_owned()));
                if let Some(d) = delivery
                    && let Err(e) = lgterm::send(&d.to, &d.text)
                {
                    self.notice = Some(format!("saved; not sent to {}: {e:#}", d.to));
                }
            }
            Err(e) => {
                self.notice = Some(format!("{e:#}"));
                return;
            }
        }
        self.reload();
        self.screen = match self.next_question(Some((id, qid))) {
            Some((id, qid)) => Screen::Question { id, qid, top: 0 },
            None => Screen::List,
        };
    }
}
