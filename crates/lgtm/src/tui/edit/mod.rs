//! The editor screen: open buffers, the one in view, the `:` command line, and the keys.

mod actions;
mod click;
use lgtm_tui_kit::clipboard;
mod cmdline;
mod code;
mod command;
mod complete;
pub(crate) mod draw;
mod finder;
mod guides;
pub mod help;
mod jumps;
mod labels;
mod peek;
mod popup;
mod problems;
mod prompt;
mod reveal;
mod save;
mod scratch;
mod scroll;
mod session;
mod signature;
mod split;

use scroll::Place;
pub use split::FLAG as SPLIT_FLAG;

use crate::tui::help::Group;
use std::path::{Path, PathBuf};

use lgtm_core::syntax::Segment;
use lgtm_tui_kit::markdown as preview;
use lgtm_tui_kit::mode;
use ratatui::crossterm::event::KeyEvent;

use crate::edit::buffer::{Buffer, Sel};
use crate::edit::fold::Folds;
use crate::edit::gutter::Mark;
use crate::edit::keymap::{self, Pick};
use crate::edit::keys::{Action, Keys, Mode, View};
use crate::edit::motion;
use crate::tui::files::FileTree;
use crate::tui::resolve::{self, Resolver};
use crate::tui::width;

pub enum Outcome {
    None,
    /// Quit lgtm.
    Quit,
    /// Go to the review, on this file's line from 1, which holds this text.
    Review(String, u32, String),
    /// Send where these lines are to an agent.
    Mention(String),
    /// Go to the issues screen.
    Issues,
    /// Open the revisions drawer.
    Revisions,
    /// Show the notes, or hide them.
    Notes,
}

/// A buffer with where it's scrolled to and its colors.
pub struct Open {
    pub buf: Buffer,
    /// The file's path with links followed, as language servers name it.
    real: PathBuf,
    /// The first line and column in view.
    top: usize,
    left: usize,
    /// The wheel scrolled the view away from the cursor, keeping the selection. The view
    /// follows the cursor again on the next key.
    loose: bool,
    /// Where the next draw puts the cursor in the view.
    place: Option<Place>,
    /// Highlight segments per line, and the buffer version they're for.
    colors: Option<(u64, Vec<Vec<Segment>>)>,
    folds: Folds,
    /// Whether the base was asked for.
    base_asked: bool,
    /// The gutter's marks, and the buffer version they're for.
    marks: Option<(u64, Vec<Option<Mark>>)>,
    /// Whether the file changed on disk under unsaved edits.
    pub conflict: bool,
    /// Resolving the file's conflicts, which then shows in place of its text.
    pub resolve: Option<Box<Resolver>>,
    /// Whether jj was asked about the conflicts' sides.
    resolve_asked: bool,
    /// The markdown rendered, which then shows in place of its text.
    preview: Option<Box<preview::Preview>>,
}

impl Open {
    fn new(buf: Buffer) -> Self {
        Self {
            real: std::fs::canonicalize(&buf.path).unwrap_or_else(|_| buf.path.clone()),
            buf,
            top: 0,
            left: 0,
            loose: false,
            place: None,
            colors: None,
            folds: Folds::default(),
            base_asked: false,
            marks: None,
            conflict: false,
            resolve: None,
            resolve_asked: false,
            preview: None,
        }
    }

    /// Resolves the file's conflicts, when it has any.
    fn start_resolving(&mut self) -> bool {
        let text = self.buf.text.to_string();
        if !lgtm_core::resolve::has_conflicts(&text) {
            return false;
        }
        self.resolve = Some(Box::new(Resolver::new(&self.buf.name, &text)));
        self.resolve_asked = false;
        true
    }

    /// Whether it has edits or picks that saving would write.
    pub fn dirty(&self) -> bool {
        self.buf.dirty() || self.resolve.as_ref().is_some_and(|r| r.dirty())
    }
}

/// Opens a link from a preview: a web address in the browser, else a path from the
/// workspace in whatever opens it.
fn open_link(url: &str) {
    let _ = std::process::Command::new("open")
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Puts the cursor on `line`, from 1, at its first char that isn't a space.
fn go_line(b: &mut Buffer, line: usize) {
    let line = (line.max(1) - 1).min(b.last_line());
    b.extra.clear();
    b.sel = Sel::point(motion::first_non_blank(b, line));
    b.clamp();
}

pub struct Editor {
    root: PathBuf,
    pub open: Vec<Open>,
    cur: usize,
    keys: Keys,
    /// The `:` or `/` line being typed.
    prompt: Option<prompt::Prompt>,
    /// The lines typed in it before.
    history: prompt::Histories,
    /// A failure or warning to show until the next key.
    pub notice: Option<String>,
    /// Lines of text the editor had when last drawn.
    height: usize,
    /// The list `space` opened, over the text.
    finder: Option<finder::Finder>,
    /// The list last closed, for `space '`.
    last_finder: Option<finder::Finder>,
    /// The repo's files beside the text, open down to the buffer in view.
    sidebar: FileTree,
    /// Whether keys go to the sidebar.
    in_sidebar: bool,
    /// Whether the sidebar shows, when there's room.
    pub files: bool,
    /// The text area's width when `space b` showed the sidebar, so it shows on a narrow
    /// screen too until the screen gets narrower.
    files_asked: Option<u16>,
    /// The text area's width as last drawn, with the sidebar.
    body_width: u16,
    /// Columns the text had when last drawn, which wrapped lines wrap at.
    text_width: usize,
    /// Whether a file was saved since this was last cleared.
    pub saved: bool,
    /// The sidebar's width with its border, once `<` or `>` set it.
    pub files_width: Option<u16>,
    /// Where a `C-w <` or `C-w >` divider move stands.
    divider: width::Divider,
    /// Whether long lines wrap at the view's edge.
    pub wrap: bool,
    /// Whether indent guides show.
    pub guides_on: bool,
    /// Whether markdown files open rendered: as the last one was left.
    pub render_markdown: bool,
    /// The sidebar's width as last drawn, 0 when hidden.
    sidebar_width: u16,
    /// The rows of text as last drawn, top down.
    rows: Vec<click::TextRow>,
    /// The jj workspace the editor is in, when it isn't the default one.
    pub workspace: Option<String>,
    /// Where a drag over the text started.
    drag_from: Option<usize>,
    /// The char the last click was on, and when.
    clicked: Option<(usize, std::time::Instant)>,
    /// The screens `space m` can switch to.
    pub modes: Vec<mode::Mode>,
    /// `space m` where the text's own keys don't run: the tree, a preview, a resolver.
    leader: mode::Leader,
    /// The language servers.
    servers: code::Servers,
    /// What the server said about the code at the cursor, over the text.
    hover: Option<code::Hover>,
    /// Completions for the word being typed, under it.
    menu: Option<complete::Menu>,
    /// Code actions to pick from, under the cursor.
    actions: Option<actions::Actions>,
    /// Where the cursor was before it jumped.
    jumps: jumps::Jumps,
    /// The signatures of the call being typed, over the cursor.
    signature: Option<signature::SigHelp>,
    /// Whether this is the notes: one unnamed buffer, sent and copied as text.
    scratch: bool,
}

/// Whether a click with `mods` stretches the selection: Shift, or Alt where the terminal keeps
/// Shift-clicks for its own selection.
fn extends(mods: ratatui::crossterm::event::KeyModifiers) -> bool {
    use ratatui::crossterm::event::KeyModifiers;
    mods.intersects(KeyModifiers::ALT | KeyModifiers::SHIFT)
}

/// The `space` keys that work on the text, so the markdown preview leaves them out.
const TEXT_ONLY: &[&str] = &[
    "space c", "space x", "space k", "space w", "space i", "space .", "space z",
];

/// Whether the `space` keys `seq` do anything over the markdown preview.
pub(super) fn preview_has_key(seq: &str) -> bool {
    !TEXT_ONLY.contains(&seq)
}

impl Editor {
    pub fn new(root: &Path) -> Self {
        let (servers, failed) = code::Servers::new(root);
        Self {
            root: root.to_path_buf(),
            open: vec![],
            cur: 0,
            keys: Keys::default(),
            prompt: None,
            history: prompt::Histories::default(),
            height: 20,
            finder: None,
            last_finder: None,
            sidebar: FileTree::default(),
            in_sidebar: false,
            files: true,
            files_asked: None,
            body_width: 0,
            text_width: 0,
            saved: false,
            files_width: None,
            divider: width::Divider::Off,
            wrap: false,
            guides_on: false,
            render_markdown: false,
            sidebar_width: 0,
            rows: vec![],
            workspace: None,
            drag_from: None,
            clicked: None,
            modes: vec![mode::Mode::Review, mode::Mode::Issues],
            leader: mode::Leader::default(),
            servers,
            hover: None,
            menu: None,
            actions: None,
            jumps: jumps::Jumps::default(),
            signature: None,
            scratch: false,
            notice: failed,
        }
    }

    /// The buffers whose base the gutter still needs, marked as asked for. Files outside
    /// the root and files git ignores have none, and the files must be listed to know which
    /// are ignored.
    pub fn take_base_requests(&mut self) -> Vec<String> {
        if !self.sidebar.loaded {
            return vec![];
        }
        let sidebar = &self.sidebar;
        self.open
            .iter_mut()
            .filter_map(|o| {
                (!std::mem::replace(&mut o.base_asked, true)).then(|| o.buf.name.clone())
            })
            .filter(|name| !Path::new(name).is_absolute() && !sidebar.is_ignored(name))
            .collect()
    }

    /// The files being resolved whose sides jj should fill in, marked as asked for.
    pub fn take_resolve_requests(&mut self) -> Vec<(String, String)> {
        self.open
            .iter_mut()
            .filter_map(|o| {
                let ask = o.resolve.is_some() && !std::mem::replace(&mut o.resolve_asked, true);
                ask.then(|| (o.buf.name.clone(), o.buf.text.to_string()))
            })
            .collect()
    }

    /// Takes the sides jj filled in for the file `name`, when its text is still `text`.
    pub fn set_resolve(&mut self, name: &str, text: &str, filled: &lgtm_core::resolve::Session) {
        if let Some(o) = self.open.iter_mut().find(|o| o.buf.name == name)
            && o.buf.text == text
            && let Some(r) = o.resolve.as_mut()
        {
            r.adopt(filled);
        }
    }

    /// Asks for every buffer's base again, after jj may have moved `@-`.
    pub fn bases_stale(&mut self) {
        self.open.iter_mut().for_each(|o| o.base_asked = false);
    }

    pub fn set_base(&mut self, name: &str, text: String) {
        if let Some(o) = self.open.iter_mut().find(|o| o.buf.name == name) {
            if o.buf.base.as_deref() != Some(text.as_str()) {
                o.marks = None;
            }
            o.buf.base = Some(text);
        }
    }

    /// Takes what other programs wrote to open files: a buffer with no unsaved edits reads
    /// it, and one with edits is marked as in conflict.
    pub fn check_disk(&mut self) {
        for o in &mut self.open {
            if let Some(text) = o.buf.disk_text() {
                if o.dirty() {
                    o.conflict = true;
                } else {
                    o.buf.take_disk(&text);
                    if o.resolve.is_some() && !o.start_resolving() {
                        o.resolve = None;
                    }
                }
            }
        }
    }

    /// Takes how the working copy changes files, for the sidebar.
    pub fn set_decor(&mut self, decor: crate::tui::decor::Decorations) {
        self.sidebar.decor = decor;
    }

    /// Whether the working copy changes `path`, as the trees color it.
    pub fn changed(&self, path: &str) -> bool {
        self.sidebar.decor.file(path).is_some()
    }

    /// Takes files written outside: heat for them, word to the language servers, and whether
    /// the file list needs reading again because files came or went.
    pub fn written(&mut self, paths: &[String]) -> bool {
        self.servers.lsp.files_changed(paths);
        self.sidebar.heat.written(paths);
        self.sidebar.stale(paths)
    }

    /// Whether the file list needs reading again because files git ignores came or went.
    pub fn listing_stale(&self, paths: &[String]) -> bool {
        self.sidebar.stale(paths)
    }

    /// Whether the sidebar shows heat.
    pub fn heat_on(&self) -> bool {
        self.sidebar.heat_on
    }

    pub fn set_heat_on(&mut self, on: bool) {
        self.sidebar.heat_on = on;
    }

    /// Takes the repo's files, for the sidebar and `space o`.
    pub fn set_files(&mut self, listing: crate::tui::walk::Listing) {
        self.sidebar.set_listing(listing);
        if self.finder.is_some() {
            let paths = self.listed();
            if let Some(f) = self.finder.as_mut() {
                f.set_paths(paths);
            }
        }
    }

    /// Shows only the folder `scope` of the root in the tree and the file lists.
    pub fn set_scope(&mut self, scope: &str) {
        self.sidebar.set_scope(scope);
    }

    /// The files git doesn't ignore, each with whether it has unsaved edits.
    fn listed(&self) -> Vec<(String, bool)> {
        let dirty = |p: &str| self.open.iter().any(|o| o.buf.name == p && o.dirty());
        self.sidebar
            .files()
            .map(|p| (p.clone(), dirty(p)))
            .collect()
    }

    /// Opens the file `name`, a path in the workspace, at `line`, from 1, or goes to it when
    /// it's open already. Line 0 leaves an open file's cursor where it was.
    pub fn open(&mut self, name: &str, line: u32) -> std::io::Result<()> {
        let (at, new) = match self.open.iter().position(|o| o.buf.name == name) {
            Some(i) => (i, false),
            None => {
                let buf = Buffer::open(&self.root.join(name), name)?;
                let mut open = Open::new(buf);
                open.start_resolving();
                self.open.push(open);
                (self.open.len() - 1, true)
            }
        };
        self.cur = at;
        self.keys.mode = Mode::Normal;
        if line > 0 || new {
            go_line(&mut self.open[at].buf, line as usize);
        }
        let open = &mut self.open[at];
        if new && self.render_markdown && crate::edit::markdown::is_markdown(&open.buf.name) {
            let top = open.buf.line_of(open.buf.sel.head);
            open.preview = Some(Box::new(preview::Preview::new(top)));
        }
        if !Path::new(name).is_absolute() {
            self.sidebar.reveal(name);
        }
        Ok(())
    }

    /// Opens `file`, else the buffer in view at its cursor's line, in an lgterm or herdr pane
    /// to the right or below. Elsewhere `file` opens as a buffer here.
    pub fn split(&mut self, file: Option<&str>, right: bool) {
        let here = self.open.get(self.cur).map(|o| {
            let line = match &o.preview {
                Some(p) => p.src_line(),
                None => o.buf.line_of(o.buf.sel.head),
            };
            (o.buf.name.clone(), line as u32 + 1)
        });
        let (name, line) = match (file, here) {
            (Some(f), Some((name, line))) if f == name => (name, line),
            (Some(f), _) => (f.to_string(), 1),
            (None, Some(at)) => at,
            (None, None) => return,
        };
        let failed = if let Some(host) = split::host() {
            split::open(&host, &self.root.join(&name), line, right).err()
        } else if file.is_some() {
            self.open(&name, 0).err()
        } else {
            self.notice = Some("no pane to split".into());
            return;
        };
        if let Some(e) = failed {
            self.notice = Some(format!("couldn't open {name}: {e}"));
        }
    }

    /// A click in the sidebar opens a file or a folder, and the wheel scrolls it. Over the
    /// text the wheel scrolls the view three lines a notch, the cursor moving only to stay in
    /// its margin, unless there's a selection to keep. Without word wrap, a sideways or
    /// Shift-wheel scrolls three columns a notch, the cursor staying put. A click or a drag
    /// moves the cursor or selects, and a Shift- or Alt-click stretches the selection.
    pub fn mouse(&mut self, ev: ratatui::crossterm::event::MouseEvent) {
        use ratatui::crossterm::event::{MouseButton, MouseEventKind};
        if self.finder.is_some() {
            return;
        }
        if matches!(
            ev.kind,
            MouseEventKind::Down(_)
                | MouseEventKind::ScrollDown
                | MouseEventKind::ScrollUp
                | MouseEventKind::ScrollLeft
                | MouseEventKind::ScrollRight
        ) {
            self.close_menu();
        }
        if !self.sidebar.contains(ev.column, ev.row)
            && let Some(p) = self.open.get_mut(self.cur).and_then(|o| o.preview.as_mut())
        {
            match ev.kind {
                MouseEventKind::ScrollDown => p.scroll(3),
                MouseEventKind::ScrollUp => p.scroll(-3),
                MouseEventKind::Down(MouseButton::Left)
                    if let Some(url) = p.link_at(ev.column, ev.row) =>
                {
                    open_link(url);
                }
                kind => p.mouse(kind, ev.column, ev.row, extends(ev.modifiers)),
            }
            return;
        }
        if !self.sidebar.contains(ev.column, ev.row) || self.drag_from.is_some() {
            if let Some(by) = crate::tui::wheel::sideways(ev) {
                return self.scroll_side(by);
            }
            let by = match ev.kind {
                MouseEventKind::ScrollDown => 3,
                MouseEventKind::ScrollUp => -3,
                kind => {
                    let extend = extends(ev.modifiers);
                    return self.text_mouse(kind, ev.column, ev.row, extend);
                }
            };
            // A selection stays put while the view moves over the text.
            let keep = self.keys.mode == Mode::Select
                || self.drag_from.is_some()
                || self
                    .open
                    .get(self.cur)
                    .is_some_and(|o| o.buf.sel.anchor != o.buf.sel.head);
            self.scroll_by(by, keep);
            if keep && let Some(o) = self.open.get_mut(self.cur) {
                o.loose = true;
            }
            return;
        }
        match ev.kind {
            MouseEventKind::ScrollDown => self.sidebar.scroll(3),
            MouseEventKind::ScrollUp => self.sidebar.scroll(-3),
            MouseEventKind::Down(MouseButton::Left) => {
                if let crate::tui::files::Outcome::Open(path) = self.sidebar.click(ev.row) {
                    self.in_sidebar = false;
                    if let Err(e) = self.open(&path, 0) {
                        self.notice = Some(format!("couldn't open {path}: {e}"));
                    }
                }
            }
            _ => {}
        }
    }

    /// Moves the divider beside the file tree by `step`, and lets `<` and `>` move it again.
    fn move_divider(&mut self, step: i32) {
        if self.sidebar_width > 0 {
            let step = crate::tui::side::toward_files(step);
            self.files_width = Some(width::moved(self.sidebar_width, step, draw::SIDEBAR_MIN));
            self.divider = width::Divider::Moving;
        }
    }

    /// Moves in the sidebar's tree, opens and closes its folders, and opens its files.
    fn sidebar_key(&mut self, key: KeyEvent) {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(step) = crate::tui::side::files_step(&mut self.divider, &key) {
            if let Some(step) = step {
                self.files_width = Some(width::moved(self.sidebar_width, step, draw::SIDEBAR_MIN));
            }
            return;
        }
        let code = match key.code {
            KeyCode::Char('j') if !ctrl => KeyCode::Down,
            KeyCode::Char('k') if !ctrl => KeyCode::Up,
            KeyCode::Char('h') => KeyCode::Left,
            KeyCode::Char('l') => KeyCode::Right,
            KeyCode::Char('d') if ctrl => KeyCode::PageDown,
            KeyCode::Char('u') if ctrl => KeyCode::PageUp,
            KeyCode::Char('g') => KeyCode::Home,
            KeyCode::Char('G') => KeyCode::End,
            KeyCode::Esc | KeyCode::Tab => {
                if !self.open.is_empty() {
                    self.leave_sidebar();
                }
                return;
            }
            KeyCode::Char(':') => {
                self.open_prompt(prompt::Line::Command);
                return;
            }
            KeyCode::Char('n') => {
                self.open_prompt(prompt::Line::New);
                return;
            }
            code @ (KeyCode::Up
            | KeyCode::Down
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::Enter) => code,
            _ => return,
        };
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        if let crate::tui::files::Outcome::Open(path) = self.sidebar.key(key) {
            match self.open(&path, 0) {
                Ok(()) => self.in_sidebar = false,
                Err(e) => self.notice = Some(format!("couldn't open {path}: {e}")),
            }
        }
    }

    /// Whether keys go to the tree, a preview or a resolver, which have no space menu of
    /// their own.
    fn bare(&self) -> bool {
        self.in_sidebar || self.open.is_empty() || self.resolver().is_some_and(|r| !r.editing())
    }

    /// The screen for `to`: the review lands on the cursor's line in the file in view.
    fn switch(&self, to: mode::Mode) -> Outcome {
        match to {
            mode::Mode::Review => match self.current() {
                Some(b) => {
                    let line = b.line_of(b.sel.head);
                    let text = b.slice(b.line_start(line), b.line_end(line));
                    Outcome::Review(b.name.clone(), line as u32 + 1, text)
                }
                None => Outcome::Review(String::new(), 0, String::new()),
            },
            mode::Mode::Issues => Outcome::Issues,
            mode::Mode::Editor => Outcome::None,
        }
    }

    /// Puts the keys in the sidebar, as when no file is open.
    pub fn browse(&mut self) {
        self.in_sidebar = true;
    }

    /// Back to the text, the tree's cursor back on the buffer in view.
    fn leave_sidebar(&mut self) {
        self.in_sidebar = false;
        if let Some(name) = self.current().map(|b| b.name.clone()) {
            self.sidebar.reveal(&name);
        }
    }

    /// Shows the markdown file in view rendered, or its text again at the line that was at
    /// the top.
    fn toggle_preview(&mut self) {
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        if let Some(p) = open.preview.take() {
            let line = p.src_line();
            open.top = line;
            go_line(&mut open.buf, line + 1);
            self.render_markdown = false;
            return;
        }
        if !crate::edit::markdown::is_markdown(&open.buf.name) {
            self.notice = Some("not markdown".into());
            return;
        }
        self.keys.mode = Mode::Normal;
        open.preview = Some(Box::new(preview::Preview::new(open.top)));
        self.render_markdown = true;
    }

    /// Shows the next open file, or the one before, wrapping around.
    fn cycle_file(&mut self, forward: bool) {
        let n = self.open.len();
        if n < 2 {
            return;
        }
        self.push_jump();
        self.cur = if forward {
            (self.cur + 1) % n
        } else {
            (self.cur + n - 1) % n
        };
        self.keys.mode = Mode::Normal;
        if let Some(name) = self.current().map(|b| b.name.clone())
            && !Path::new(&name).is_absolute()
        {
            self.sidebar.reveal(&name);
        }
    }

    /// Makes `r` what `p` pastes, for a yank made in review.
    pub fn set_register(&mut self, r: crate::edit::ops::Register) {
        self.keys.set_register(r);
    }

    /// The text selected in view: in the markdown preview, or more than one character of the
    /// file's selection.
    pub fn selection(&self) -> Option<String> {
        let open = self.open.get(self.cur)?;
        if let Some(p) = &open.preview {
            return Some(p.selection()).filter(|t| !t.is_empty());
        }
        let b = &open.buf;
        (b.sel.to() > b.sel.from()).then(|| b.slice(b.sel.from(), b.sel.to() + 1))
    }

    /// Whether unsaved edits keep the editor from quitting. If so, says which files and
    /// shows one: the file in view when it's one of them, else the first.
    pub fn blocks_quit(&mut self) -> bool {
        let unsaved = self.unsaved();
        if unsaved.is_empty() {
            return false;
        }
        self.notice = Some(format!("unsaved: {}", unsaved.join(", ")));
        if !self.open.get(self.cur).is_some_and(|o| o.dirty()) {
            let Some(i) = self.open.iter().position(|o| o.dirty()) else {
                return true;
            };
            self.cur = i;
            self.keys.mode = Mode::Normal;
            if let Some(name) = self.current().map(|b| b.name.clone())
                && !Path::new(&name).is_absolute()
            {
                self.sidebar.reveal(&name);
            }
        }
        self.in_sidebar = false;
        true
    }

    /// Opens a list of `kind` to pick from.
    pub fn pick(&mut self, kind: Pick) {
        if kind == Pick::Last {
            if let Some(mut f) = self.last_finder.take() {
                f.forget_peeks();
                self.finder = Some(f);
            }
            return;
        }
        let paths: Vec<(String, bool)> = match kind {
            Pick::Files | Pick::Grep => self.listed(),
            Pick::Found | Pick::Last => vec![],
        };
        self.finder = Some(finder::Finder::new(kind, &self.root, paths));
    }

    /// Closes the list, keeping it for `space '`.
    fn close_finder(&mut self) {
        self.last_finder = self.finder.take();
    }

    fn finder_key(&mut self, key: KeyEvent) -> Outcome {
        let Some(f) = self.finder.as_mut() else {
            return Outcome::None;
        };
        match f.key(key) {
            finder::Outcome::None => {}
            finder::Outcome::Close => {
                self.close_finder();
                if self.open.is_empty() {
                    self.in_sidebar = true;
                }
            }
            finder::Outcome::Pick(it, finder::How::Here) => {
                self.close_finder();
                self.go_to(&it);
            }
            finder::Outcome::Pick(it, finder::How::Behind) => self.go_to(&it),
            finder::Outcome::Pick(it, finder::How::Split { right }) => {
                let Some(host) = split::host() else {
                    self.notice = Some("no pane to split".into());
                    return Outcome::None;
                };
                self.close_finder();
                let line = it.line.unwrap_or_else(|| {
                    self.open
                        .iter()
                        .find(|o| o.buf.name == it.path)
                        .map_or(1, |o| o.buf.line_of(o.buf.sel.head) as u32 + 1)
                });
                if let Err(e) = split::open(&host, &self.root.join(&it.path), line, right) {
                    self.notice = Some(format!("couldn't open {}: {e}", it.path));
                }
            }
        }
        Outcome::None
    }

    /// Opens a picked item: a place found at its char, else a file at its line.
    fn go_to(&mut self, it: &finder::Item) {
        // A file gone since the list was made isn't opened as a new one.
        if !self.open.iter().any(|o| o.buf.name == it.path)
            && let Err(e) = std::fs::metadata(self.root.join(&it.path))
        {
            self.notice = Some(format!("couldn't open {}: {e}", it.path));
            return;
        }
        let line = it.line.unwrap_or(0);
        match it.col {
            Some(col) => self.jump(&it.path, line.saturating_sub(1) as usize, col),
            None => {
                self.push_jump();
                match self.open(&it.path, line) {
                    Ok(()) if line > 0 => self.place(Place::Align(keymap::Align::Center)),
                    Ok(()) => {}
                    Err(e) => self.notice = Some(format!("couldn't open {}: {e}", it.path)),
                }
            }
        }
    }

    pub fn current(&self) -> Option<&Buffer> {
        self.open.get(self.cur).map(|o| &o.buf)
    }

    /// Has the next draw put the cursor at `place` in the view.
    fn place(&mut self, place: Place) {
        if let Some(o) = self.open.get_mut(self.cur) {
            o.place = Some(place);
        }
    }

    /// Whether `C-o` is the text's, to jump back: in normal or select mode, over the text.
    pub fn takes_jumps(&self) -> bool {
        !self.bare()
            && self.prompt.is_none()
            && self.finder.is_none()
            && !self.previewing()
            && self.resolver().is_none()
            && self.keys.mode != Mode::Insert
    }

    /// The names of buffers with unsaved edits.
    pub fn unsaved(&self) -> Vec<&str> {
        self.open
            .iter()
            .filter(|o| o.dirty())
            .map(|o| o.buf.name.as_str())
            .collect()
    }

    /// Whether a line or a list is open over the text, which takes keys like `C-o`.
    pub fn prompting(&self) -> bool {
        self.prompt.is_some() || self.finder.is_some()
    }

    /// Whether keys are going into text, so screen-wide keys like `?` aren't theirs.
    pub fn typing(&self) -> bool {
        if self.leader.active() {
            return true;
        }
        if let Some(r) = self.resolver() {
            return self.prompt.is_some() || self.finder.is_some() || r.typing();
        }
        self.prompt.is_some()
            || self.finder.is_some()
            || self.keys.mode == Mode::Insert
            || self.keys.waiting()
    }

    /// Whether the file in view shows rendered.
    pub fn previewing(&self) -> bool {
        self.open.get(self.cur).is_some_and(|o| o.preview.is_some())
    }

    /// The resolver of the file in view, when it's resolving.
    pub fn resolver(&self) -> Option<&Resolver> {
        self.open.get(self.cur)?.resolve.as_deref()
    }

    /// The keys for `?`, in groups.
    pub fn help_groups(&self) -> Vec<Group> {
        if self.resolver().is_some() {
            resolve::help_groups()
        } else if self.previewing() {
            help::preview_groups()
        } else {
            help::groups()
        }
    }

    /// Takes text the terminal pasted: into the line being typed or the list's query, else
    /// the text.
    pub fn paste(&mut self, text: &str) {
        self.notice = None;
        if self.prompt.is_some() {
            self.type_in(text);
            return;
        }
        if let Some(f) = self.finder.as_mut() {
            f.paste(text);
            return;
        }
        if self.in_sidebar || self.previewing() {
            return;
        }
        if let Some(r) = self.open.get_mut(self.cur).and_then(|o| o.resolve.as_mut()) {
            r.paste(text);
            return;
        }
        self.close_menu();
        if let Some(open) = self.open.get_mut(self.cur) {
            self.keys
                .put_text(&mut open.buf, &text.replace("\r\n", "\n"));
        }
    }

    /// ⌘C copies the selection and ⌘V pastes, where the terminal passes them on.
    fn command_key(&mut self, key: &KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        if !key.modifiers.contains(KeyModifiers::SUPER)
            || self.prompt.is_some()
            || self.resolver().is_some()
            || self.previewing()
        {
            return false;
        }
        match key.code {
            KeyCode::Char('c') => {
                if let Some(b) = self.current().filter(|b| b.len() > 0) {
                    let text = b.slice(b.sel.from(), b.sel.to() + 1);
                    self.act(Action::Copy(text));
                }
                true
            }
            KeyCode::Char('v') => {
                match clipboard::paste() {
                    Ok(text) => self.paste(&text),
                    Err(e) => self.notice = Some(format!("couldn't paste: {e}")),
                }
                true
            }
            _ => false,
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        self.notice = None;
        self.drop_stale_menu();
        if let Some(o) = self.open.get_mut(self.cur) {
            o.loose = false;
        }
        if self.hover_key(&key) || self.actions_key(&key) {
            return Outcome::None;
        }
        if self.finder.is_none() && !self.in_sidebar && self.command_key(&key) {
            return Outcome::None;
        }
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if self.finder.is_some() {
            return self.finder_key(key);
        }
        if self.bare() {
            match self.leader.key(&key, &self.modes) {
                mode::Press::Pass => {}
                mode::Press::Held => return Outcome::None,
                mode::Press::Switch(to) => return self.switch(to),
                mode::Press::Other(c) => {
                    match c {
                        'f' if self.in_sidebar && !self.open.is_empty() => self.leave_sidebar(),
                        'j' => return Outcome::Revisions,
                        'n' => return Outcome::Notes,
                        'O' => self.reveal(),
                        _ => {}
                    }
                    return Outcome::None;
                }
            }
        }
        if self.in_sidebar || self.open.is_empty() {
            self.in_sidebar = true;
            self.sidebar_key(key);
            return Outcome::None;
        }
        if std::mem::take(&mut self.divider) == width::Divider::Moving
            && let Some(step) = width::angle(&key)
        {
            self.move_divider(step);
            return Outcome::None;
        }
        if let Some(r) = self.open.get_mut(self.cur).and_then(|o| o.resolve.as_mut()) {
            match r.key(key) {
                resolve::Outcome::None => {}
                resolve::Outcome::Command => self.act(Action::Command),
                resolve::Outcome::Notice(n) => self.notice = Some(n),
                resolve::Outcome::Copy(text) => self.act(Action::Copy(text)),
            }
            return Outcome::None;
        }
        if self.previewing() && self.window_key(key) {
            return Outcome::None;
        }
        if self.previewing()
            && let Some(outcome) = self.preview_space_key(key)
        {
            return outcome;
        }
        if let Some(p) = self.open.get_mut(self.cur).and_then(|o| o.preview.as_mut()) {
            match p.key(key) {
                preview::Outcome::None => {}
                preview::Outcome::Command => self.act(Action::Command),
                preview::Outcome::Close => self.toggle_preview(),
            }
            return Outcome::None;
        }
        let inserting = self.keys.mode == Mode::Insert;
        if inserting && (self.signature_key(&key) || self.menu_key(&key)) {
            return Outcome::None;
        }
        self.map_jumps();
        let Some(open) = self.open.get_mut(self.cur) else {
            return Outcome::None;
        };
        open.folds.update(&open.buf);
        let hidden = open.folds.hidden();
        let view = View {
            height: self.height,
            hidden: &hidden,
            wrap: self.wrap.then_some(self.text_width),
        };
        let before = (open.buf.sel, open.buf.extra.clone());
        let action = self.keys.press(&mut open.buf, key, view);
        match self.keys.take_ran() {
            Some(cmd) if cmd.jumps() => {
                let b = &open.buf;
                self.jumps.push(jumps::Jump {
                    name: b.name.clone(),
                    sel: before.0,
                    extra: before.1,
                });
            }
            Some(keymap::Cmd::SearchNext | keymap::Cmd::SearchPrev) => {
                open.place = Some(Place::CenterIfHidden);
            }
            _ => {}
        }
        if let Some(outcome) = self.scratch_outcome(&action) {
            return outcome;
        }
        let Some(open) = self.open.get_mut(self.cur) else {
            return Outcome::None;
        };
        if action == Action::SendToAgent {
            let b = &open.buf;
            let (from, to) = (b.line_of(b.sel.from()), b.line_of(b.sel.to()));
            return Outcome::Mention(crate::tui::mention::lines(&b.name, from + 1, to + 1));
        }
        if inserting {
            self.after_insert_key(&key);
        } else if self.keys.mode == Mode::Insert {
            self.ask_signature();
        }
        if action == Action::Revisions {
            return Outcome::Revisions;
        }
        if let Action::Mode(to) = action {
            if !self.modes.contains(&to) {
                return Outcome::None;
            }
            return self.switch(to);
        }
        self.act(action);
        Outcome::None
    }

    /// Runs `C-w` and the key after it through the text's keys, which leave the text alone
    /// for those. False for any other key.
    fn window_key(&mut self, key: KeyEvent) -> bool {
        let starts = keymap::name(&key).as_deref() == Some("C-w");
        if !starts && !self.keys.pending().starts_with("C-w") {
            return false;
        }
        let Some(open) = self.open.get_mut(self.cur) else {
            return false;
        };
        let view = View {
            height: self.height,
            hidden: &[],
            wrap: None,
        };
        let action = self.keys.press(&mut open.buf, key, view);
        self.act(action);
        true
    }

    /// Runs `space` and the keys after it through the text's keys, over the markdown
    /// preview, leaving out what works on the text. `None` for any other key.
    fn preview_space_key(&mut self, key: KeyEvent) -> Option<Outcome> {
        let pending = self.keys.pending();
        let name = keymap::name(&key)?;
        if !(pending.is_empty() && name == "space" || pending.starts_with("space")) {
            return None;
        }
        let seq = if pending.is_empty() {
            name
        } else {
            format!("{pending} {name}")
        };
        if !preview_has_key(&seq) {
            self.keys.cancel();
            return Some(Outcome::None);
        }
        let open = self.open.get_mut(self.cur)?;
        let view = View {
            height: self.height,
            hidden: &[],
            wrap: None,
        };
        match self.keys.press(&mut open.buf, key, view) {
            Action::Mode(to) if self.modes.contains(&to) => Some(self.switch(to)),
            Action::Revisions => Some(Outcome::Revisions),
            Action::SendToAgent => Some(self.send_preview_selection()),
            action => {
                if let Some(outcome) = self.scratch_outcome(&action) {
                    return Some(outcome);
                }
                self.act(action);
                Some(Outcome::None)
            }
        }
    }

    /// `space a` over the markdown preview: where the selected text is in the file, or the
    /// text itself in the notes. Nothing when none is selected.
    fn send_preview_selection(&self) -> Outcome {
        let Some(open) = self.open.get(self.cur) else {
            return Outcome::None;
        };
        let Some(p) = &open.preview else {
            return Outcome::None;
        };
        if self.scratch {
            let text = p.selection();
            return if text.is_empty() {
                Outcome::None
            } else {
                Outcome::Mention(text)
            };
        }
        match p.selected_src() {
            Some((from, to)) => {
                Outcome::Mention(crate::tui::mention::lines(&open.buf.name, from + 1, to + 1))
            }
            None => Outcome::None,
        }
    }

    /// Does what a key asked of the screen.
    fn act(&mut self, action: Action) {
        match action {
            Action::None => {}
            Action::Command => self.open_prompt(prompt::Line::Command),
            Action::Search => self.open_prompt(prompt::Line::Search),
            Action::SelectMatches { split } => self.open_prompt(prompt::Line::Matches { split }),
            Action::Copy(text) => {
                if let Err(e) = clipboard::copy(&text) {
                    self.notice = Some(format!("couldn't copy: {e}"));
                }
            }
            Action::Notice(n) => self.notice = Some(n),
            Action::Pick(kind) => self.pick(kind),
            Action::CycleFile { forward } => self.cycle_file(forward),
            Action::Preview => self.toggle_preview(),
            Action::Reveal => self.reveal(),
            Action::Code(code) => self.code(code),
            Action::Mode(_) | Action::SendToAgent | Action::Revisions => {}
            Action::Notes | Action::SendNote => {}
            Action::CopyNote => self.copy_note(),
            Action::Sidebar => {
                self.files = true;
                self.in_sidebar = true;
            }
            Action::ToggleSidebar => {
                // It flips what shows: a sidebar hidden for want of room comes up.
                let shown = self.sidebar_width > 0;
                self.files = !shown;
                self.files_asked = (!shown).then_some(self.body_width);
                self.in_sidebar = false;
            }
            Action::ToggleWrap => self.wrap = !self.wrap,
            Action::ToggleGuides => self.guides_on = !self.guides_on,
            Action::Split { right } => self.split(None, right),
            Action::Divider { right } => {
                self.move_divider(if right { width::STEP } else { -width::STEP })
            }
            Action::Scroll { rows, moved } => self.scroll_by(rows, moved),
            Action::Align(align) => self.place(Place::Align(align)),
            Action::JumpBack(n) => self.jump_back(n),
            Action::JumpForward(n) => self.jump_forward(n),
            Action::SaveJump => {
                self.push_jump();
                self.notice = Some("selection saved".into());
            }
            Action::Fold(fold) => {
                if let Some(open) = self.open.get_mut(self.cur) {
                    let b = &mut open.buf;
                    let line = b.line_of(b.sel.head);
                    open.folds.apply(fold, line);
                    // A fold closed over the cursor takes it to the line it shows on.
                    let over = open
                        .folds
                        .hidden()
                        .into_iter()
                        .find(|&(s, e)| s < line && line <= e);
                    if let Some((start, _)) = over {
                        b.sel = Sel::point(b.line_start(start));
                        b.extra.clear();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn editor_on(text: &str) -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), text).unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        (dir, e)
    }

    #[test]
    fn p_pastes_lines_yanked_in_review_below_the_cursor_line() {
        let (_dir, mut e) = editor_on("one\ntwo\n");
        e.set_register(crate::edit::ops::Register {
            text: "a\nb\n".into(),
            lines: true,
            parts: vec![],
        });
        press(&mut e, "p");
        assert_eq!(e.open[0].buf.text.to_string(), "one\na\nb\ntwo\n");
    }

    #[test]
    fn markdown_files_open_rendered_or_not_as_the_last_one_was_left() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["a.md", "b.md", "c.md", "d.txt"] {
            std::fs::write(dir.path().join(f), "# Title\n").unwrap();
        }
        let mut e = Editor::new(dir.path());
        let rendered = |e: &Editor| e.previewing();
        e.open("a.md", 1).unwrap();
        assert!(!rendered(&e));
        press(&mut e, "<space>p");
        assert!(rendered(&e) && e.render_markdown);
        e.open("b.md", 1).unwrap();
        assert!(rendered(&e));
        e.open("d.txt", 1).unwrap();
        assert!(!rendered(&e));
        e.open("b.md", 1).unwrap();
        press(&mut e, "<space>p");
        assert!(!rendered(&e) && !e.render_markdown);
        e.open("c.md", 1).unwrap();
        assert!(!rendered(&e));
    }

    #[test]
    fn the_wheel_keeps_a_selection_and_alt_click_stretches_it() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        use ratatui::layout::Rect;
        let (_dir, mut e) = editor_on(&"xy\n".repeat(20));
        e.files = false;
        let area = Rect::new(0, 0, 30, 6);
        let draw = |e: &mut Editor| {
            e.draw(
                &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
                area,
            )
        };
        let mouse = |e: &mut Editor, kind, row, modifiers| {
            e.mouse(MouseEvent {
                kind,
                column: 7,
                row,
                modifiers,
            })
        };
        draw(&mut e);
        press(&mut e, "x");
        let sel = e.current().unwrap().sel;
        for _ in 0..2 {
            mouse(&mut e, MouseEventKind::ScrollDown, 1, KeyModifiers::NONE);
            draw(&mut e);
        }
        let top = e.open[0].top;
        assert!(top > 0);
        assert_eq!(e.current().unwrap().sel, sel);
        let down = MouseEventKind::Down(MouseButton::Left);
        mouse(&mut e, down, 1, KeyModifiers::ALT);
        let b = e.current().unwrap();
        assert_eq!((b.sel.anchor, b.line_of(b.sel.head)), (sel.anchor, top + 1));
        press(&mut e, "j");
        assert!(!e.open[0].loose);
    }

    #[test]
    fn colon_q_leaves_the_editor_but_not_with_unsaved_edits() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};
        let quit = |e: &mut Editor| {
            for c in [':', 'q'] {
                e.key(KeyEvent::from(KeyCode::Char(c)));
            }
            e.key(KeyEvent::from(KeyCode::Enter))
        };
        let (dir, mut e) = editor_on("one\n");
        assert!(matches!(quit(&mut e), Outcome::Quit));
        e.open[0].buf.insert(0, "x");
        assert!(matches!(quit(&mut e), Outcome::None));
        assert!(e.notice.as_deref().is_some_and(|n| n.contains("a.txt")));

        // The unsaved file comes into view.
        std::fs::write(dir.path().join("b.txt"), "two\n").unwrap();
        e.open("b.txt", 1).unwrap();
        e.in_sidebar = true;
        assert!(matches!(quit(&mut e), Outcome::None));
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("a.txt"));
        assert!(!e.in_sidebar);
    }

    #[test]
    fn a_clean_buffer_takes_what_was_written_to_its_file() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
        e.check_disk();
        assert_eq!(e.open[0].buf.text.to_string(), "one\ntwo\n");
        assert!(!e.open[0].buf.dirty());
        assert!(!e.open[0].conflict);
    }

    #[test]
    fn a_buffer_with_edits_keeps_them_and_is_in_conflict_until_reload() {
        let (dir, mut e) = editor_on("one\n");
        e.open[0].buf.insert(0, "x");
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
        e.check_disk();
        assert_eq!(e.open[0].buf.text.to_string(), "xone\n");
        assert!(e.open[0].conflict);
        e.run_command("reload");
        assert_eq!(e.open[0].buf.text.to_string(), "one\ntwo\n");
        assert!(!e.open[0].conflict);
        // Undo brings the edits back.
        e.open[0].buf.undo();
        assert_eq!(e.open[0].buf.text.to_string(), "xone\n");
    }

    pub(super) fn press(e: &mut Editor, keys: &str) {
        for key in crate::edit::spec::keys(keys) {
            e.key(key);
        }
    }

    #[test]
    fn space_w_wraps_long_lines_and_the_view_follows_the_cursor_down_the_rows() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::layout::Rect;
        let long = "abcdefghijklmnopqrstuvwxyz";
        let (_dir, mut e) = editor_on(&format!("{long}\nend\n").repeat(3));
        e.files = false;
        // Three columns of numbers and three of gutter leave ten for the text.
        let area = Rect::new(0, 0, 16, 4);
        let draw = |e: &mut Editor| {
            let mut screen = Screen::empty(area);
            e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
            (0..area.height)
                .map(|y| {
                    (6..area.width)
                        .map(|x| screen[(x, y)].symbol())
                        .collect::<String>()
                        .trim_end()
                        .to_string()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(draw(&mut e), ["abcdefghij", "end", "abcdefghij", "end"]);
        press(&mut e, "<space>w");
        assert_eq!(draw(&mut e), ["abcdefghij", "klmnopqrst", "uvwxyz", "end"]);
        // Four rows down is the second long line; its last row is the fifth row, so the view
        // moves a line.
        press(&mut e, "jjjj$");
        assert_eq!(draw(&mut e), ["end", "abcdefghij", "klmnopqrst", "uvwxyz"]);
    }

    #[test]
    fn dragging_onto_the_bottom_row_selects_past_it_and_the_view_scrolls() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        use ratatui::layout::Rect;
        let (_dir, mut e) = editor_on("l0\nl1\nl2\nl3\nl4\nl5\n");
        e.files = false;
        let area = Rect::new(0, 0, 30, 3);
        let draw = |e: &mut Editor| {
            e.draw(
                &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
                area,
            )
        };
        let mouse = |e: &mut Editor, kind, row| {
            e.mouse(MouseEvent {
                kind,
                column: 7,
                row,
                modifiers: KeyModifiers::NONE,
            })
        };
        let head_line = |e: &Editor| e.current().map(|b| b.line_of(b.sel.head)).unwrap();
        draw(&mut e);
        mouse(&mut e, MouseEventKind::Down(MouseButton::Left), 0);
        for _ in 0..2 {
            mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), 2);
            draw(&mut e);
        }
        // Each drag selects a line past the bottom row, and the view keeps a row under it.
        assert_eq!((head_line(&e), e.open[0].top), (5, 4));
        assert_eq!(e.current().unwrap().sel.anchor, 1);
        mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), 0);
        assert_eq!(head_line(&e), 3);
    }

    #[test]
    fn clicking_moves_the_cursor_and_dragging_selects_in_any_mode() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        use ratatui::layout::Rect;
        let (_dir, mut e) = editor_on("one\n\ttwo\nthree\n");
        e.files = false;
        let area = Rect::new(0, 0, 30, 6);
        e.draw(
            &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
            area,
        );
        // The text starts at column 6, after the gutter and the numbers.
        let mouse = |e: &mut Editor, kind, column, row| {
            e.mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            })
        };
        let sel = |e: &Editor| e.current().map(|b| (b.sel.anchor, b.sel.head)).unwrap();
        let down = MouseEventKind::Down(MouseButton::Left);
        let drag = MouseEventKind::Drag(MouseButton::Left);
        let up = MouseEventKind::Up(MouseButton::Left);

        press(&mut e, "i");
        // Past the tab's four columns, on the "w" of "two".
        mouse(&mut e, down, 11, 1);
        mouse(&mut e, up, 11, 1);
        assert_eq!((sel(&e), e.keys.mode), ((6, 6), Mode::Insert));

        // Past the end of "one", the cursor goes on its newline.
        mouse(&mut e, down, 20, 0);
        assert_eq!(sel(&e), (3, 3));
        mouse(&mut e, drag, 8, 2);
        mouse(&mut e, up, 8, 2);
        assert_eq!((sel(&e), e.keys.mode), ((3, 11), Mode::Normal));

        press(&mut e, "v");
        mouse(&mut e, down, 6, 0);
        mouse(&mut e, drag, 7, 0);
        assert_eq!((sel(&e), e.keys.mode), ((0, 1), Mode::Select));
        // A double click selects the word, leaving insert mode.
        press(&mut e, "<esc>i");
        for _ in 0..2 {
            mouse(&mut e, down, 12, 1);
            mouse(&mut e, up, 12, 1);
        }
        assert_eq!((sel(&e), e.keys.mode), ((5, 7), Mode::Normal));
    }

    #[test]
    fn ctrl_w_angle_brackets_move_the_divider_until_another_key_and_then_they_indent() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::layout::Rect;
        let (dir, mut e) = editor_on("one\n");
        e.set_files(crate::tui::walk::list(dir.path()));
        let area = Rect::new(0, 0, 120, 10);
        let mut screen = Screen::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let angle = |e: &mut Editor, c| e.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        let before = e.sidebar_width;
        press(&mut e, "<C-w>");
        angle(&mut e, '<');
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        angle(&mut e, '<');
        assert_eq!(e.files_width.map(|w| w.abs_diff(before)), Some(8));
        assert_eq!(e.open[e.cur].buf.text.to_string(), "one\n");
        press(&mut e, "l");
        angle(&mut e, '>');
        assert_ne!(e.open[e.cur].buf.text.to_string(), "one\n");
    }

    #[test]
    fn ctrl_w_runs_in_a_preview_as_in_the_text_and_leaves_the_preview_keys_alone() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::layout::Rect;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# One\n\ntwo\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.md", 1).unwrap();
        e.set_files(crate::tui::walk::list(dir.path()));
        let area = Rect::new(0, 0, 120, 10);
        let mut screen = Screen::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        press(&mut e, "<space>p");
        let before = e.sidebar_width;
        press(&mut e, "<C-w>");
        assert!(e.pending_menu().iter().any(|(k, _)| k == "v"));
        press(&mut e, "<lt>");
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        press(&mut e, "<lt>");
        assert_eq!(e.files_width.map(|w| w.abs_diff(before)), Some(8));
        press(&mut e, "j<C-w>x");
        assert!(e.previewing() && e.pending_menu().is_empty());
        press(&mut e, "<esc>");
        assert!(!e.previewing());
        assert_eq!(e.open[e.cur].buf.text.to_string(), "# One\n\ntwo\n");
    }

    #[test]
    fn the_file_tree_hides_on_a_narrow_screen_until_space_b_shows_it() {
        use ratatui::buffer::Buffer as Screen;
        use ratatui::layout::Rect;
        let (dir, mut e) = editor_on("one\n");
        e.set_files(crate::tui::walk::list(dir.path()));
        let draw = |e: &mut Editor, width| {
            let area = Rect::new(0, 0, width, 10);
            let mut screen = Screen::empty(area);
            e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
            e.sidebar_width > 0
        };
        assert!(draw(&mut e, 120));
        assert!(!draw(&mut e, 80));
        press(&mut e, "<space>b");
        assert!(draw(&mut e, 80));
        press(&mut e, "<space>b");
        assert!(!draw(&mut e, 80));
        // Shown by hand, it still goes when the screen gets narrower.
        press(&mut e, "<space>b");
        assert!(draw(&mut e, 80));
        assert!(!draw(&mut e, 76));
        assert!(!draw(&mut e, 80));
    }

    #[test]
    fn space_a_sends_the_selected_lines() {
        let (_dir, mut e) = editor_on("one\ntwo\nthree\n");
        let out = press_last(&mut e, "j<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "a.txt:2"));
        press(&mut e, "xx");
        let out = press_last(&mut e, "<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "a.txt:2-3"));
    }

    #[test]
    fn space_m_switches_only_to_the_modes_offered_and_the_review_lands_on_the_cursors_line() {
        let (_dir, mut e) = editor_on("one\ntwo\n");
        let out = press_last(&mut e, "j<space>mr");
        assert!(matches!(out, Outcome::Review(p, 2, t) if p == "a.txt" && t == "two"));
        e.modes = vec![mode::Mode::Issues];
        assert!(matches!(press_last(&mut e, "<space>mr"), Outcome::None));
        assert_eq!(e.pending_menu(), []);
        press(&mut e, "<space>m");
        assert_eq!(e.pending_menu(), [("i".to_string(), "issues")]);
        assert!(matches!(press_last(&mut e, "i"), Outcome::Issues));
    }

    #[test]
    fn space_m_switches_from_the_tree_and_a_preview_but_space_types_while_inserting() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
        std::fs::write(dir.path().join("b.txt"), "x\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.browse();
        press(&mut e, "<space>");
        assert_eq!(
            e.pending_menu(),
            [
                ("j".to_string(), "revisions"),
                ("n".to_string(), "notes"),
                ("O".to_string(), "reveal in Finder"),
                ("m".to_string(), "mode")
            ]
        );
        let out = press_last(&mut e, "mr");
        assert!(matches!(out, Outcome::Review(p, 0, _) if p.is_empty()));
        e.open("a.md", 1).unwrap();
        e.in_sidebar = false;
        press(&mut e, "<space>p");
        assert!(e.previewing());
        assert!(matches!(press_last(&mut e, "<space>mi"), Outcome::Issues));
        assert!(e.previewing());
        e.open("b.txt", 1).unwrap();
        press(&mut e, "i<space>m<esc>");
        assert_eq!(e.current().unwrap().text.to_string(), " mx\n");
    }

    #[test]
    fn a_preview_has_the_editors_space_menu_less_what_works_on_the_text() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.md", 1).unwrap();
        press(&mut e, "<space>p<space>");
        let keys: Vec<String> = e.pending_menu().into_iter().map(|(k, _)| k).collect();
        assert_eq!(
            keys,
            ["o", "/", "'", "f", "b", "m", "a", "n", "p", "j", "O", "d"]
        );
        press(&mut e, "c");
        assert_eq!(e.current().unwrap().text.to_string(), "# Title\n");
        press(&mut e, "<space>p");
        assert!(!e.previewing());
        press(&mut e, "<space>p<space>f");
        assert!(e.in_sidebar);
    }

    #[test]
    fn space_j_asks_for_the_revisions_from_the_text_the_tree_and_a_preview() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.browse();
        assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
        e.open("a.md", 1).unwrap();
        e.in_sidebar = false;
        assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
        press(&mut e, "<space>p");
        assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
    }

    #[test]
    fn s_shows_its_matches_as_the_pattern_is_typed_and_esc_brings_the_selection_back() {
        let (_dir, mut e) = editor_on("ab ab b\n");
        let sels = |e: &Editor| {
            let b = e.current().unwrap();
            let mut all: Vec<(usize, usize)> = std::iter::once(b.sel)
                .chain(b.extra.iter().copied())
                .map(|s| (s.from(), s.to()))
                .collect();
            all.sort();
            all
        };
        press(&mut e, "%sb");
        assert_eq!(sels(&e), [(1, 1), (4, 4), (6, 6)]);
        press(&mut e, "<lt>");
        // `b<` matches nothing yet, so the whole file shows selected again.
        assert_eq!(sels(&e), [(0, 7)]);
        press(&mut e, "<bs><esc>");
        assert_eq!(sels(&e), [(0, 7)]);
        press(&mut e, "sab<ret>");
        assert_eq!(sels(&e), [(0, 1), (3, 4)]);
    }

    fn press_last(e: &mut Editor, keys: &str) -> Outcome {
        let mut out = Outcome::None;
        for key in crate::edit::spec::keys(keys) {
            out = e.key(key);
        }
        out
    }

    #[test]
    fn alt_enter_opens_behind_the_list_and_space_quote_brings_the_list_back_as_left() {
        let (dir, mut e) = editor_on("one\n");
        for f in ["b.txt", "c.txt"] {
            std::fs::write(dir.path().join(f), "x\n").unwrap();
        }
        e.set_files(crate::tui::walk::list(dir.path()));
        let name = |e: &Editor| e.current().map(|b| b.name.clone()).unwrap();
        press(&mut e, "<space>otxt<down><A-ret>");
        let picked = name(&e);
        assert!(e.finder.is_some() && picked != "a.txt");
        press(&mut e, "<esc>");
        e.open("a.txt", 0).unwrap();
        press(&mut e, "<space>'");
        assert!(e.finder.is_some());
        press(&mut e, "<ret>");
        assert_eq!((name(&e), e.finder.is_none()), (picked, true));
    }

    #[test]
    fn a_file_picked_that_is_gone_says_so_and_a_paste_narrows_the_list() {
        let (dir, mut e) = editor_on("one\n");
        for f in ["b.txt", "c.txt"] {
            std::fs::write(dir.path().join(f), "x\n").unwrap();
        }
        e.set_files(crate::tui::walk::list(dir.path()));
        press(&mut e, "<space>o");
        e.paste("c.txt");
        std::fs::remove_file(dir.path().join("c.txt")).unwrap();
        press(&mut e, "<ret>");
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("a.txt"));
        assert!(
            e.notice
                .as_deref()
                .unwrap()
                .starts_with("couldn't open c.txt: ")
        );
    }

    #[test]
    fn space_f_moves_to_the_file_tree_where_folders_open_and_enter_opens_a_file() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir(dir.path().join("b")).unwrap();
        std::fs::write(dir.path().join("b/c.txt"), "see\n").unwrap();
        e.set_files(crate::tui::walk::list(dir.path()));
        e.sidebar.reveal("a.txt");
        press(&mut e, "<space>fk");
        assert_eq!(e.sidebar.selected(), Some("b"));
        press(&mut e, "lj");
        assert_eq!(e.sidebar.selected(), Some("b/c.txt"));
        // Keys that edit text do nothing here.
        press(&mut e, "d");
        press(&mut e, "<ret>");
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/c.txt"));
        assert_eq!(e.open[0].buf.text.to_string(), "one\n");
        press(&mut e, "d");
        assert_eq!(e.open[1].buf.text.to_string(), "ee\n");
        press(&mut e, "<space>f<esc>");
        assert_eq!(e.sidebar.selected(), Some("b/c.txt"));
    }

    #[test]
    fn e_opens_a_new_file_that_w_creates_and_close_leaves_the_list_of_files() {
        let (dir, mut e) = editor_on("one\n");
        e.set_files(crate::tui::walk::list(dir.path()));
        let new = dir.path().join("b/new.txt");
        e.run_command(&format!("e {}", new.display()));
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/new.txt"));
        e.open[1].buf.insert(0, "hi\n");
        assert!(matches!(e.run_command("close"), Outcome::None));
        assert_eq!(e.open.len(), 2);
        e.run_command("wa");
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "hi\n");
        assert!(e.sidebar.files().any(|p| p == "b/new.txt"));
        e.run_command("c");
        e.run_command("c");
        assert!(e.open.is_empty());
        assert!(e.in_sidebar && e.finder.is_none());
    }

    #[test]
    fn wc_saves_and_closes_and_close_bang_drops_edits() {
        let (dir, mut e) = editor_on("one\n");
        let path = dir.path().join("a.txt");
        e.open[0].buf.insert(0, "zero\n");
        e.run_command("wc");
        assert!(e.open.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "zero\none\n");

        e.run_command(&format!("e {}", path.display()));
        e.open[0].buf.insert(0, "dropped\n");
        e.run_command("c!");
        assert!(e.open.is_empty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "zero\none\n");
    }

    #[test]
    fn with_no_file_open_keys_stay_in_the_sidebar_where_n_makes_a_file_in_its_folder() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir(dir.path().join("b")).unwrap();
        std::fs::write(dir.path().join("b/c.txt"), "see\n").unwrap();
        e.set_files(crate::tui::walk::list(dir.path()));
        e.run_command("close");
        press(&mut e, "<esc>");
        assert!(e.in_sidebar);
        e.sidebar.reveal("b/c.txt");
        press(&mut e, "n");
        assert_eq!(e.prompt().map(|(line, _)| line), Some("new: b/".into()));
        press(&mut e, "new/d.txt<ret>");
        let made = dir.path().join("b/new/d.txt");
        assert_eq!(std::fs::read_to_string(&made).unwrap(), "");
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/new/d.txt"));
        assert!(!e.in_sidebar);
        assert!(e.sidebar.files().any(|p| p == "b/new/d.txt"));
        // An existing file opens as it is.
        press(&mut e, "<space>f");
        e.sidebar.reveal("a.txt");
        press(&mut e, "na.txt<ret>");
        assert_eq!(
            e.current().map(|b| b.text.to_string()),
            Some("one\n".into())
        );
    }

    #[test]
    fn a_path_cut_back_from_the_sidebars_folder_makes_the_file_higher_up() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::create_dir_all(dir.path().join("src/sub")).unwrap();
        std::fs::write(dir.path().join("src/sub/c.txt"), "").unwrap();
        e.set_files(crate::tui::walk::list(dir.path()));
        press(&mut e, "<space>f");
        e.sidebar.reveal("src/sub/c.txt");
        press(&mut e, "n<bs><bs><bs><bs>x.txt<ret>");
        assert!(dir.path().join("src/x.txt").is_file());
        press(&mut e, "<space>f");
        e.sidebar.reveal("src/sub/c.txt");
        press(
            &mut e,
            &format!("n{}y.txt<ret>", "<bs>".repeat("src/sub/".len())),
        );
        assert!(dir.path().join("y.txt").is_file());
        assert_eq!(e.current().map(|b| b.name.as_str()), Some("y.txt"));
    }

    #[test]
    fn w_with_a_path_saves_there_and_edits_that_file_after() {
        let (dir, mut e) = editor_on("one\n");
        e.open[0].buf.insert(0, "x");
        let out = std::env::temp_dir().join(format!("lgtm-save-as-{}", std::process::id()));
        e.run_command(&format!("w {}", out.display()));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "xone\n");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "one\n"
        );
        assert_eq!(e.open[0].buf.name, out.to_string_lossy());
        std::fs::remove_file(out).unwrap();
    }

    #[test]
    fn the_gutter_has_no_base_for_ignored_files_or_files_outside() {
        let (dir, mut e) = editor_on("one\n");
        std::fs::write(dir.path().join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(dir.path().join("b.log"), "").unwrap();
        e.open("b.log", 1).unwrap();
        e.open("/etc/hostname", 1).unwrap();
        // Not until the files are listed.
        assert!(e.take_base_requests().is_empty());
        e.set_files(crate::tui::walk::list(dir.path()));
        e.bases_stale();
        assert_eq!(e.take_base_requests(), ["a.txt"]);
    }

    #[test]
    fn a_terminal_paste_types_into_insert_mode_the_command_line_or_after_the_selection() {
        let (_dir, mut e) = editor_on("ab\n");
        press(&mut e, "i");
        e.paste("x\r\ny");
        press(&mut e, "<esc>");
        assert_eq!(e.open[0].buf.text.to_string(), "x\nyab\n");
        e.open[0].buf.sel = Sel::point(0);
        e.paste("Z");
        assert_eq!(e.open[0].buf.text.to_string(), "xZ\nyab\n");
        press(&mut e, ":");
        e.paste("w\n");
        assert_eq!(e.prompt.as_ref().map(|p| p.input.text()), Some("w "));
    }

    #[test]
    fn g_n_and_g_p_step_through_the_open_files_and_wrap_around() {
        let (dir, mut e) = editor_on("a\n");
        for name in ["b.txt", "c.txt"] {
            std::fs::write(dir.path().join(name), "x\n").unwrap();
            e.open(name, 1).unwrap();
        }
        let name = |e: &Editor| e.current().map(|b| b.name.clone()).unwrap();
        press(&mut e, "gn");
        assert_eq!(name(&e), "a.txt");
        press(&mut e, "gn");
        assert_eq!(name(&e), "b.txt");
        press(&mut e, "gp");
        press(&mut e, "gp");
        assert_eq!(name(&e), "c.txt");
    }

    #[test]
    fn space_p_shows_a_markdown_file_rendered_and_back_at_the_line_it_scrolled_to() {
        let dir = tempfile::tempdir().unwrap();
        let md: String = (0..40).map(|i| format!("para {i}\n\n")).collect();
        std::fs::write(dir.path().join("a.md"), md).unwrap();
        std::fs::write(dir.path().join("b.txt"), "x\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.open("b.txt", 1).unwrap();
        press(&mut e, " p");
        assert!(!e.previewing());
        assert_eq!(e.notice.as_deref(), Some("not markdown"));
        e.open("a.md", 1).unwrap();
        press(&mut e, " p");
        assert!(e.previewing());
        let area = ratatui::layout::Rect::new(0, 0, 60, 10);
        let mut screen = ratatui::buffer::Buffer::empty(area);
        e.files = false;
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        // Typing doesn't reach the text.
        press(&mut e, "ixjjjj");
        assert!(!e.open[1].buf.dirty());
        press(&mut e, " p");
        assert!(!e.previewing());
        let b = e.current().unwrap();
        assert_eq!(b.line_of(b.sel.head), 4);
    }

    #[test]
    fn space_a_over_a_preview_sends_the_source_lines_of_the_selected_text() {
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Title\n\nfirst\nsecond\nthird\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.files = false;
        e.open("a.md", 1).unwrap();
        press(&mut e, "<space>p");
        let area = ratatui::layout::Rect::new(0, 0, 60, 10);
        let mut screen = ratatui::buffer::Buffer::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        assert!(matches!(press_last(&mut e, "<space>a"), Outcome::None));
        let at = |word: &str| {
            (0..area.height)
                .find_map(|y| {
                    let row: String = (0..area.width).map(|x| screen[(x, y)].symbol()).collect();
                    row.find(word).map(|x| (x as u16, y))
                })
                .unwrap()
        };
        let (x, y) = at("first second third");
        let mouse = |e: &mut Editor, kind, column| {
            e.mouse(MouseEvent {
                kind,
                column,
                row: y,
                modifiers: KeyModifiers::NONE,
            })
        };
        mouse(&mut e, MouseEventKind::Down(MouseButton::Left), x);
        mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), x + 3);
        mouse(&mut e, MouseEventKind::Up(MouseButton::Left), x + 3);
        let out = press_last(&mut e, "<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "a.md:3"));
        // "second third", within the one rendered line.
        mouse(&mut e, MouseEventKind::Down(MouseButton::Left), x + 6);
        mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), x + 17);
        let out = press_last(&mut e, "<space>a");
        assert!(matches!(out, Outcome::Mention(t) if t == "a.md:4-5"));
    }
}
