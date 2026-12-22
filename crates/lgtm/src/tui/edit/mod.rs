//! The editor screen: open buffers, the one in view, and what its parts share.

mod actions;
mod click;
mod cmdline;
mod code;
mod command;
mod complete;
mod derived;
pub(crate) mod draw;
mod feed;
mod find;
mod finder;
mod guides;
pub mod help;
mod jumps;
mod keys;
mod labels;
mod peek;
mod popup;
mod problems;
mod prompt;
mod rename;
mod rendered;
mod reveal;
mod save;
mod scratch;
mod scroll;
mod search;
mod session;
mod sidebar;
mod signature;
mod split;
mod symbols;
#[cfg(test)]
mod tests;
mod tree_edits;

use scroll::Place;
pub use split::FLAG as SPLIT_FLAG;

use std::path::{Path, PathBuf};

use lgtm_tui_kit::markdown as preview;
use lgtm_tui_kit::mode;

use crate::edit::buffer::{Buffer, Sel};
use crate::edit::fold::Folds;
use crate::edit::keys::{Keys, Mode};
use crate::edit::motion;
use crate::tui::files::FileTree;
use crate::tui::help::Group;
use crate::tui::resolve::{self, Resolver};
use crate::tui::width;
use derived::Derived;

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
    derived: Derived,
    folds: Folds,
    /// Whether the base was asked for.
    base_asked: bool,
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
            derived: Derived::default(),
            folds: Folds::default(),
            base_asked: false,
            conflict: false,
            resolve: None,
            resolve_asked: false,
            preview: None,
        }
    }

    /// Takes that its file moved to `name` under `root`.
    fn moved(&mut self, root: &Path, name: String) {
        self.buf.path = root.join(&name);
        self.buf.name = name;
        self.real = std::fs::canonicalize(&self.buf.path).unwrap_or(self.buf.path.clone());
        self.derived = Derived::default();
    }

    /// Brings what's worked out from the text up to it.
    fn derive(&mut self) {
        self.derived.update(&self.buf, &mut self.folds);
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

    /// Opens the file `name`, a path in the workspace, at `line`, from 1, or goes to it when
    /// it's open already, with the keys on its text. Line 0 leaves an open file's cursor where
    /// it was.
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
        self.in_sidebar = false;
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
        } else if self.in_sidebar {
            [help::tree_group()]
                .into_iter()
                .chain(help::groups())
                .collect()
        } else {
            help::groups()
        }
    }
}
