//! Language servers in the editor: kept in step with the open buffers, asked about the
//! cursor, and their answers shown.

use std::path::Path;

use lgtm_lsp::{At, Event, Goto, Lsp, Severity, pos};
use ratatui::style::Color;

use super::complete::{Asked, Late, Menu};
use super::finder::{self, Finder};
use super::{Editor, Open};
use crate::edit::buffer::{Buffer, Sel};
use crate::edit::keymap::{Align, Code};
use crate::edit::keys::Mode;
use crate::tui::flow::Piece;
use crate::tui::spinner;
use crate::tui::theme::{self, ACCENT, AMBER, MUTED, PANEL, RED};

/// The servers, and what's been asked of them and not yet answered.
pub struct Servers {
    pub lsp: Lsp,
    hover: Option<u64>,
    goto: Option<u64>,
    pub(super) complete: Option<u64>,
    /// Where completions were last asked for.
    pub(super) asked: Option<Asked>,
    pub(super) actions: Option<u64>,
    pub(super) resolve: Option<u64>,
    /// Filling in completions, and which item each is.
    pub(super) resolve_item: Vec<(u64, usize)>,
    /// Filling in a completion already put in.
    pub(super) late: Option<Late>,
    pub(super) signature: Option<u64>,
    /// Edits a rename or formatting asked for.
    pub(super) edits: Option<super::rename::Edits>,
    pub(super) symbols: Option<u64>,
    /// When the editor started, for the busy spinner.
    born: std::time::Instant,
}

impl Servers {
    pub fn new(root: &Path) -> (Self, Option<String>) {
        let (config, failed) = lgtm_lsp::Config::load();
        let shell = std::env::var("SHELL").unwrap_or_default();
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let servers = Self {
            lsp: Lsp::new(config, &root, &shell),
            hover: None,
            goto: None,
            complete: None,
            asked: None,
            actions: None,
            resolve: None,
            resolve_item: vec![],
            late: None,
            signature: None,
            edits: None,
            symbols: None,
            born: std::time::Instant::now(),
        };
        (servers, failed)
    }
}

/// A hover's text, over the code at `at`.
pub struct Hover {
    pub text: String,
    pub at: usize,
    /// The first line shown, when it's taller than its box.
    pub top: usize,
}

/// A problem's color.
pub fn color(s: Severity) -> Color {
    match s {
        Severity::Error => RED,
        Severity::Warning => AMBER,
        Severity::Info | Severity::Hint => ACCENT,
    }
}

/// A problem in a buffer, from char `from` to before `to`.
pub struct Problem {
    pub from: usize,
    pub to: usize,
    pub severity: Severity,
    pub message: String,
    /// The text the compiler printed for it, when the server passed it on.
    pub rendered: Option<String>,
}

impl Open {
    /// The file's problems, worst first.
    pub fn problems(&self, lsp: &Lsp) -> Vec<Problem> {
        let real = &self.real;
        let enc = lsp.encoding(real);
        let text = &self.buf.text;
        let mut out: Vec<Problem> = lsp
            .diagnostics(real)
            .iter()
            .map(|d| {
                let from = pos::to_char(text, d.range.start, enc);
                Problem {
                    from,
                    to: pos::to_char(text, d.range.end, enc).max(from + 1),
                    severity: d.severity,
                    message: d.message.clone(),
                    rendered: d
                        .raw
                        .pointer("/data/rendered")
                        .and_then(|r| r.as_str())
                        .map(str::to_string),
                }
            })
            .collect();
        out.sort_by_key(|p| (p.severity, p.from));
        out
    }
}

impl Editor {
    /// Keeps the servers in step with the buffers, and takes what they answered.
    pub fn tick(&mut self) {
        let lsp = &mut self.servers.lsp;
        for o in &self.open {
            lsp.open(&o.real, &o.buf.text, o.buf.version);
            lsp.sync(&o.real, &o.buf.text, o.buf.version);
        }
        for path in lsp.paths() {
            if !self.open.iter().any(|o| o.real == path) {
                lsp.close(&path);
            }
        }
        self.drop_stale_menu();
        let mut flag = false;
        for event in self.servers.lsp.poll() {
            flag |= matches!(event, Event::Diagnostics(_));
            self.event(event);
        }
        if flag {
            self.flag_files();
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Hover { ticket, text } if self.servers.hover == Some(ticket) => {
                self.servers.hover = None;
                // The cursor's problems come first, whole, as the line's end has room for
                // only the start of one.
                let parts: Vec<String> = self.cursor_problems().into_iter().chain(text).collect();
                match (parts.is_empty(), self.current()) {
                    (false, Some(b)) => {
                        self.hover = Some(Hover {
                            text: parts.join("\n\n---\n\n"),
                            at: b.sel.head,
                            top: 0,
                        })
                    }
                    _ => self.notice = Some("no hover".into()),
                }
            }
            Event::Goto {
                ticket,
                kind,
                found,
                enc,
            } if self.servers.goto == Some(ticket) => {
                self.servers.goto = None;
                self.went(kind, found, enc);
            }
            Event::Completion {
                ticket,
                items,
                incomplete,
                enc,
            } if self.servers.complete == Some(ticket) => {
                self.servers.complete = None;
                self.completed(items, incomplete, enc);
            }
            Event::Actions {
                ticket,
                actions,
                enc,
            } if self.servers.actions == Some(ticket) => {
                self.servers.actions = None;
                self.offered(actions, enc);
            }
            Event::Resolved {
                ticket,
                action,
                enc,
            } if self.servers.resolve == Some(ticket) => {
                self.servers.resolve = None;
                self.resolved(action, enc);
            }
            Event::ItemResolved { ticket, item } => self.item_resolved(ticket, item),
            Event::Signatures { ticket, found } if self.servers.signature == Some(ticket) => {
                self.servers.signature = None;
                self.signatures(found);
            }
            Event::Edits { ticket, edits, enc } => self.edits_came(ticket, &edits, enc),
            Event::Symbols { ticket, found, enc } if self.servers.symbols == Some(ticket) => {
                self.servers.symbols = None;
                self.symbols_came(&found, enc);
            }
            Event::ApplyEdit { edits, enc } => self.apply_edits(&edits, enc),
            Event::Notice(n) => self.notice = Some(n),
            _ => {}
        }
    }

    /// Asks the file's server about the cursor, or moves between problems.
    pub(super) fn code(&mut self, code: Code) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        match code {
            Code::Problem { forward } => return self.next_problem(forward),
            Code::EdgeProblem { last } => {
                let edge = |s: &[usize], _| if last { s.last() } else { s.first() }.copied();
                return self.go_problem(edge);
            }
            Code::Problems => return self.list_problems(),
            _ => {}
        }
        if !self.servers.lsp.has(&o.real) {
            self.notice = Some(self.servers.lsp.why_none(&o.real));
            return;
        }
        let at = At {
            path: &o.real,
            text: &o.buf.text,
            version: o.buf.version,
            at: o.buf.sel.head,
        };
        let lsp = &mut self.servers.lsp;
        match code {
            Code::Hover => self.servers.hover = lsp.hover(at),
            Code::Definition => self.servers.goto = lsp.goto(at, Goto::Definition),
            Code::TypeDefinition => self.servers.goto = lsp.goto(at, Goto::TypeDefinition),
            Code::Implementation => self.servers.goto = lsp.goto(at, Goto::Implementation),
            Code::References => self.servers.goto = lsp.goto(at, Goto::References),
            Code::Actions => self.ask_actions(),
            Code::Rename => self.ask_rename(),
            Code::Format => self.format(),
            Code::Symbols { project: false } => self.list_symbols(),
            Code::Symbols { project: true } => self.find_symbols(),
            Code::Problem { .. } | Code::EdgeProblem { .. } | Code::Problems => {}
        }
    }

    /// Goes to the one place found, or lists them.
    fn went(&mut self, kind: Goto, found: Vec<lgtm_lsp::Location>, enc: pos::Encoding) {
        let mut places: Vec<(String, usize, usize, String)> = found
            .iter()
            .filter_map(|l| {
                let name = self.name_for(&l.path);
                let text = self.text_of(&l.path, &name)?;
                let at = pos::to_char(&text, l.range.start, enc);
                let line = text.char_to_line(at);
                let col = at - text.line_to_char(line);
                let shown = text.line(line).to_string().trim().to_string();
                Some((name, line, col, shown))
            })
            .collect();
        places.sort();
        places.dedup();
        match places.as_slice() {
            [] => self.notice = Some(format!("no {}", kind.noun())),
            [(name, line, col, _)] if kind != Goto::References => self.jump(name, *line, *col),
            _ => {
                let items = places
                    .into_iter()
                    .map(|(name, line, col, text)| finder::place(&name, line, col, text, None))
                    .collect();
                self.finder = Some(Finder::found(&self.root, items));
            }
        }
    }

    /// Opens the file `name` with the cursor on `line` and char `col`, from 0.
    pub(super) fn jump(&mut self, name: &str, line: usize, col: usize) {
        self.push_jump();
        if let Err(e) = self.open(name, 0) {
            self.notice = Some(format!("couldn't open {name}: {e}"));
            return;
        }
        if let Some(o) = self.open.get_mut(self.cur) {
            let b = &mut o.buf;
            let line = line.min(b.last_line());
            let at = (b.line_start(line) + col).min(b.line_end(line));
            b.extra.clear();
            b.sel = Sel::point(at);
            b.clamp();
            o.place = Some(super::Place::Align(Align::Center));
        }
    }

    /// Colors the file tree's names by the files' problems.
    fn flag_files(&mut self) {
        let real_root = std::fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let worst: Vec<(String, Severity)> = self
            .servers
            .lsp
            .worst()
            .filter_map(|(path, s)| {
                let inside = path
                    .strip_prefix(&real_root)
                    .or_else(|_| path.strip_prefix(&self.root))
                    .ok()?;
                Some((inside.to_string_lossy().to_string(), s))
            })
            .collect();
        self.sidebar.flagged = crate::tui::flagged::Flagged::new(worst);
    }

    /// What the editor calls the file at `path`: its path in the workspace when it's in it.
    pub(super) fn name_for(&self, path: &Path) -> String {
        if let Some(o) = self.open.iter().find(|o| o.real == path) {
            return o.buf.name.clone();
        }
        let real_root = std::fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let inside = path
            .strip_prefix(&real_root)
            .or_else(|_| path.strip_prefix(&self.root));
        match inside {
            Ok(rest) => rest.to_string_lossy().to_string(),
            Err(_) => path.to_string_lossy().to_string(),
        }
    }

    /// The text of file `name`: its buffer's, else what's on disk.
    fn text_of(&self, path: &Path, name: &str) -> Option<ropey::Rope> {
        if let Some(o) = self.open.iter().find(|o| o.buf.name == name) {
            return Some(o.buf.text.clone());
        }
        let text = std::fs::read_to_string(path).ok()?;
        Some(ropey::Rope::from_str(&text))
    }

    /// Moves the cursor to the start of the problem `pick` picks from the problems' starts,
    /// first in the text first, and the cursor. Select mode extends to it.
    fn go_problem(&mut self, pick: impl Fn(&[usize], usize) -> Option<usize>) {
        self.map_jumps();
        let Some(o) = self.open.get_mut(self.cur) else {
            return;
        };
        let mut starts: Vec<usize> = o
            .problems(&self.servers.lsp)
            .iter()
            .map(|p| p.from)
            .collect();
        starts.sort_unstable();
        starts.dedup();
        match pick(&starts, o.buf.sel.head) {
            Some(to) => {
                self.jumps.push(super::jumps::Jump {
                    name: o.buf.name.clone(),
                    sel: o.buf.sel,
                    extra: o.buf.extra.clone(),
                });
                o.buf.extra.clear();
                o.buf.sel = match self.keys.mode {
                    Mode::Select => Sel::new(o.buf.sel.anchor, to),
                    _ => Sel::point(to),
                };
                o.buf.clamp();
            }
            None => self.notice = Some("no problems".into()),
        }
    }

    /// Moves the cursor to the start of the next problem after it, or the one before,
    /// wrapping around.
    fn next_problem(&mut self, forward: bool) {
        self.go_problem(|starts, head| {
            let to = if forward {
                starts.iter().find(|&&s| s > head).or(starts.first())
            } else {
                starts.iter().rev().find(|&&s| s < head).or(starts.last())
            };
            to.copied()
        });
    }

    /// Lists the problems in the open files, worst first.
    fn list_problems(&mut self) {
        let mut all: Vec<(Severity, finder::Item)> = vec![];
        for o in &self.open {
            for p in o.problems(&self.servers.lsp) {
                let b = &o.buf;
                let line = b.line_of(p.from);
                let col = p.from - b.line_start(line);
                let first = p.message.lines().next().unwrap_or_default().to_string();
                let it = finder::place(&b.name, line, col, first, Some(color(p.severity)));
                all.push((p.severity, it));
            }
        }
        if all.is_empty() {
            self.notice = Some("no problems".into());
            return;
        }
        all.sort_by_key(|(s, _)| *s);
        let items = all.into_iter().map(|(_, it)| it).collect();
        self.finder = Some(Finder::found(&self.root, items));
    }

    /// The messages of the problems under the cursor, else of its line's worst, as markdown
    /// that keeps their line breaks.
    fn cursor_problems(&self) -> Vec<String> {
        let Some(o) = self.open.get(self.cur) else {
            return vec![];
        };
        let head = o.buf.sel.head;
        let mut under: Vec<Problem> = o
            .problems(&self.servers.lsp)
            .into_iter()
            .filter(|p| p.from <= head && head < p.to)
            .collect();
        if under.is_empty() {
            under.extend(self.line_problem().map(|(_, p)| p));
        }
        under
            .iter()
            .map(|p| p.message.trim_end().replace('\n', "  \n"))
            .collect()
    }

    /// The cursor's problem, else the worst on its line.
    pub(super) fn line_problem(&self) -> Option<(usize, Problem)> {
        let o = self.open.get(self.cur)?;
        let b = &o.buf;
        let line = b.line_of(b.sel.head);
        let mut on_line: Vec<Problem> = o
            .problems(&self.servers.lsp)
            .into_iter()
            .filter(|p| b.line_of(p.from) == line)
            .collect();
        // The worst, and of those the one under the cursor.
        let worst = on_line.first()?.severity;
        let at = on_line
            .iter()
            .position(|p| p.severity == worst && p.from <= b.sel.head && b.sel.head < p.to)
            .unwrap_or(0);
        (!on_line.is_empty()).then(|| (line, on_line.swap_remove(at)))
    }

    /// Asks for completions at the cursor: `trigger` is the char just typed that asked.
    pub(super) fn ask_completion(&mut self, trigger: Option<char>) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let at = At {
            path: &o.real,
            text: &o.buf.text,
            version: o.buf.version,
            at: o.buf.sel.head,
        };
        let ticket = self.servers.lsp.complete(at, trigger);
        if ticket.is_some() {
            self.servers.complete = ticket;
        }
        self.servers.asked = Some(Asked::new(&o.real, &o.buf));
    }

    /// Opens the completion menu on what came, narrowed to what's typed since, unless the
    /// text where it was asked for changed.
    pub(super) fn completed(
        &mut self,
        items: Vec<lgtm_lsp::Item>,
        incomplete: bool,
        enc: pos::Encoding,
    ) {
        // A pick shown in the text stays until it's put in or taken out.
        if self.keys.mode != crate::edit::keys::Mode::Insert
            || self.menu.as_ref().is_some_and(|m| m.sel.is_some())
        {
            return;
        }
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        if !self
            .servers
            .asked
            .as_ref()
            .is_some_and(|a| a.holds(&o.real, &o.buf))
        {
            return;
        }
        self.servers.resolve_item.clear();
        let from = word_start(&o.buf, o.buf.sel.head);
        let mut menu = Menu::new(o.real.clone(), from, items, incomplete, enc);
        menu.narrow(&o.buf);
        self.menu = (!menu.is_empty()).then_some(menu);
    }
}

impl Editor {
    /// The top bar's pieces for the file's server: its problems by kind, and the server
    /// while it's busy.
    pub(super) fn code_status(&self) -> Vec<Piece> {
        let Some(o) = self.open.get(self.cur) else {
            return vec![];
        };
        let mut out = vec![];
        if let Some((name, Some(busy))) = self.servers.lsp.status(&o.real) {
            let pct = busy.rsplit(' ').next().filter(|w| w.ends_with('%'));
            let text = match pct {
                Some(pct) => format!("{} {name} {pct}", spinner(self.servers.born)),
                None => format!("{} {name}", spinner(self.servers.born)),
            };
            out.push(Piece::new(3, text, theme::fg(MUTED).bg(PANEL)));
        }
        if let Some(name) = self.servers.lsp.stopped(&o.real) {
            out.push(Piece::new(3, format!("✗ {name}"), theme::fg(RED).bg(PANEL)));
        }
        let problems = o.problems(&self.servers.lsp);
        for s in [Severity::Error, Severity::Warning] {
            let n = problems.iter().filter(|p| p.severity == s).count();
            if n > 0 {
                out.push(Piece::new(
                    3,
                    format!("● {n}"),
                    theme::fg(color(s)).bg(PANEL),
                ));
            }
        }
        out
    }
}

/// Where the word that ends at `at` starts.
pub fn word_start(b: &Buffer, at: usize) -> usize {
    let mut from = at;
    while from > 0 && b.char(from - 1).is_some_and(is_word) {
        from -= 1;
    }
    from
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
