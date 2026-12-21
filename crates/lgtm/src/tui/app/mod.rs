//! The app in a repo: its screens, and moving between them.

mod draw;
mod input;
mod messages;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use lgtm_core::store::Store;
use lgtm_tui_kit::mode::Mode;

use super::load::{Loader, Msg, Target};
use super::paint::Canvas;
use super::review::Review;
use super::settings::{self, Settings};
use super::term::{self, Term};
use super::{POLL, REFRESH, Screen, drawer, edit, help, inbox, mention, motions, notes, session};
use crate::open_review;

pub(super) struct App {
    pub(super) root: PathBuf,
    pub(super) loader: Loader,
    pub(super) _watcher: Option<notify::RecommendedWatcher>,
    pub(super) _inbox: Option<inbox::Inbox>,
    /// Where `lgtm agent review` learns which review this app shows.
    pub(super) shown: Option<open_review::Mine>,
    /// Whether the watcher snapshots edits, while the review shows the working copy.
    pub(super) snapshots: Arc<AtomicBool>,
    /// Agents to pick from for a selection sent with `a`.
    pub(super) agent_pick: Option<mention::Pick>,
    pub(super) drawer: drawer::Drawer,
    pub(super) review: Option<Review>,
    pub(super) buffers: edit::Editor,
    pub(super) screen: Screen,
    /// The screen leaving the editor goes back to. `None` quits.
    pub(super) editor_back: Option<Screen>,
    /// The screen the review was opened from, which Ctrl-o goes back to.
    pub(super) review_back: Option<Screen>,
    /// The PR given on the command line, whose threads `p` pulls.
    pub(super) pr: Option<String>,
    /// Whether to pull that PR's threads once the first review loads.
    pub(super) pull_pr: bool,
    /// The PR pulled for each review, by its name.
    pub(super) prs: HashMap<String, (String, u32)>,
    pub(super) help: Option<help::Help>,
    pub(super) loads: u64,
    /// The repo's store. `None` when it couldn't be opened.
    pub(super) store: Option<Store>,
    /// The store's data version when last read, to notice the app's writes.
    pub(super) version: Option<i64>,
    pub(super) polled: Instant,
    /// When the editor last snapshotted the working copy.
    pub(super) refreshed: Instant,
    /// The jj action running, and since when.
    pub(super) busy: Option<(&'static str, Instant)>,
    /// The running action makes a new change, which the cursor goes to once it's made.
    pub(super) making: bool,
    /// Whether Shift is held, where the terminal reports it.
    pub(super) shift: bool,
    /// The review's toggles, as last left.
    pub(super) settings: Settings,
    /// The issues screen, once it's been opened, or the folder picker before it.
    pub(super) issues: Option<Box<lgtm_issues::tui::Issues>>,
    pub(super) folders: Option<lgtm_issues::tui::picker::Picker>,
    /// The root of a workspace picked to open lgtm in instead.
    pub(super) switch_to: Option<PathBuf>,
    /// The notes, once `space n` made them.
    pub(super) notes: Option<notes::Notes>,
    /// The editor's open files and tree, kept for the next run here.
    pub(super) session: session::Keeper,
}

impl App {
    pub(super) fn new(
        root: &Path,
        loader: Loader,
        inbox: Option<inbox::Inbox>,
        pr: Option<String>,
    ) -> Self {
        let shown = open_review::folder(root).and_then(|f| open_review::Mine::start(&f).ok());
        let store = super::store(root);
        let snapshots = Arc::new(AtomicBool::new(false));
        let watcher = loader.watch(root, snapshots.clone()).ok();
        let settings = settings::load();
        let mut buffers = edit::Editor::new(root);
        buffers.files = settings.files;
        buffers.files_width = settings.editor_files_width;
        buffers.wrap = settings.editor_wrap;
        buffers.guides_on = settings.editor_guides;
        buffers.render_markdown = settings.render_markdown;
        buffers.set_heat_on(settings.heat);
        if !loader.has_repo() {
            buffers.modes = vec![Mode::Issues];
        }
        let mut session = session::Keeper::new(root);
        if let Some(s) = session.load() {
            buffers.resume(&s);
        }
        let mut drawer = drawer::Drawer::default();
        drawer.picker.git = loader.is_git();
        loader.log();
        loader.files(root);
        loader.decor();
        loader.workspace_name(root);
        App {
            root: root.to_path_buf(),
            loader,
            _watcher: watcher,
            _inbox: inbox,
            shown,
            snapshots,
            version: store.as_ref().and_then(|s| s.data_version().ok()),
            store,
            polled: Instant::now(),
            refreshed: Instant::now(),
            busy: None,
            making: false,
            shift: false,
            drawer,
            review: None,
            buffers,
            screen: Screen::Editor,
            editor_back: None,
            review_back: None,
            pull_pr: pr.is_some(),
            pr,
            prs: HashMap::new(),
            help: None,
            agent_pick: None,
            loads: 0,
            settings,
            issues: None,
            folders: None,
            switch_to: None,
            notes: None,
            session,
        }
    }

    pub(super) fn run(&mut self, term: &mut Term, rx: &Receiver<Msg>) -> anyhow::Result<()> {
        loop {
            term.terminal.draw(|f| {
                let area = f.area();
                let c = &mut Canvas::new(f.buffer_mut(), area);
                self.draw(c);
                if let Some(at) = c.bar {
                    f.set_cursor_position(at);
                }
            })?;
            for ev in term::events()? {
                if self.event(ev) {
                    return Ok(());
                }
            }
            while let Ok(msg) = rx.try_recv() {
                self.message(msg);
            }
            self.tick();
        }
    }

    /// What happens on its own between events: reloads, and work the editor asked for.
    fn tick(&mut self) {
        self.issues_tick();
        // Agents change files while the editor is open too, so both trees keep up.
        if self.screen == Screen::Editor && self.refreshed.elapsed() >= REFRESH {
            self.refreshed = Instant::now();
            // A snapshot that changed something lands as an operation, which reloads.
            self.loader.decor();
            // Catches files the watcher missed.
            self.loader.files(&self.root);
        }
        if self.polled.elapsed() >= POLL {
            self.polled = Instant::now();
            self.poll_store();
            self.record_shown();
            self.buffers.check_disk();
            self.session.keep(self.buffers.session());
        }
        self.buffers.tick();
        if let Some(n) = self.notes.as_mut() {
            n.editor.tick();
        }
        for name in self.buffers.take_base_requests() {
            self.loader.base(name);
        }
        for (name, text) in self.buffers.take_resolve_requests() {
            self.loader.resolve(name, text);
        }
        if std::mem::take(&mut self.buffers.saved) {
            self.loader.decor();
        }
    }

    pub(super) fn open(&mut self, target: Target) {
        self.loads += 1;
        self.loader.review(self.loads, target.clone());
        let mut review = Review::new(self.loads, target);
        review.apply(&self.settings);
        if let Some(pr) = self.prs.get(&review.revset) {
            review.set_pr(pr.clone());
        }
        self.review = Some(review);
        self.screen = Screen::Review;
    }

    /// Whether lgtm can quit or move to another workspace: not over unsaved edits, which it
    /// shows instead. Every way out asks here.
    pub(super) fn may_leave(&mut self) -> bool {
        if !self.buffers.blocks_quit() {
            return true;
        }
        self.drawer.close();
        if let Some(n) = self.notes.as_mut() {
            n.focused = false;
        }
        if self.screen != Screen::Editor {
            self.editor_back = Some(self.screen);
            self.screen = Screen::Editor;
        }
        false
    }

    /// Drops the unsaved edits, so lgtm can quit.
    pub(super) fn drop_unsaved(&mut self) -> bool {
        matches!(self.buffers.quit(true), edit::Outcome::Quit)
    }

    /// Goes back to the screen this one was reached from, for Ctrl-o.
    fn back(&mut self) {
        let to = match self.screen {
            Screen::Issues => None,
            Screen::Editor => self.editor_back,
            Screen::Review => self.review_back,
        };
        match to {
            Some(Screen::Review) if self.review.is_some() => self.screen = Screen::Review,
            Some(Screen::Editor) => self.screen = Screen::Editor,
            Some(Screen::Issues) => self.show_issues(None),
            _ => {}
        }
    }

    /// Loads what's on screen again after a jj operation.
    fn reload(&mut self) {
        self.loader.log();
        self.loader.files(&self.root);
        self.loader.decor();
        if let Some(r) = self.review.as_mut() {
            self.loads += 1;
            r.id = self.loads;
            self.loader.review(self.loads, r.target.clone());
        }
    }

    /// Goes to the editor from the review, at `at` or on the buffer it had.
    fn show_editor(&mut self, at: Option<(String, u32)>) {
        if let Some((path, line)) = at
            && let Err(e) = self.buffers.open(&path, line)
        {
            if let Some(r) = self.review.as_mut() {
                r.notice = Some(format!("couldn't open {path}: {e}"));
            }
            return;
        }
        self.screen = Screen::Editor;
        self.editor_back = Some(Screen::Review);
    }

    /// Shows `name` at `line` in the editor, from whatever screen is up.
    fn open_file(&mut self, name: &str, line: u32) {
        if let Err(e) = self.buffers.open(name, line) {
            self.buffers.notice = Some(format!("couldn't open {name}: {e}"));
            return;
        }
        self.help = None;
        self.drawer.close();
        if self.screen != Screen::Editor {
            self.editor_back = Some(self.screen);
            self.screen = Screen::Editor;
        }
    }

    /// Goes to the review from the editor, on `path`'s `line`, opening the working copy's
    /// review when none is open, or when the open one doesn't change `path` and the working
    /// copy does.
    fn show_review(&mut self, path: &str, line: u32, text: &str) {
        if !self.in_repo() {
            return;
        }
        let stale = self.review.as_ref().is_none_or(|r| {
            !path.is_empty()
                && !r.working_copy()
                && !r.changes_file(path)
                && self.buffers.changed(path)
        });
        match stale {
            false => self.reload(),
            true => self.open(Target::Revset("@".into())),
        }
        if let Some(r) = self.review.as_mut().filter(|_| !path.is_empty()) {
            r.go_to_line(path, line, text);
        }
        self.screen = Screen::Review;
        self.review_back = Some(Screen::Editor);
    }

    /// Whether there are revisions to show. Says so when there aren't.
    fn in_repo(&mut self) -> bool {
        let has = self.loader.has_repo();
        if !has {
            self.notice("not in a jj or git repo".into());
        }
        has
    }

    /// Opens the revisions drawer on the working copy, or the review's newest commit.
    pub(super) fn show_revisions(&mut self) {
        if !self.in_repo() {
            return;
        }
        let at = match self
            .review
            .as_ref()
            .filter(|_| self.screen == Screen::Review)
        {
            Some(r) => r.newest().map(str::to_string),
            None => self.drawer.picker.working_copy_id(),
        };
        self.drawer.show(at.as_deref());
    }

    /// Runs a jj action, showing it as running until it's done.
    fn act(&mut self, action: lgtm_core::jj::JjAction) {
        self.busy = Some((motions::doing(&action), Instant::now()));
        self.making = matches!(
            action,
            lgtm_core::jj::JjAction::NewAfter { .. } | lgtm_core::jj::JjAction::NewBefore { .. }
        );
        self.loader.act(action);
    }

    /// Sends `text` to an agent, or asks which.
    pub(super) fn mention(&mut self, text: String) {
        match mention::send(text) {
            mention::Sent::Done => {}
            mention::Sent::Pick(pick) => self.agent_pick = Some(pick),
            mention::Sent::Notice(n) => self.notice(n),
        }
    }

    /// The text selected on the screen in view, for ⌘C to copy.
    fn selection(&self) -> Option<String> {
        if self.help.is_some() {
            return None;
        }
        if self.notes_active() {
            return self.notes.as_ref()?.editor.selection();
        }
        match self.screen {
            Screen::Editor => self.buffers.selection(),
            Screen::Review => self.review.as_ref()?.selected(),
            Screen::Issues => self.issues.as_ref()?.selection(),
        }
    }

    /// A yank in review: on the system clipboard, and what the editors' `p` pastes.
    fn yank(&mut self, r: crate::edit::ops::Register) {
        if let Err(e) = lgtm_tui_kit::clipboard::copy(&r.text) {
            self.notice(format!("couldn't copy: {e}"));
        }
        if let Some(n) = self.notes.as_mut() {
            n.editor.set_register(r.clone());
        }
        self.buffers.set_register(r);
    }

    /// Shows `n` on the screen that's up.
    fn notice(&mut self, n: String) {
        if self.notes_active()
            && let Some(notes) = self.notes.as_mut()
        {
            notes.editor.notice = Some(n);
            return;
        }
        match self.review.as_mut() {
            Some(r) if self.screen != Screen::Editor => r.notice = Some(n),
            _ => self.buffers.notice = Some(n),
        }
    }
}
