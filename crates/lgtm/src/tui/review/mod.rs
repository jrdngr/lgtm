//! Reviewing a commit or range: its diff, unified or side by side, beside its file list.

mod agent;
mod command;
mod comments;
mod draw;
mod edit;
mod field;
mod help;
mod items;
mod keys;
mod list;
mod marking;
pub mod marks;
mod mode;
mod moving;
mod prefix;
mod range;
mod reload;
mod resolve;
pub mod rows;
mod search;
mod select;
#[cfg(test)]
mod tests;
mod threads;
mod tree;
mod undo;
pub(crate) mod wrap;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lgtm_core::jj::{Change, FileDiff};
use lgtm_tui_kit::mode::Mode;
use ratatui::layout::Rect;

use super::highlight::Sides;
use super::load::Target;
use super::settings::Settings;
use crate::edit::keymap::Pick;
pub use help::help_groups;
use rows::Line;

/// The screens `space m` switches to from the review.
const MODES: &[Mode] = &[Mode::Editor, Mode::Issues];

#[derive(Debug, PartialEq)]
pub enum Outcome {
    None,
    /// Quit lgtm, with `force` over unsaved edits.
    Quit {
        force: bool,
    },
    /// Go to the editor, on this file, a path in the workspace, at this line, else on the
    /// file it last had.
    Editor(Option<(String, u32)>),
    /// Go to the editor and pick from a list.
    Pick(Pick),
    /// Pull the PR's threads from GitHub.
    Pull,
    /// Send where these lines are to an agent.
    Mention(String),
    /// Go to the issues screen.
    Issues,
    /// Open the revisions drawer.
    Revisions,
    /// Show the notes, or hide them.
    Notes,
    /// Copy this, for the editor's `p` and the system clipboard.
    Yank(crate::edit::ops::Register),
}

pub struct Review {
    pub target: Target,
    /// What the review is called: its revset, or its versions' names.
    pub revset: String,
    /// Tells this review's loads apart from an earlier one's.
    pub id: u64,
    /// The bookmarks and workspaces nearest above its newest commit.
    pub containing: lgtm_core::jj::Containing,
    changes: Vec<Change>,
    files: Vec<FileDiff>,
    sides: Vec<Option<Arc<Sides>>>,
    error: Option<String>,
    /// Folded files, by path, so they stay folded across reloads.
    folded: HashSet<String>,
    split: bool,
    /// Whether code rows wrap, rather than scroll sideways.
    wrap: bool,
    /// Whether the file list shows, when there's room.
    show_list: bool,
    /// The file list's width, once `<` or `>` set it.
    list_width: Option<u16>,
    /// Columns of code scrolled off to the left.
    left: usize,
    lines: Vec<Line>,
    cursor: usize,
    top: usize,
    /// Whether the mouse put the cursor where it is, so the view stays put around it.
    pinned: bool,
    /// The file whose header is pinned over the diff's top line, when that line isn't one.
    sticky: Option<usize>,
    /// Where a selection of lines started, while there is one.
    anchor: Option<Line>,
    /// The selections `e` grew from, last first out for `E`.
    grown: Vec<(Option<Line>, usize)>,
    /// Whether keys move through the file list rather than the diff.
    in_list: bool,
    /// What's picked in the file list, when it isn't the cursor's file.
    list_pick: Option<list::Pick>,
    /// Whether reviewed files are set apart at the bottom of the list.
    group_reviewed: bool,
    reviewed_open: bool,
    agent_reviewed_open: bool,
    /// Folders closed in the file list, by path.
    closed_dirs: HashSet<String>,
    list_top: usize,
    /// The list entry the list last scrolled to, so the wheel can move the list off it.
    list_followed: Option<usize>,
    /// Screen rows the diff had when last drawn.
    height: usize,
    /// Columns the diff had when last drawn, which notes wrap to.
    width: usize,
    /// Where the file list and the diff were last drawn, for the mouse.
    list_area: Rect,
    diff_area: Rect,
    marks: Option<marks::Marks>,
    /// Whether marks have been matched once, after which reviewed hunks stay as folded as
    /// the user left them.
    built_once: bool,
    /// Open comments for the agent, each with where it is.
    comments: Vec<comments::Placed>,
    input: Option<comments::Input>,
    /// The comment that was being written on a file that left the review, until it's saved.
    homeless: Option<comments::Input>,
    cmd: Option<command::CmdLine>,
    confirm: Option<command::Confirm>,
    /// The PR whose threads show, as `(owner/name, number)`.
    pr: Option<(String, u32)>,
    threads: Vec<threads::Thread>,
    hide_pr: bool,
    /// Whether comments the agent resolved show too.
    show_resolved: bool,
    /// A failure to show until the next key.
    pub notice: Option<String>,
    /// When the pull of PR threads still running started.
    pub pulling: Option<std::time::Instant>,
    /// Whether `space` was pressed, for its menu.
    space: bool,
    /// Whether `space m` waits for a mode's key.
    mode_menu: bool,
    /// A first key, like `g` or `]`, waiting for its second.
    prefix: Option<char>,
    /// Where a `C-w <` or `C-w >` divider move stands.
    divider: crate::tui::width::Divider,
    /// Files with edits the editor hasn't saved.
    pub unsaved: HashSet<String>,
    /// Where to put the cursor once the diff loads.
    goto: Option<reload::Spot>,
    /// Text being selected with `v`.
    selecting: Option<select::Selecting>,
    history: undo::History,
    /// A comment resolved while resolved ones are hidden, shown until the cursor leaves it.
    lingering: Option<i64>,
    /// The line held at the top of the screen after a jump, until the next key.
    snap: Option<usize>,
    /// Where the cursor was when last drawn, for which way it's moving.
    drawn_cursor: usize,
}

/// The narrowest the file list gets.
const LIST_MIN: u16 = 16;

impl Review {
    /// The toggles, to keep for the next review and run, over the rest of `s`.
    pub fn settings(&self, s: &Settings) -> Settings {
        Settings {
            hide_reviewed: self.group_reviewed,
            split: self.split,
            hide_pr: self.hide_pr,
            show_resolved: self.show_resolved,
            wrap: self.wrap,
            files: self.show_list,
            review_files_width: self.list_width,
            ..s.clone()
        }
    }

    pub fn apply(&mut self, s: &Settings) {
        self.group_reviewed = s.hide_reviewed;
        self.split = s.split;
        self.hide_pr = s.hide_pr;
        self.show_resolved = s.show_resolved;
        self.wrap = s.wrap;
        self.show_list = s.files;
        self.list_width = s.review_files_width;
    }

    pub fn new(id: u64, target: Target) -> Self {
        Self {
            revset: target.name(),
            target,
            id,
            containing: Default::default(),
            changes: vec![],
            files: vec![],
            sides: vec![],
            error: None,
            folded: HashSet::new(),
            split: false,
            wrap: false,
            show_list: true,
            list_width: None,
            left: 0,
            lines: vec![],
            cursor: 0,
            top: 0,
            pinned: false,
            sticky: None,
            anchor: None,
            grown: vec![],
            in_list: false,
            list_pick: None,
            group_reviewed: false,
            reviewed_open: false,
            agent_reviewed_open: false,
            closed_dirs: HashSet::new(),
            list_top: 0,
            list_followed: None,
            height: 0,
            width: 80,
            list_area: Rect::default(),
            diff_area: Rect::default(),
            marks: None,
            built_once: false,
            comments: vec![],
            input: None,
            homeless: None,
            cmd: None,
            confirm: None,
            pr: None,
            threads: vec![],
            hide_pr: false,
            show_resolved: false,
            notice: None,
            pulling: None,
            space: false,
            mode_menu: false,
            prefix: None,
            divider: Default::default(),
            unsaved: HashSet::new(),
            goto: None,
            selecting: None,
            history: undo::History::default(),
            lingering: None,
            snap: None,
            drawn_cursor: 0,
        }
    }

    /// Takes the review's changes and diff, first or after a reload. A reload keeps the
    /// cursor on the same line of the same file, folded hunks folded, and each file's colors
    /// until its new ones come.
    pub fn loaded(&mut self, result: anyhow::Result<(Vec<Change>, Vec<FileDiff>)>) {
        let (changes, files) = match result {
            Ok(loaded) => loaded,
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                return;
            }
        };
        let spot = |l: Line| reload::Spot::of(&self.files, l);
        let at = self.current().map(spot);
        let anchor = self.anchor.map(spot);
        let mut old_sides: HashMap<String, Arc<Sides>> = self
            .files
            .iter()
            .zip(std::mem::take(&mut self.sides))
            .filter_map(|(f, s)| Some((f.path.clone(), s?)))
            .collect();
        self.sides = files.iter().map(|f| old_sides.remove(&f.path)).collect();
        self.changes = changes;
        self.files = files;
        self.place_input();
        self.error = None;
        self.lines = self.layout();
        self.selecting = None;
        self.grown.clear();
        self.anchor = anchor
            .filter(|a| self.files.iter().any(|f| f.path == a.path()))
            .and_then(|a| self.lines.get(a.find(&self.files, &self.lines)).copied());
        self.cursor = at.map_or(0, |at| at.find(&self.files, &self.lines));
        if let Some(spot) = self.goto.take() {
            self.go_to(spot);
        }
    }

    /// The PR whose threads show, as `(owner/name, number)`.
    pub fn pr(&self) -> Option<&(String, u32)> {
        self.pr.as_ref()
    }

    pub fn set_pr(&mut self, pr: (String, u32)) {
        self.pr = Some(pr);
    }

    /// The review's bookmarks, newest commit first.
    pub fn bookmarks(&self) -> Vec<String> {
        self.changes
            .iter()
            .rev()
            .flat_map(|c| &c.bookmarks)
            .map(|b| b.trim_end_matches('*').to_string())
            .collect()
    }

    /// Whether the review shows the working copy, whose edits it follows.
    pub fn working_copy(&self) -> bool {
        self.changes.iter().any(|c| c.working_copy)
    }

    pub fn highlighted(&mut self, file: usize, sides: Arc<Sides>) {
        if let Some(slot) = self.sides.get_mut(file) {
            *slot = Some(sides);
        }
    }

    fn layout(&self) -> Vec<Line> {
        let folded: HashSet<usize> = (0..self.files.len())
            .filter(|&f| self.folded.contains(&self.files[f].path))
            .collect();
        let wrap = self.wrap.then(|| self.code_width());
        // Files in the list's order; reviewed ones set apart show only while their heading is
        // open.
        let order = self.list_order();
        rows::lines_with(
            &self.files,
            &order,
            &folded,
            self.split,
            &self.notes(),
            wrap,
        )
    }

    fn relayout(&mut self) {
        let spot = self.lines.get(self.cursor).map(|l| l.spot());
        self.lines = self.layout();
        self.keep_selection();
        self.cursor = match &self.selecting {
            Some(s) => s.buf.line_of(s.buf.sel.head),
            None => spot.map_or(0, |s| rows::find(&self.lines, s)),
        };
    }

    fn current(&self) -> Option<Line> {
        self.lines.get(self.cursor).copied()
    }

    pub(super) fn toggle_file(&mut self, file: usize) {
        let path = self.files[file].path.clone();
        if !self.folded.remove(&path) {
            self.folded.insert(path);
        }
        self.lines = self.layout();
        self.selecting = None;
        self.cursor = rows::find(&self.lines, (file, None, None));
    }

    pub(super) fn set_folded(&mut self, file: usize, folded: bool) {
        let path = self.files[file].path.clone();
        if folded {
            self.folded.insert(path);
        } else {
            self.folded.remove(&path);
        }
        self.relayout();
    }

    fn set_in_list(&mut self, on: bool) {
        self.in_list = on;
        if !on {
            self.list_pick = None;
        }
    }
}
