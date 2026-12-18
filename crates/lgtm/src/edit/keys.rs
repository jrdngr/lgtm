//! Modes, and turning keys into commands on a buffer through the key table.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::buffer::{Buffer, Sel};
use super::comment;
use super::fold::Fold;
use super::goto;
use super::indent;
use super::keymap::{self, Align, Cmd, Found, Pick, Target};
use super::markdown;
use super::motion;
use super::objects;
use super::ops::{self, Register};
use super::repeat::{Entry, LastInsert};
use super::search;
use super::surround;

/// The biggest count a command takes.
const MAX_COUNT: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Select,
}

/// What a key asks of the screen around the buffer.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Open the `:` command line.
    Command,
    /// Open the search line.
    Search,
    /// Put this on the system clipboard.
    Copy(String),
    /// Something the buffer couldn't do, to show.
    Notice(String),
    /// Open or close folds at the cursor's line.
    Fold(Fold),
    /// Open a list to pick from.
    Pick(Pick),
    /// Show the markdown rendered, or its text again.
    Preview,
    /// Open the revisions drawer.
    Revisions,
    /// Show the file in Finder.
    Reveal,
    /// Show the next open file, or the one before.
    CycleFile {
        forward: bool,
    },
    /// Switch to another screen.
    Mode(lgtm_tui_kit::mode::Mode),
    /// Send where the selection is to an agent.
    SendToAgent,
    /// Show the notes, or hide them.
    Notes,
    /// Copy the whole note.
    CopyNote,
    /// Send the whole note to an agent.
    SendNote,
    /// Move to the file tree.
    Sidebar,
    /// Show or hide the file tree.
    ToggleSidebar,
    /// Wrap long lines, or not.
    ToggleWrap,
    /// Show indent guides, or not.
    ToggleGuides,
    /// Open the file in a pane to the right, or below.
    Split {
        right: bool,
    },
    /// Move the divider beside the file tree a step right, or left.
    Divider {
        right: bool,
    },
    /// Ask the language server.
    Code(keymap::Code),
    /// Open the line for a pattern to select the matches of, or split on.
    SelectMatches {
        split: bool,
    },
    /// Scroll the view `rows` screen rows, down when positive. The cursor moved as far when
    /// `moved`; else it moves only to stay in view.
    Scroll {
        rows: isize,
        moved: bool,
    },
    /// Put the cursor's line or column at a place in the view.
    Align(Align),
    /// Go back or forward this many jumps in the jumplist.
    JumpBack(usize),
    JumpForward(usize),
    /// Save the selection to the jumplist.
    SaveJump,
}

/// The screen around the buffer: its size, for keys that move by it, and the closed folds,
/// which `j` and `k` step over.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub height: usize,
    pub hidden: &'a [(usize, usize)],
    /// The columns lines wrap at, when they wrap; `j` and `k` then move by screen rows.
    pub wrap: Option<usize>,
}

/// A command waiting for the char typed after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Await {
    Find {
        forward: bool,
        till: bool,
    },
    Replace,
    SurroundAdd,
    SurroundDelete,
    /// `mr`: the pair to replace, once typed.
    SurroundReplace(Option<char>),
    /// `mi` or `ma`: whether it's around.
    Object(bool),
}

#[derive(Default)]
pub struct Keys {
    pub mode: Mode,
    /// The keys of a binding typed so far.
    pending: Vec<String>,
    awaiting: Option<Await>,
    /// Whether insert mode started with an append, so leaving it steps back a char.
    pub(super) append: bool,
    /// What's typed since a command started insert mode, and the last whole insert, for `.`.
    pub(super) recording: Option<LastInsert>,
    pub(super) last_insert: Option<LastInsert>,
    pub(super) register: Register,
    /// What each selection yanked, while a command runs at each.
    pub(super) yanks: Vec<Register>,
    /// Which selection a command runs at, first in the text first, and how many there are.
    pub(super) index: usize,
    pub(super) cursors: usize,
    /// What `n` and `N` look for.
    pub search: Option<String>,
    /// Selections `Alt-o` grew from, for `Alt-i` to go back through.
    pub(super) grown: Vec<Sel>,
    /// The selections `x` just made, so that a second `x` on an empty line takes the next.
    lined: Vec<Sel>,
    /// Whether commands that change the text do nothing.
    read_only: bool,
    /// The count typed before a command, like the 3 in `3j`.
    count: Option<usize>,
    /// How many times a command waiting for a char runs once it comes, or the count a
    /// command takes once.
    pub(super) times: usize,
    /// The sticky prefix the keys typed go after, like `Z`, until Esc.
    sticky: Option<String>,
    /// The last command run, until the screen takes it.
    ran: Option<Cmd>,
}

impl Keys {
    /// Keys in select mode that only move and select, for text that can't change.
    pub fn read_only_select() -> Self {
        Self {
            mode: Mode::Select,
            read_only: true,
            ..Self::default()
        }
    }

    /// The keys typed toward a binding, like `g` or `space`, after a sticky prefix.
    pub fn pending(&self) -> String {
        let mut keys = self.pending.join(" ");
        if let Some(sticky) = &self.sticky {
            keys = format!("{sticky} {keys}").trim_end().to_string();
        }
        keys
    }

    /// Takes the last command run.
    pub fn take_ran(&mut self) -> Option<Cmd> {
        self.ran.take()
    }

    /// Drops the keys typed toward a binding.
    pub fn cancel(&mut self) {
        self.pending.clear();
        self.count = None;
    }

    /// Whether a key is still to come: part of a binding, or a command's char.
    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
            || self.awaiting.is_some()
            || self.count.is_some()
            || self.sticky.is_some()
    }

    /// Takes a digit toward a count. A count can't start with 0.
    fn count_digit(&mut self, key: &KeyEvent) -> bool {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let digit = match key.code {
            KeyCode::Char(c) if plain && self.pending.is_empty() => c.to_digit(10),
            _ => None,
        };
        match digit {
            Some(0) if self.count.is_none() => false,
            Some(d) => {
                let n = self.count.unwrap_or(0).saturating_mul(10) + d as usize;
                self.count = Some(n.min(MAX_COUNT));
                true
            }
            None => false,
        }
    }

    pub fn press(&mut self, b: &mut Buffer, key: KeyEvent, view: View) -> Action {
        if self.mode == Mode::Insert {
            if let Some(back) = keymap::undo_key(&key) {
                self.step_inserting(b, back);
                return Action::None;
            }
            b.edit_starts();
            self.recorded(Entry::Key(key));
            let action = self.each(b, false, |k, b| {
                k.insert_key(b, key);
                Action::None
            });
            if self.mode != Mode::Insert {
                self.stop_recording();
            }
            return action;
        }
        if let Some(wait) = self.awaiting.take() {
            return match key.code {
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.each(b, false, |k, b| k.finish(b, wait, c))
                }
                _ => Action::None,
            };
        }
        if self.count_digit(&key) {
            return Action::None;
        }
        let Some(name) = keymap::name(&key) else {
            self.count = None;
            return Action::None;
        };
        if name == "esc" && self.pending.is_empty() {
            self.sticky = None;
        }
        self.pending.push(name);
        let seq = self.pending();
        match keymap::find(&seq, self.mode == Mode::Select) {
            Found::Partial => {
                if keymap::is_sticky(&seq) {
                    self.sticky = Some(seq);
                    self.pending.clear();
                }
                Action::None
            }
            Found::None => {
                self.pending.clear();
                self.count = None;
                Action::None
            }
            Found::Run(cmd) => {
                self.pending.clear();
                self.ran = Some(cmd);
                let count = self.count.take();
                self.command(b, cmd, view, count)
            }
        }
    }

    /// Runs `cmd` from the key table, at each selection when it's one that does. One that
    /// starts insert mode starts recording what's typed.
    pub(super) fn command(
        &mut self,
        b: &mut Buffer,
        cmd: Cmd,
        view: View,
        count: Option<usize>,
    ) -> Action {
        let version = b.version;
        let was = self.mode;
        let action = if cmd.each() {
            // Each selection runs it in the mode it started in.
            self.each(b, cmd.by_line(), |k, b| {
                k.mode = was;
                k.run_counted(b, cmd, view, count)
            })
        } else {
            self.run_counted(b, cmd, view, count)
        };
        if self.mode == Mode::Insert && was != Mode::Insert {
            self.record(cmd);
        }
        if self.mode != Mode::Insert
            && b.version != version
            && !matches!(cmd, Cmd::Undo | Cmd::Redo)
        {
            renumber(b);
        }
        if !matches!(cmd, Cmd::Down | Cmd::Up | Cmd::HalfDown | Cmd::HalfUp) {
            b.column = None;
        }
        action
    }

    /// Makes `f`'s markdown edit at the cursor, as one undo step, in a markdown file.
    pub(super) fn markdown(
        &mut self,
        b: &mut Buffer,
        f: fn(&str, usize) -> Option<markdown::Edit>,
    ) -> bool {
        if !markdown::is_markdown(&b.name) {
            return false;
        }
        let Some(edit) = f(&b.text.to_string(), b.sel.head) else {
            return false;
        };
        if self.mode != Mode::Insert {
            self.edit(b);
        }
        apply(b, &edit);
        true
    }

    fn select(&self) -> bool {
        self.mode == Mode::Select
    }

    /// Takes a motion's selection, or in select mode moves only its head.
    fn take(&self, b: &mut Buffer, (anchor, head): (usize, usize)) {
        b.sel = if self.select() {
            Sel::new(b.sel.anchor, head)
        } else {
            Sel::new(anchor, head)
        };
    }

    /// Moves the cursor to `to`, the selection following it in select mode.
    fn go(&self, b: &mut Buffer, to: usize) {
        self.take(b, (to, to));
    }

    fn vertical(&self, b: &mut Buffer, by: isize, view: &View) {
        let (to, column) = match view.wrap {
            Some(width) => {
                motion::vertical_wrapped(b, b.sel.head, by, b.column, view.hidden, width)
            }
            None => motion::vertical_folded(b, b.sel.head, by, b.column, view.hidden),
        };
        b.column = Some(column);
        self.go(b, to);
    }

    /// Starts an edit: one undo step, after which select mode ends.
    fn edit(&mut self, b: &mut Buffer) {
        b.checkpoint();
        if self.select() {
            self.mode = Mode::Normal;
        }
    }

    /// Runs `cmd` as many times as the count says: to that line for `gg`, and as one undo
    /// step when it edits.
    fn run_counted(
        &mut self,
        b: &mut Buffer,
        cmd: Cmd,
        view: View,
        count: Option<usize>,
    ) -> Action {
        self.times = count.unwrap_or(1);
        match (cmd, count) {
            (Cmd::FileStart, Some(n)) => {
                let line = (n - 1).min(b.last_line());
                self.go(b, b.line_start(line));
                Action::None
            }
            (_, Some(n)) if cmd.repeats() => {
                let mark = b.undo_len();
                let mut action = Action::None;
                for _ in 0..n {
                    action = self.run(b, cmd, view);
                    if action != Action::None {
                        break;
                    }
                }
                if cmd.edits() && !matches!(cmd, Cmd::Undo | Cmd::Redo) {
                    b.merge_undo(mark);
                }
                action
            }
            _ => self.run(b, cmd, view),
        }
    }

    fn run(&mut self, b: &mut Buffer, cmd: Cmd, view: View) -> Action {
        if self.read_only && (cmd.edits() || cmd.multi()) {
            return Action::None;
        }
        if cmd != Cmd::SelectLine {
            self.lined.clear();
        }
        let half = (view.height / 2).max(1) as isize;
        let page = view.height.max(1) as isize;
        let head = b.sel.head;
        match cmd {
            Cmd::Left => self.go(b, motion::left(b, head)),
            Cmd::Right => self.go(b, motion::right(b, head)),
            Cmd::Down => self.vertical(b, 1, &view),
            Cmd::Up => self.vertical(b, -1, &view),
            Cmd::HalfDown | Cmd::HalfUp => {
                let rows = if cmd == Cmd::HalfDown { half } else { -half };
                self.vertical(b, rows, &view);
                return Action::Scroll { rows, moved: true };
            }
            Cmd::PageDown | Cmd::PageUp => {
                let rows = if cmd == Cmd::PageDown { page } else { -page };
                return Action::Scroll { rows, moved: false };
            }
            Cmd::ScrollDown | Cmd::ScrollUp => {
                let rows = self.times as isize;
                let rows = if cmd == Cmd::ScrollDown { rows } else { -rows };
                return Action::Scroll { rows, moved: false };
            }
            Cmd::Align(align) => return Action::Align(align),
            Cmd::JumpBack => return Action::JumpBack(self.times),
            Cmd::JumpForward => return Action::JumpForward(self.times),
            Cmd::SaveSelection => return Action::SaveJump,
            Cmd::NextWord(big) => self.take(b, motion::next_word_start(b, head, big)),
            Cmd::WordEnd(big) => self.take(b, motion::next_word_end(b, head, big)),
            Cmd::PrevWord(big) => self.take(b, motion::prev_word_start(b, head, big)),
            Cmd::Find { forward, till } => self.awaiting = Some(Await::Find { forward, till }),
            Cmd::FileStart => self.go(b, 0),
            Cmd::FileEnd => self.go(b, b.line_start(b.last_line())),
            Cmd::LineStart => self.go(b, b.line_start(b.line_of(head))),
            Cmd::LineEnd => self.go(b, motion::line_max(b, b.line_of(head))),
            Cmd::LineText => self.go(b, motion::first_non_blank(b, b.line_of(head))),
            Cmd::SelectLine => {
                let line = b.line_of(head);
                let empty = b.line_start(line) == b.line_end(line);
                if !(empty && b.sel.from() == b.sel.to() && !self.lined.contains(&b.sel)) {
                    let (from, to) = motion::line_select(b, b.sel.from(), b.sel.to());
                    b.sel = Sel::new(from, to);
                }
                self.lined.push(b.sel);
            }
            Cmd::ToggleSelect => {
                self.mode = if self.select() {
                    Mode::Normal
                } else {
                    Mode::Select
                };
            }
            Cmd::Collapse => b.sel = Sel::point(head),
            Cmd::SelectAll => {
                b.extra.clear();
                b.sel = Sel::new(0, b.last_char());
            }
            Cmd::CopyLine { below } => self.copy_line(b, below),
            Cmd::KeepPrimary => b.extra.clear(),
            Cmd::RemovePrimary => self.remove_primary(b),
            Cmd::Rotate { forward } => self.rotate(b, forward),
            Cmd::SelectMatches { split } => return Action::SelectMatches { split },
            Cmd::SplitLines => self.split_lines(b),
            Cmd::Insert => self.enter_insert(b, Sel::new(b.sel.to(), b.sel.from()), false),
            Cmd::Append => {
                let gap = (b.sel.to() + 1).min(b.len());
                self.enter_insert(b, Sel::new(b.sel.from(), gap), true);
            }
            Cmd::InsertLineStart => self.insert_at_line(b, false),
            Cmd::AppendLineEnd => self.insert_at_line(b, true),
            Cmd::OpenBelow => self.open_line(b, true),
            Cmd::OpenAbove => self.open_line(b, false),
            Cmd::Delete if b.len() > 0 => {
                self.keep(ops::yank(b));
                self.edit(b);
                ops::delete(b);
            }
            Cmd::Change => {
                if b.len() > 0 {
                    self.keep(ops::yank(b));
                }
                b.checkpoint();
                let at = if b.len() > 0 { ops::change(b) } else { 0 };
                b.sel = Sel::point(at);
                self.start_insert(false);
            }
            Cmd::Yank if b.len() > 0 => {
                self.keep(ops::yank(b));
                if self.select() {
                    self.mode = Mode::Normal;
                }
                // Yanks go on the system clipboard too.
                return Action::Copy(self.register.text.clone());
            }
            Cmd::PasteAfter | Cmd::PasteBefore => {
                let r = self.part();
                self.edit(b);
                ops::paste(b, &r, cmd == Cmd::PasteAfter);
                b.drop_empty_checkpoint();
            }
            Cmd::Replace => self.awaiting = Some(Await::Replace),
            Cmd::Indent | Cmd::Outdent => {
                self.edit(b);
                ops::indent(b, cmd == Cmd::Indent);
                b.drop_empty_checkpoint();
            }
            Cmd::Join => {
                self.edit(b);
                ops::join(b);
                b.drop_empty_checkpoint();
            }
            Cmd::ToggleCase if b.len() > 0 => {
                self.edit(b);
                ops::toggle_case(b);
            }
            Cmd::Object(around) => self.awaiting = Some(Await::Object(around)),
            Cmd::Grow => match objects::grow(b) {
                Some((from, to)) => {
                    if b.extra.is_empty() {
                        self.grown.push(b.sel);
                    }
                    b.sel = Sel::new(from, to);
                }
                None => return Action::Notice("no syntax node around the selection".into()),
            },
            Cmd::Shrink => {
                let inside = |s: &Sel| s.from() >= b.sel.from() && s.to() <= b.sel.to();
                match self.grown.pop().filter(inside) {
                    Some(sel) => b.sel = sel,
                    None => {
                        self.grown.clear();
                        if let Some((from, to)) = objects::shrink(b) {
                            b.sel = Sel::new(from, to);
                        }
                    }
                }
            }
            Cmd::Fold(fold) => return Action::Fold(fold),
            Cmd::MatchBracket => {
                if let Some(to) = surround::matching(b, head) {
                    self.go(b, to);
                }
            }
            Cmd::Goto { to, forward } => self.goto(b, to, forward),
            Cmd::EdgeChange { last } => {
                if let Some((from, to)) = goto::edge_change(b, last) {
                    b.extra.clear();
                    b.sel = Sel::new(from, to);
                }
            }
            Cmd::BlankLine { below } => {
                b.checkpoint();
                ops::blank_line(b, below);
            }
            Cmd::SurroundAdd => self.awaiting = Some(Await::SurroundAdd),
            Cmd::SurroundDelete => self.awaiting = Some(Await::SurroundDelete),
            Cmd::SurroundReplace => self.awaiting = Some(Await::SurroundReplace(None)),
            Cmd::RepeatInsert => return self.repeat_insert(b, view),
            Cmd::Undo => {
                b.undo();
            }
            Cmd::Redo => {
                b.redo();
            }
            Cmd::Search => return Action::Search,
            Cmd::SearchNext => return self.next_match(b, true),
            Cmd::SearchPrev => return self.next_match(b, false),
            Cmd::SearchSelection { words } if b.len() > 0 => {
                self.search = Some(search::selection_pattern(b, words));
            }
            Cmd::Pick(pick) => return Action::Pick(pick),
            Cmd::Preview => return Action::Preview,
            Cmd::Revisions => return Action::Revisions,
            Cmd::Reveal => return Action::Reveal,
            Cmd::Code(code) => return Action::Code(code),
            Cmd::CycleFile { forward } => return Action::CycleFile { forward },
            Cmd::Mode(mode) => return Action::Mode(mode),
            Cmd::SendToAgent => return Action::SendToAgent,
            Cmd::Notes => return Action::Notes,
            Cmd::CopyNote => return Action::CopyNote,
            Cmd::SendNote => return Action::SendNote,
            Cmd::Sidebar => return Action::Sidebar,
            Cmd::ToggleSidebar => return Action::ToggleSidebar,
            Cmd::ToggleWrap => return Action::ToggleWrap,
            Cmd::ToggleGuides => return Action::ToggleGuides,
            Cmd::Split { right } => return Action::Split { right },
            Cmd::Divider { right } => return Action::Divider { right },
            Cmd::Command => return Action::Command,
            Cmd::Escape => self.mode = Mode::Normal,
            Cmd::Smart => {
                self.markdown(b, markdown::smart);
            }
            Cmd::ToggleCheck => {
                self.markdown(b, markdown::toggle_check);
            }
            Cmd::ToggleComment => {
                self.edit(b);
                if !comment::toggle(b) {
                    b.drop_empty_checkpoint();
                    return Action::Notice("no comments in this language".into());
                }
                b.drop_empty_checkpoint();
            }
            Cmd::Delete | Cmd::Yank | Cmd::ToggleCase | Cmd::SearchSelection { .. } => {}
        }
        Action::None
    }

    /// Goes to the count's next or previous `to`. Paragraphs keep where the first step
    /// started, so a count selects that many.
    fn goto(&self, b: &mut Buffer, to: Target, forward: bool) {
        let start = b.sel;
        let (mut first, mut last) = (None, None);
        for _ in 0..self.times {
            let Some(sel) = goto::next(b, to, forward) else {
                break;
            };
            first.get_or_insert(sel.0);
            b.sel = Sel::new(sel.0, sel.1);
            last = Some(sel);
        }
        b.sel = start;
        if let (Some(first), Some((anchor, head))) = (first, last) {
            let anchor = if to == Target::Paragraph {
                first
            } else {
                anchor
            };
            self.take(b, (anchor, head));
        }
    }

    /// Runs a command that waited for `c`.
    fn finish(&mut self, b: &mut Buffer, wait: Await, c: char) -> Action {
        match wait {
            Await::Find { forward, till } => {
                let mut to = Some(b.sel.head);
                for _ in 0..self.times {
                    to = to.and_then(|at| motion::find_char(b, at, c, forward, till));
                }
                if let Some(to) = to {
                    self.take(b, (b.sel.head, to));
                }
            }
            Await::Replace if b.len() > 0 => {
                self.edit(b);
                ops::replace(b, c);
            }
            Await::Replace => {}
            Await::SurroundAdd if b.len() > 0 => {
                self.edit(b);
                ops::surround_add(b, c);
            }
            Await::SurroundAdd => {}
            Await::SurroundDelete => {
                self.edit(b);
                if !ops::surround_delete(b, c, self.times) {
                    b.drop_empty_checkpoint();
                    return Action::Notice(format!("no {c} around the selection"));
                }
            }
            Await::Object(around) => match objects::object(b, c, around, self.times) {
                Some((from, to)) => self.take(b, (from, to)),
                None => return Action::Notice(format!("no {c} object here")),
            },
            Await::SurroundReplace(None) => self.awaiting = Some(Await::SurroundReplace(Some(c))),
            Await::SurroundReplace(Some(from)) => {
                self.edit(b);
                if !ops::surround_replace(b, from, c, self.times) {
                    b.drop_empty_checkpoint();
                    return Action::Notice(format!("no {from} around the selection"));
                }
            }
        }
        Action::None
    }

    /// What `y` yanked last.
    pub fn yanked(&self) -> &str {
        &self.register.text
    }

    /// Makes `r` what `p` pastes, for a yank made outside these keys.
    pub fn set_register(&mut self, r: Register) {
        self.register = r;
    }

    /// Searches for `pattern` from the cursor, and keeps it for `n` and `N`.
    pub fn search_for(&mut self, b: &mut Buffer, pattern: &str) -> Action {
        self.search = Some(pattern.to_string());
        self.find(b, pattern, true, false)
    }

    /// Selects the next match of `pattern` from the cursor, as a search being typed shows
    /// it, without keeping it for `n` and `N`.
    pub fn preview_search(&mut self, b: &mut Buffer, pattern: &str) {
        let _ = self.find(b, pattern, true, false);
    }

    fn next_match(&mut self, b: &mut Buffer, forward: bool) -> Action {
        let Some(pattern) = self.search.clone() else {
            return Action::None;
        };
        self.find(b, &pattern, forward, true)
    }

    /// Selects the next or previous match of `pattern`, and with `wraps` says so when it was
    /// found around the end of the file.
    fn find(&mut self, b: &mut Buffer, pattern: &str, forward: bool, wraps: bool) -> Action {
        let re = match search::regex(b, pattern) {
            Ok(re) => re,
            Err(_) => return Action::Notice(format!("not a pattern: {pattern}")),
        };
        let Some(found) = search::find(b, &re, (b.sel.from(), b.sel.to()), forward) else {
            return Action::Notice(format!("no match for {pattern}"));
        };
        if self.select() {
            // Select mode adds each match as a selection of its own.
            b.extra.push(b.sel);
            b.sel = Sel::new(found.from, found.to - 1);
            self.tidy(b);
        } else {
            b.extra.clear();
            self.take(b, (found.from, found.to - 1));
        }
        if wraps && found.wrapped {
            return Action::Notice("wrapped around document".into());
        }
        Action::None
    }

    /// Pastes `text`, from the system clipboard, after the selection.
    /// Puts `text` in: at the cursor while inserting, else after the selection.
    pub fn put_text(&mut self, b: &mut Buffer, text: &str) {
        if self.mode == Mode::Insert {
            b.edit_starts();
            self.each(b, false, |_, b| {
                let at = b.sel.head;
                let text = indent::pasted(b, at, text);
                let held = super::insert::hold(b);
                b.insert(at, &text);
                b.sel = Sel::point(at + text.chars().count());
                held.release(b, true);
                Action::None
            });
        } else if text.ends_with('\n') {
            self.paste_text(b, text);
        } else {
            let at = (b.sel.to() + 1).min(b.len());
            self.paste_text(b, &indent::pasted(b, at, text));
        }
    }

    pub fn paste_text(&mut self, b: &mut Buffer, text: &str) {
        let r = Register {
            text: text.to_string(),
            lines: text.ends_with('\n'),
            parts: vec![],
        };
        self.each(b, false, |k, b| {
            k.edit(b);
            ops::paste(b, &r, true);
            b.drop_empty_checkpoint();
            Action::None
        });
    }
}

/// Makes a markdown edit's changes and puts the cursor where it says.
pub(super) fn apply(b: &mut Buffer, edit: &markdown::Edit) {
    for c in edit.changes.iter().rev() {
        b.remove(c.from, c.to);
        b.insert(c.from, &c.text);
    }
    b.sel = Sel::point(edit.cursor.min(b.len()));
}

/// Fixes the numbers of the ordered list at the cursor, in a markdown file.
pub(super) fn renumber(b: &mut Buffer) {
    if !markdown::is_markdown(&b.name) {
        return;
    }
    if let Some(edit) = markdown::renumber(&b.text.to_string(), b.sel.head) {
        let sel = b.sel;
        apply(b, &edit);
        b.sel = sel;
        b.clamp();
    }
}
