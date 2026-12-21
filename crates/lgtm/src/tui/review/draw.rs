//! Drawing the review: the top bar, the file list, and the diff's lines.

use lgtm_core::diff::{Row, RowKind};
use lgtm_core::jj::FileDiff;
use lgtm_tui_kit::cols;
use std::ops::Range;

use ratatui::layout::Rect;
use ratatui::style::Color;

use super::marks::State;
use super::rows::{Line, NoteKey};
use super::wrap::code_parts;
use super::{LIST_MIN, Review, list, tree};
use crate::tui::edit::draw::char_colors;
use crate::tui::flow::Piece;
use crate::tui::highlight::Sides;
use crate::tui::load::Target;
use crate::tui::paint::Canvas;
use crate::tui::theme::{
    self, ACCENT, ADD, AGENT_NOTE, AMBER, BG, BLANK, CYAN, CYAN_ROW, DEL, FAINT, FG, FUCHSIA,
    FUCHSIA_ROW, GREEN, GREEN_ROW, HAIR, MUTED, NOTE, PANEL, RED, RED_ROW, SEL, THREAD, UNIQUE,
};
use crate::tui::width;

/// Width of a line number column.
pub const NUM: u16 = 4;
/// Where code starts in unified view, past the gutter and line numbers.
pub const CODE_X: u16 = 13;

/// The gutter color of a hunk in `state`.
fn bar(state: State) -> Option<Color> {
    match state {
        State::Reviewed => Some(GREEN),
        State::Agent => Some(CYAN),
        State::Flagged => Some(RED),
        State::AgentFlagged => Some(FUCHSIA),
        State::None | State::Partial => None,
    }
}

/// The background of a file list row in `state`.
fn row_tint(state: State) -> Option<Color> {
    match state {
        State::Reviewed => Some(GREEN_ROW),
        State::Agent => Some(CYAN_ROW),
        State::Flagged => Some(RED_ROW),
        State::AgentFlagged => Some(FUCHSIA_ROW),
        State::None | State::Partial => None,
    }
}

impl Review {
    /// The top bar's pieces: the review's ids and description on the left, and on the right
    /// how much is reviewed, or a failure.
    pub fn title(&self) -> (Vec<Piece>, Vec<Piece>) {
        let right = if let Some(notice) = &self.notice {
            vec![Piece::new(2, notice.clone(), theme::fg(RED).bg(PANEL))]
        } else {
            let mut right = Vec::new();
            if let Some(since) = self.pulling {
                let spin = crate::tui::spinner(since);
                right.push(Piece::new(
                    2,
                    format!("{spin} pulling PR"),
                    theme::fg(CYAN).bg(PANEL),
                ));
            }
            if let Some((_, n)) = &self.pr {
                let gap = if right.is_empty() { 2 } else { 3 };
                right.push(Piece::new(gap, format!("#{n}"), theme::fg(CYAN).bg(PANEL)));
            }
            if let Some(p) = self.percent() {
                let gap = if right.is_empty() { 2 } else { 3 };
                right.push(Piece::new(gap, format!("{p}%"), theme::fg(GREEN).bg(PANEL)));
            }
            right
        };
        let id = |p: Piece, ch: &lgtm_core::jj::Change| {
            let id: String = ch.change_id.chars().take(8).collect();
            let unique = (ch.unique as usize).min(id.len());
            p.then(&id[..unique], theme::fg(UNIQUE).bg(PANEL))
                .then(&id[unique..], theme::fg(MUTED).bg(PANEL))
        };
        let start = Piece {
            gap: 2,
            spans: Vec::new(),
        };
        let mut left = Vec::new();
        match self.changes.as_slice() {
            [] => left.push(Piece::new(2, self.revset.clone(), theme::fg(FG).bg(PANEL))),
            [one] => {
                left.push(id(start, one));
                left.extend(self.names());
                left.push(match &self.target {
                    Target::Between { span, .. } => Piece::new(2, "◇ ", theme::fg(AMBER).bg(PANEL))
                        .then(span.clone(), theme::fg(FG).bg(PANEL)),
                    Target::Revset(_) => {
                        let summary = one.description.lines().next().unwrap_or("");
                        Piece::new(2, summary, theme::fg(FG).bg(PANEL))
                    }
                });
            }
            [oldest, .., newest] => {
                let p = id(start, oldest).then("..", theme::fg(MUTED).bg(PANEL));
                left.push(id(p, newest));
                left.extend(self.names());
            }
        }
        (left, right)
    }

    /// The bookmarks and `name@` workspaces that include the newest commit, as the revisions
    /// log colors them.
    fn names(&self) -> Vec<Piece> {
        let bookmarks = self
            .containing
            .bookmarks
            .iter()
            .map(|b| (b.clone(), Color::Magenta));
        let spaces = self
            .containing
            .workspaces
            .iter()
            .map(|n| (format!("{n}@"), Color::Green));
        bookmarks
            .chain(spaces)
            .map(|(name, color)| Piece::new(1, name, theme::fg(color).bg(PANEL)))
            .collect()
    }

    pub fn draw(&mut self, c: &mut Canvas, body: Rect) {
        if let Some(e) = &self.error {
            c.put_lines(body.x + 1, body.y + 1, e, theme::fg(RED));
            return;
        }
        let list = if self.show_list && body.width >= 100 {
            let default = (body.width / 5).clamp(24, 40);
            width::fit(self.list_width, default, LIST_MIN, body.width - 40)
        } else {
            0
        };
        self.list_area = Rect::default();
        let mut diff = body;
        if list > 0 {
            let (files, divider, rest) = crate::tui::side::split(body, list);
            self.draw_list(c, files);
            for y in body.top()..body.bottom() {
                c.put(divider, y, "│", crate::tui::side::divider(self.in_list));
            }
            diff = rest;
        }
        self.draw_diff(&mut Canvas::new(&mut *c.buf, diff));
    }

    /// Draws the diff alone in `body`, with something else in the file list's place.
    pub fn draw_diff_only(&mut self, c: &mut Canvas, body: Rect) {
        self.list_area = Rect::default();
        if let Some(e) = &self.error {
            c.put_lines(body.x + 1, body.y + 1, e, theme::fg(RED));
            return;
        }
        self.draw_diff(&mut Canvas::new(&mut *c.buf, body));
    }

    /// The commit id of the review's newest commit, once it's loaded.
    pub fn newest(&self) -> Option<&str> {
        self.changes.last().map(|c| c.commit_id.as_str())
    }

    fn draw_list(&mut self, c: &mut Canvas, area: Rect) {
        self.list_area = area;
        let entries = self.entries();
        let at = self.list_at(&entries);
        let height = area.height.saturating_sub(1) as usize;
        // The list follows the picked entry when it changes, and otherwise stays where the
        // wheel put it.
        if self.list_followed != Some(at) {
            self.list_followed = Some(at);
            if at < self.list_top {
                self.list_top = at;
            } else if height > 0 && at >= self.list_top + height {
                self.list_top = at + 1 - height;
            }
        }
        self.list_top = self.list_top.min(entries.len().saturating_sub(height));
        let mut c = Canvas::new(&mut *c.buf, area);
        c.put(
            area.x + 1,
            area.y,
            "Files",
            theme::title(self.in_list).bg(BG),
        );
        for (n, entry) in entries.iter().enumerate().skip(self.list_top).take(height) {
            let y = area.y + 1 + (n - self.list_top) as u16;
            let picked = n == at;
            // An open folder's files show their own states, so only a closed one is tinted.
            let state = match entry {
                tree::Entry::Dir { path, .. } if !self.closed_dirs.contains(path) => State::None,
                _ => self.entry_state(entry),
            };
            let bg = match (picked, self.in_list) {
                (true, true) => SEL,
                (true, false) => HAIR,
                _ => row_tint(state).unwrap_or(BG),
            };
            c.fill(area.x, y, area.width, bg);
            // A picked row keeps its state in its first cell.
            if let (true, Some(color)) = (picked, bar(state)) {
                c.put(area.x, y, " ", theme::fg(FG).bg(color));
            }
            let (name, depth, color) = match entry {
                tree::Entry::Dir {
                    name, path, depth, ..
                } => {
                    let fold = if self.closed_dirs.contains(path) {
                        "▸"
                    } else {
                        "▾"
                    };
                    (format!("{fold} {name}/"), *depth, MUTED)
                }
                tree::Entry::File { name, depth, .. } => (name.clone(), *depth, FG),
                tree::Entry::Reviewed { agent, count, open } => {
                    let fold = if *open { "▾" } else { "▸" };
                    let name = if *agent { "Agent reviewed" } else { "Reviewed" };
                    (format!("{fold} {name} {count}"), 0, MUTED)
                }
            };
            let style = if self.in_list && picked {
                theme::bold(FG)
            } else {
                theme::fg(color)
            };
            let x = area.x + 1 + 2 * depth as u16;
            let x = c.put(x, y, &name, style.bg(bg));
            if let tree::Entry::File { file, .. } = entry {
                if self.unsaved.contains(&self.files[*file].path) {
                    c.put(x + 1, y, "●", theme::fg(FG).bg(bg));
                }
                // The counts on the right, open comments left of them and resolved ones left
                // of those, over the name's end if need be.
                let (added, removed) = counts(&self.files[*file]);
                let open = self.open_comments(*file);
                let resolved = self.resolved_comments(*file);
                let mut parts = vec![(format!("+{added}"), GREEN), (format!("−{removed}"), RED)];
                if open > 0 {
                    parts.insert(0, (format!("{open}"), ACCENT));
                }
                if resolved > 0 {
                    parts.insert(0, (format!("✓{resolved}"), FG));
                }
                let width: usize = parts.iter().map(|(t, _)| t.chars().count() + 1).sum();
                let mut x = area.right().saturating_sub(width as u16).max(area.x);
                c.fill(x.saturating_sub(1), y, width as u16 + 1, bg);
                for (text, color) in &parts {
                    x = c.put(x, y, text, theme::fg(*color).bg(bg)) + 1;
                }
            }
        }
    }

    /// The review state an entry's mark shows: a file's own, a folder's files' together.
    fn entry_state(&self, entry: &tree::Entry) -> State {
        match entry {
            tree::Entry::Dir { files, .. } => {
                list::combined(files.iter().map(|&f| self.file_state(f)))
            }
            tree::Entry::File { file, .. } => self.file_state(*file),
            tree::Entry::Reviewed { .. } => State::None,
        }
    }

    /// The list entry on the list's screen row `y`, if any.
    pub(super) fn list_entry_at(&self, y: u16) -> Option<tree::Entry> {
        let n = y.checked_sub(self.list_area.y + 1)? as usize;
        self.entries().get(self.list_top + n).cloned()
    }

    fn draw_diff(&mut self, c: &mut Canvas) {
        let area = c.area;
        self.diff_area = area;
        let height = area.height as usize;
        self.height = height;
        if self.width != area.width as usize {
            self.width = area.width as usize;
            self.relayout();
        }
        // A rule above a header isn't a place for the cursor: it goes to the header.
        if matches!(self.lines.get(self.cursor), Some(Line::Gap(_))) {
            self.cursor += 1;
        }
        // At least one line, for the file header pinned at the top.
        let margin = if self.pinned && (self.top + 1..self.top + height).contains(&self.cursor) {
            1
        } else {
            (height / 4).min(3)
        };
        // The view keeps a margin only on the side the cursor is moving toward, so a line put
        // at the top by a jump stays there as the cursor moves down from it.
        let up = self.cursor < self.drawn_cursor;
        let down = self.cursor > self.drawn_cursor;
        if let Some(top) = self.snap {
            let last = self.lines.len().saturating_sub(height);
            self.top = top.min(last);
        } else if self.cursor < self.top || (up && self.cursor < self.top + margin) {
            self.top = self.cursor.saturating_sub(margin);
        } else if self.cursor >= self.top + height
            || (down && self.cursor + margin >= self.top + height)
        {
            self.top = (self.cursor + margin + 1).saturating_sub(height);
        }
        self.drawn_cursor = self.cursor;
        let selection = self.picked_lines();
        let selecting = self.selecting.is_some();
        for (n, &line) in self.lines.iter().enumerate().skip(self.top).take(height) {
            let y = area.y + (n - self.top) as u16;
            let cursor = !selecting
                && !self.in_list
                && (n == self.cursor || selection.as_ref().is_some_and(|s| s.contains(&n)));
            let chars = self.selected_chars(n);
            let gutter = line
                .hunk()
                .and_then(|h| bar(self.hunk_state(line.file(), h)));
            match line {
                Line::File(f) => self.file_header(c, y, f, cursor),
                Line::Gap(_) => {
                    c.put(area.x, y, &"─".repeat(area.width.into()), theme::fg(FAINT));
                }
                Line::Hunk(..) => hunk_divider(c, y, cursor),
                Line::Code {
                    file,
                    hunk,
                    old,
                    new,
                    part,
                } => {
                    let rows = &self.files[file].hunks[hunk].rows;
                    let sides = self.sides[file].as_deref();
                    let row = |i: Option<usize>| i.map(|i| &rows[i]);
                    let show = Show {
                        part,
                        wrap: self.wrap.then(|| self.code_width()),
                        left: self.left,
                        chars,
                    };
                    if self.split {
                        split_row(c, y, sides, (row(old), row(new)), cursor, &show);
                    } else if let Some(r) = row(old) {
                        unified_row(c, y, sides, r, cursor, &show);
                    }
                }
                Line::Note { key, part, .. } => self.draw_note(c, y, key, part, cursor),
            }
            if let Some(color) = gutter {
                c.put(area.x, y, "▌", theme::fg(color));
            }
        }
        // The file the top line is in keeps its header at the top.
        self.sticky = match self.lines.get(self.top) {
            Some(Line::Gap(_) | Line::File(_)) | None => None,
            Some(line) => Some(line.file()),
        };
        if let Some(f) = self.sticky {
            self.file_header(c, area.y, f, false);
        }
    }

    /// A file's header: its checkbox, cyan when an agent checked it, then `▸` when it's
    /// folded, its path, and after its row counts its open comments and resolved ones.
    fn file_header(&self, c: &mut Canvas, y: u16, file: usize, cursor: bool) {
        let f = &self.files[file];
        let bg = if cursor { SEL } else { PANEL };
        let x0 = c.area.x;
        c.fill(x0, y, c.area.width, bg);
        let mut x = c.put(x0 + CHECK_X.start, y, "[", theme::fg(MUTED).bg(bg));
        x = match self.file_check(file) {
            Some(agent) => c.put(
                x,
                y,
                "✓",
                theme::fg(if agent { CYAN } else { GREEN }).bg(bg),
            ),
            None => c.put(x, y, " ", theme::fg(MUTED).bg(bg)),
        };
        x = c.put(x, y, "] ", theme::fg(MUTED).bg(bg));
        if self.folded.contains(&f.path) {
            x = c.put(x, y, "▸ ", theme::fg(MUTED).bg(bg));
        }
        if let Some(old) = &f.old_path {
            x = c.put(x, y, old, theme::fg(MUTED).bg(bg));
            x = c.put(x, y, " → ", theme::fg(MUTED).bg(bg));
        }
        x = c.put(x, y, &f.path, theme::bold(FG).bg(bg));
        if self.unsaved.contains(&f.path) {
            x = c.put(x + 1, y, "●", theme::fg(FG).bg(bg));
        }
        let (added, removed) = counts(f);
        x = c.put(x + 2, y, &format!("+{added}"), theme::fg(GREEN).bg(bg));
        x = c.put(x + 1, y, &format!("−{removed}"), theme::fg(RED).bg(bg));
        let open = self.open_comments(file);
        if open > 0 {
            x = c.put(x + 2, y, &open.to_string(), theme::fg(ACCENT).bg(bg));
        }
        let resolved = self.resolved_comments(file);
        if resolved > 0 {
            c.put(x + 1, y, &format!("✓{resolved}"), theme::fg(FG).bg(bg));
        }
    }
}

impl Review {
    fn draw_note(&self, c: &mut Canvas, y: u16, key: NoteKey, part: usize, cursor: bool) {
        let x0 = c.area.x + 2;
        let w = c.area.width.saturating_sub(3);
        match key {
            NoteKey::Comment(n) => {
                let Some(comment) = self.comment(n) else {
                    return;
                };
                // An agent's comment says who wrote it, in its own color.
                let by = comment.author.as_ref().map(|a| a.to_lowercase());
                let note = if by.is_some() { AGENT_NOTE } else { NOTE };
                let bg = if cursor { SEL } else { note };
                let (accent, fg) = if comment.done {
                    (MUTED, MUTED)
                } else if by.is_some() {
                    (FUCHSIA, FG)
                } else {
                    (ACCENT, FG)
                };
                c.fill(x0, y, w, bg);
                c.put(x0, y, "▎", theme::fg(accent).bg(bg));
                let id = format!("C{n} ");
                let width = id.len() + by.as_ref().map_or(0, |b| b.len() + 2);
                let lines = self.comment_lines(comment);
                let text = lines.get(part).map_or("", String::as_str);
                let x = if part == 0 {
                    let x = c.put(x0 + 2, y, &id, theme::bold(accent).bg(bg));
                    match &by {
                        Some(b) => c.put(x, y, &format!("{b}  "), theme::fg(accent).bg(bg)),
                        None => x,
                    }
                } else {
                    x0 + 2 + width as u16
                };
                c.put(x, y, text, theme::fg(fg).bg(bg));
            }
            NoteKey::Thread(id) => {
                let Some(t) = self.thread(id) else { return };
                let bg = if cursor { SEL } else { THREAD };
                c.fill(x0, y, w, bg);
                c.put(x0, y, "▎", theme::fg(CYAN).bg(bg));
                let tag = format!("{} ", self.thread_label(id));
                let lines = t.lines();
                let Some(line) = lines.get(part) else { return };
                let mut x = if part == 0 {
                    c.put(x0 + 2, y, &tag, theme::bold(CYAN).bg(bg))
                } else {
                    x0 + 2 + tag.len() as u16
                };
                if part == 0 && t.outdated() {
                    x = c.put(x, y, "outdated  ", theme::fg(AMBER).bg(bg));
                }
                if let Some(who) = line.who {
                    x = c.put(x, y, &format!("{who}  "), theme::fg(FG).bg(bg));
                }
                c.put(x, y, line.text, theme::fg(FG).bg(bg));
            }
            NoteKey::Input => {
                let lines = self.input_lines();
                let (at_line, at_col) = self.input_cursor();
                let border = theme::fg(ACCENT).bg(BG);
                c.fill(x0, y, w, BG);
                let inner = w.saturating_sub(2) as usize;
                match part {
                    0 => {
                        let head = format!("╭─ C{} ", self.input_number());
                        let rule = inner.saturating_sub(head.chars().count() - 1);
                        c.put(x0, y, &format!("{head}{}╮", "─".repeat(rule)), border);
                    }
                    _ if part <= lines.len() => {
                        c.put(x0, y, "│", border);
                        let line = lines[part - 1].as_str();
                        c.put(x0 + 2, y, line, theme::fg(FG).bg(BG));
                        if part - 1 == at_line {
                            let before = cols::fit(line, at_col).len();
                            let under = line[before..].chars().next().unwrap_or(' ');
                            let x = x0 + 2 + at_col as u16;
                            c.put(x, y, &under.to_string(), theme::fg(BG).bg(FG));
                        }
                        c.put(x0 + w - 1, y, "│", border);
                    }
                    _ => {
                        c.put(x0, y, &format!("╰{}╯", "─".repeat(inner)), border);
                    }
                }
            }
        }
    }
}

/// Where a file header's checkbox is, from the diff's left edge.
pub const CHECK_X: std::ops::Range<u16> = 1..4;

/// The file's added and removed rows.
fn counts(f: &FileDiff) -> (usize, usize) {
    let count = |k| {
        f.hunks
            .iter()
            .flat_map(|h| &h.rows)
            .filter(|r| r.kind == k)
            .count()
    };
    (count(RowKind::Added), count(RowKind::Removed))
}

/// The divider above a hunk, in a file with more than one.
fn hunk_divider(c: &mut Canvas, y: u16, cursor: bool) {
    let bg = if cursor { SEL } else { BG };
    let x0 = c.area.x;
    c.fill(x0, y, c.area.width, bg);
    let width = c.area.width.saturating_sub(3) as usize;
    c.put(x0 + 2, y, &"╌".repeat(width), theme::fg(HAIR).bg(bg));
}

fn row_bg(r: &Row) -> Color {
    match r.kind {
        RowKind::Added => ADD,
        RowKind::Removed => DEL,
        RowKind::Context => BG,
    }
}

fn num(n: Option<u32>) -> String {
    n.map_or_else(
        || " ".repeat(NUM as usize),
        |n| format!("{n:>w$}", w = NUM as usize),
    )
}

/// The chars of a row selected with `v`, and the cursor's char when it's on the row.
type Chars = Option<(Range<usize>, Option<usize>)>;

/// Which part of a row's code a screen line shows.
#[derive(Clone)]
struct Show {
    /// The screen line of the row, and the columns rows wrap to, when they do.
    part: usize,
    wrap: Option<usize>,
    /// Columns scrolled off to the left.
    left: usize,
    /// Selected chars, counted from the part's first.
    chars: Chars,
}

/// The row's text in syntax colors, from the side it belongs to: the part `show` picks, with
/// its selected chars.
fn code(c: &mut Canvas, x: u16, y: u16, sides: Option<&Sides>, r: &Row, bg: Color, show: &Show) {
    let segs = sides.and_then(|s| match r.kind {
        RowKind::Removed => s.old.get(r.old_line? as usize - 1),
        _ => s.new.get(r.new_line? as usize - 1),
    });
    let colors = char_colors(&r.text, segs.map_or(&[][..], Vec::as_slice));
    let chars: Vec<char> = r.text.chars().collect();
    let span = match show.wrap {
        Some(w) => code_parts(&r.text, w)
            .get(show.part)
            .cloned()
            .unwrap_or(chars.len()..chars.len()),
        None => 0..chars.len(),
    };
    // Columns before the span, and the first one on screen.
    let start: usize = chars[..span.start].iter().map(|&c| cols::of(c)).sum();
    let first = start + if show.wrap.is_some() { 0 } else { show.left };
    let (range, head) = show.chars.clone().unwrap_or_default();
    let mut col = start;
    for k in 0..=span.len() {
        let i = span.start + k;
        // Past the span's last char, only the cursor shows.
        let ch = match chars.get(i) {
            Some(&ch) if i < span.end => ch,
            _ if head == Some(k) => ' ',
            _ => break,
        };
        let fg = colors.get(i).copied().unwrap_or(FG);
        let style = if head == Some(k) {
            theme::fg(BG).bg(FG)
        } else if range.contains(&k) {
            theme::fg(fg).bg(SEL)
        } else {
            theme::fg(fg).bg(bg)
        };
        let end = col + cols::of(ch);
        let at = |n: usize| u16::try_from(n.checked_sub(first)?).ok();
        if let Some(dx) = at(col).filter(|_| ch != '\t') {
            c.put(x.saturating_add(dx), y, ch.encode_utf8(&mut [0; 4]), style);
        } else {
            // A tab, or a wide char the view's left edge cuts.
            for dx in (col..end).filter_map(at) {
                c.put(x.saturating_add(dx), y, " ", style);
            }
        }
        col = end;
    }
}

fn unified_row(c: &mut Canvas, y: u16, sides: Option<&Sides>, r: &Row, cursor: bool, show: &Show) {
    let bg = if cursor { SEL } else { row_bg(r) };
    let x0 = c.area.x;
    c.fill(x0 + 1, y, c.area.width.saturating_sub(1), bg);
    if show.part == 0 {
        let x = c.put(x0 + 2, y, &num(r.old_line), theme::fg(FAINT).bg(bg));
        c.put(x + 1, y, &num(r.new_line), theme::fg(FAINT).bg(bg));
    }
    code(c, x0 + CODE_X, y, sides, r, bg, show);
}

fn split_row(
    c: &mut Canvas,
    y: u16,
    sides: Option<&Sides>,
    (old, new): (Option<&Row>, Option<&Row>),
    cursor: bool,
    show: &Show,
) {
    let x0 = c.area.x;
    let half = c.area.width.saturating_sub(3) / 2;
    // The selection is on the new side, or the old where there's no new row.
    let selected = if new.is_some() { 1 } else { 0 };
    for (i, r) in [old, new].into_iter().enumerate() {
        let sx = x0 + 2 + i as u16 * (half + 1);
        let bg = match r {
            _ if cursor && i == 1 => SEL,
            Some(r) => row_bg(r),
            None => BLANK,
        };
        let mut side = Canvas::new(&mut *c.buf, Rect::new(sx, y, half, 1));
        side.fill(sx, y, half, bg);
        if let Some(r) = r {
            if show.part == 0 {
                let n = if i == 0 { r.old_line } else { r.new_line };
                side.put(sx, y, &num(n), theme::fg(FAINT).bg(bg));
            }
            let show = Show {
                chars: if i == selected {
                    show.chars.clone()
                } else {
                    None
                },
                ..show.clone()
            };
            code(&mut side, sx + NUM + 1, y, sides, r, bg, &show);
        }
        if i == 0 {
            c.put(sx + half, y, "│", theme::fg(HAIR).bg(BG));
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

    use super::super::tests::file;
    use super::*;

    #[test]
    fn the_list_shows_each_files_counts_on_the_right_over_a_long_name() {
        let mut r = Review::new(1, Target::Revset("@".into()));
        r.loaded(Ok((vec![], vec![file("a_long_file_name.rs", 2)])));
        let area = Rect::new(0, 0, 20, 2);
        let mut buf = Buffer::empty(area);
        r.draw_list(&mut Canvas::new(&mut buf, area), area);
        let row: String = (0..20).map(|x| buf[(x, 1)].symbol()).collect();
        assert_eq!(row, " a_long_file_ +2 −2 ");
    }

    #[test]
    fn flagged_rows_are_tinted_the_picked_one_keeps_a_cell_and_only_a_closed_folder_is_tinted() {
        use lgtm_core::store::{MarkColor, Store};
        let mut store = Store::in_memory();
        let mut r = Review::new(1, Target::Revset("@".into()));
        let paths = ["src/a.rs", "src/b.rs", "z.rs"];
        r.loaded(Ok((vec![], paths.map(|p| file(p, 2)).to_vec())));
        let mut marks = super::super::marks::tests::marks_for(&paths);
        marks
            .toggle_files(&mut store, &[0, 1], MarkColor::Red)
            .unwrap();
        r.marks = Some(marks);
        let area = Rect::new(0, 0, 20, 5);
        let bgs = |r: &mut Review, y: u16, xs: [u16; 2]| {
            let mut buf = Buffer::empty(area);
            r.draw_list(&mut Canvas::new(&mut buf, area), area);
            xs.map(|x| buf[(x, y)].bg)
        };
        assert_eq!(bgs(&mut r, 1, [0, 5]), [BG, BG]);
        assert_eq!(bgs(&mut r, 2, [0, 5]), [RED, HAIR]);
        assert_eq!(bgs(&mut r, 3, [0, 5]), [RED_ROW, RED_ROW]);
        r.cursor = super::super::rows::find(&r.lines, (2, None, None));
        r.closed_dirs.insert("src".into());
        assert_eq!(bgs(&mut r, 1, [0, 5]), [RED_ROW, RED_ROW]);
    }

    #[test]
    fn the_wheel_over_the_list_scrolls_the_list_and_leaves_the_diff() {
        let mut r = Review::new(1, Target::Revset("@".into()));
        let files: Vec<_> = (0..20).map(|i| file(&format!("f{i:02}.rs"), 1)).collect();
        r.loaded(Ok((vec![], files)));
        let area = Rect::new(0, 0, 20, 6);
        let mut buf = Buffer::empty(area);
        let list_row = |r: &mut Review, buf: &mut Buffer| {
            r.draw_list(&mut Canvas::new(buf, area), area);
            (0..20).map(|x| buf[(x, 1)].symbol()).collect::<String>()
        };
        let first = list_row(&mut r, &mut buf);
        let top = r.top;
        let wheel = |kind| MouseEvent {
            kind,
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        };
        r.mouse(wheel(MouseEventKind::ScrollDown), None);
        let scrolled = list_row(&mut r, &mut buf);
        assert_ne!(scrolled, first);
        assert!(scrolled.contains("f03.rs"));
        assert_eq!(r.top, top);
        r.mouse(wheel(MouseEventKind::ScrollUp), None);
        assert_eq!(list_row(&mut r, &mut buf), first);
    }
}
