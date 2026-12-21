//! Drawing the editor: the top bar, line numbers, the text in its colors with the selection
//! over it, and the key bar.

use lgtm_core::syntax::{self, HIGHLIGHT_NAMES, Segment};
use lgtm_tui_kit::cols;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::click::TextRow;
use super::guides;
use super::peek::Opened;
use super::{Editor, Open};
use crate::edit::buffer::{Buffer, Sel};
use crate::edit::gutter::{self, Mark};
use crate::edit::keymap;
use crate::edit::keys::Mode;
use crate::edit::pairs;
use crate::edit::wrap::{column, place, row_starts};
use crate::tui::flow::Piece;
use crate::tui::keybar::Hint;
use crate::tui::paint::Canvas;
use crate::tui::theme::{
    self, ACCENT, AMBER, BG, CYAN, FAINT, FG, GREEN, MATCH, MUTED, PANEL, RED, SEL,
};
use crate::tui::width;

/// Columns a tab takes.
/// Columns the sidebar takes by default, with its border.
const SIDEBAR: u16 = 30;
/// The narrowest the sidebar gets.
pub const SIDEBAR_MIN: u16 = 16;
/// The narrowest screen that shows the sidebar.
const MIN_SIDEBAR_WIDTH: u16 = 100;

impl Editor {
    /// The top bar's pieces: the file's name on the left, and on the right the cursor's line
    /// and column, or a notice.
    pub fn title(&self) -> (Vec<Piece>, Vec<Piece>) {
        let mut left: Vec<Piece> = self
            .workspace
            .iter()
            .map(|n| Piece::new(2, format!("{n}@"), theme::fg(Color::Green).bg(PANEL)))
            .collect();
        let Some(b) = self.current() else {
            return (left, Vec::new());
        };
        left.push(Piece::new(2, b.name.clone(), theme::bold(FG).bg(PANEL)));
        let notice = |n: &str| vec![Piece::new(2, n, theme::fg(RED).bg(PANEL))];
        if let Some(r) = self.resolver() {
            if r.dirty() {
                left.push(Piece::new(2, "●", theme::fg(FG).bg(PANEL)));
            }
            let right = match &self.notice {
                Some(n) => notice(n),
                None => {
                    let (status, color) = r.status();
                    vec![Piece::new(2, status, theme::bold(color).bg(PANEL))]
                }
            };
            return (left, right);
        }
        if b.dirty() {
            left.push(Piece::new(2, "●", theme::fg(FG).bg(PANEL)));
        }
        let right = match &self.notice {
            Some(n) => notice(n),
            None => {
                let line = b.line_of(b.sel.head);
                let col = b.sel.head - b.line_start(line);
                let at = Piece::new(
                    3,
                    format!("{}:{}", line + 1, col + 1),
                    theme::fg(MUTED).bg(PANEL),
                );
                let mut right = self.code_status();
                if !b.extra.is_empty() {
                    let sels = format!("{} sels", b.extra.len() + 1);
                    right.push(Piece::new(2, sels, theme::fg(MUTED).bg(PANEL)));
                }
                if self.open[self.cur].conflict {
                    let changed = Piece::new(2, "changed on disk", theme::fg(AMBER).bg(PANEL));
                    right.push(changed);
                }
                match right.first_mut() {
                    Some(first) => first.gap = 2,
                    None => return (left, vec![Piece { gap: 2, ..at }]),
                }
                right.push(at);
                right
            }
        };
        (left, right)
    }

    /// The mode's badge for the key bar.
    pub fn badge(&self) -> (&'static str, Color) {
        if let Some(r) = self.resolver() {
            return r.badge();
        }
        if self.previewing() {
            return ("VIEW", CYAN);
        }
        match self.keys.mode {
            Mode::Normal => ("NOR", ACCENT),
            Mode::Insert => ("INS", GREEN),
            Mode::Select => ("SEL", AMBER),
        }
    }

    pub fn hints(&self) -> Vec<Hint<'static>> {
        if let Some(f) = self.finder.as_ref() {
            let mut hints = vec![("↑ ↓", "move", false), ("Enter", "open", false)];
            hints.push(("A-i", "ignored", f.with_ignored()));
            hints.push(("C-t", "preview", f.peeking()));
            hints.push(("Esc", "close", false));
            return hints;
        }
        if self.in_sidebar || self.open.is_empty() {
            let mut hints = vec![
                ("↑ ↓", "move", false),
                ("← →", "close, open", false),
                ("Enter", "open", false),
                ("n", "new file", false),
                ("space", "menu", false),
                (":", "command", false),
            ];
            if !self.open.is_empty() {
                hints.push(("Esc", "back", false));
            }
            return hints;
        }
        if let Some(r) = self.resolver() {
            return r.hints();
        }
        if self.previewing() {
            return vec![
                ("j k", "scroll", false),
                ("space", "menu", false),
                (":", "command", false),
                ("?", "keys", false),
            ];
        }
        let conflict = self.open.get(self.cur).is_some_and(|o| o.conflict);
        let mut hints = match self.keys.mode {
            Mode::Insert => vec![("Esc", "normal", false)],
            Mode::Normal | Mode::Select => vec![
                ("space", "menu", false),
                ("z", "view", false),
                ("i", "insert", false),
                ("v", "select", self.keys.mode == Mode::Select),
                ("/", "search", false),
                (":", "command", false),
                ("?", "keys", false),
            ],
        };
        if conflict {
            hints.splice(1..1, [(":reload", "reload", false), (":w!", "save", false)]);
        }
        hints
    }

    /// What the keys typed so far could go on to, for the menu over the key bar.
    pub fn pending_menu(&self) -> Vec<(String, &'static str)> {
        if self.leader.active() {
            let mut extra = vec![];
            if self.in_sidebar && !self.open.is_empty() {
                extra.push(('f', "file tree"));
            }
            extra.push(('j', "revisions"));
            extra.push(('n', "notes"));
            extra.push(('O', "reveal in Finder"));
            return self.leader.menu(&self.modes, &extra);
        }
        let pending = self.keys.pending();
        if pending.is_empty() {
            return vec![];
        }
        if pending == "space m" {
            return lgtm_tui_kit::mode::menu(&self.modes);
        }
        let mut menu: Vec<(String, &'static str)> = vec![];
        let keys = keymap::after(&pending, self.keys.mode == Mode::Select);
        for (k, label) in keys.into_iter().filter(|(k, _)| {
            let seq = format!("{pending} {k}");
            (!self.previewing() || super::preview_has_key(&seq)) && self.has_key(&seq)
        }) {
            // Keys for the same thing share a line.
            match menu.last_mut() {
                Some((keys, l)) if *l == label && !label.is_empty() => {
                    keys.push_str(", ");
                    keys.push_str(k);
                }
                _ => menu.push((k.to_string(), label)),
            }
        }
        menu
    }

    /// Draws the sidebar, when there's room, and returns what's left for the text.
    fn draw_sidebar(&mut self, c: &mut Canvas, body: Rect) -> Rect {
        let side = width::fit(
            self.files_width,
            SIDEBAR,
            SIDEBAR_MIN,
            body.width.saturating_sub(40),
        );
        self.body_width = body.width;
        if self.files_asked.is_some_and(|w| body.width < w) {
            self.files_asked = None;
        }
        let asked = self.in_sidebar || self.files_asked.is_some();
        let room = body.width >= MIN_SIDEBAR_WIDTH || asked && body.width > side * 2;
        let shown = self.files && room && !self.sidebar.is_empty();
        if !(shown || self.open.is_empty()) || body.height < 2 {
            self.sidebar.hide();
            self.sidebar_width = 0;
            return body;
        }
        self.sidebar_width = side;
        let open = &self.open;
        let marked = |p: &str| open.iter().any(|o| o.buf.name == p && o.dirty());
        let (files, divider, rest) = crate::tui::side::split(body, side.saturating_sub(1));
        let tree = Rect::new(files.x, files.y + 1, files.width, files.height - 1);
        self.sidebar.draw(c, tree, self.in_sidebar, &marked);
        let end = c.put(
            files.x + 1,
            body.y,
            "Files",
            theme::title(self.in_sidebar).bg(BG),
        );
        crate::tui::heat::mark(c, end, body.y, self.sidebar.heat_on);
        for y in body.y..body.bottom() {
            c.put(divider, y, "│", crate::tui::side::divider(self.in_sidebar));
        }
        rest
    }

    pub fn draw(&mut self, c: &mut Canvas, full: Rect) {
        self.map_jumps();
        let body = self.draw_sidebar(c, full);
        self.draw_text(c, body);
        self.draw_popups(c, body);
        if let Some(f) = self.finder.as_mut() {
            let open: Vec<Opened> = self
                .open
                .iter()
                .map(|o| Opened {
                    name: &o.buf.name,
                    version: o.buf.version,
                    text: &o.buf.text,
                })
                .collect();
            f.draw(c, full, &open);
        }
    }

    /// Draws the editor with its file tree hidden, unless nothing's open but the tree.
    pub fn draw_without_tree(&mut self, c: &mut Canvas, full: Rect) {
        let files = std::mem::replace(&mut self.files, false);
        let asked = self.files_asked.take();
        self.draw(c, full);
        self.files = files;
        self.files_asked = asked;
    }

    fn draw_text(&mut self, c: &mut Canvas, body: Rect) {
        guides::set(self.guides_on);
        self.height = body.height as usize;
        self.rows.clear();
        let mode = self.keys.mode;
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        if let Some(r) = open.resolve.as_mut() {
            r.draw(c, body);
            return;
        }
        if let Some(p) = open.preview.as_mut() {
            p.draw(c, body, &open.buf.text.to_string(), open.buf.version);
            return;
        }
        open.recolor();
        open.remark();
        open.folds.update(&open.buf);
        // Whatever moved the cursor into a closed fold opens it.
        open.folds.reveal(open.buf.line_of(open.buf.sel.head));
        let last = open.buf.last_line();
        let visible = open.folds.visible(last);
        let num_w = (last + 1).to_string().len().max(3) as u16;
        // A column for the diff gutter, the numbers, then a space before the text.
        let code_x = body.x + 1 + num_w + 2;
        let width = body.right().saturating_sub(code_x) as usize;
        let wrap = self.wrap;
        self.text_width = width;
        if !open.loose {
            let area = super::scroll::Area {
                height: body.height as usize,
                width,
                wrap,
            };
            open.view(&visible, area);
        }
        let first = visible.partition_point(|&l| l < open.top);
        let left = open.left;
        let b = &open.buf;
        let colors = open
            .colors
            .as_ref()
            .map(|(_, c)| c.as_slice())
            .unwrap_or(&[]);
        let hidden = open.folds.hidden();
        let marks = open
            .marks
            .as_ref()
            .map(|(_, m)| m.as_slice())
            .unwrap_or(&[]);
        let cursor_line = b.line_of(b.sel.head);
        let mut y = body.y;
        for &line in visible.iter().skip(first) {
            if y >= body.bottom() {
                break;
            }
            let num = if line == cursor_line { FG } else { FAINT };
            let n = format!("{:>w$}", line + 1, w = num_w as usize);
            c.put(body.x + 1, y, &n, theme::fg(num).bg(BG));
            if let Some(Some(mark)) = marks.get(line) {
                let (s, color) = match mark {
                    Mark::Added => ("▍", GREEN),
                    Mark::Modified => ("▍", AMBER),
                    Mark::Deleted => ("▔", RED),
                };
                c.put(body.x, y, s, theme::fg(color).bg(BG));
            }
            let segs = colors.get(line).map(Vec::as_slice).unwrap_or(&[]);
            let fold = hidden.iter().find(|&&(s, _)| s == line).map(|&(_, e)| e);
            if wrap {
                let starts = row_starts(b, line, width);
                let rows = starts.len().min((body.bottom() - y) as usize);
                for (r, &col) in starts[..rows].iter().enumerate() {
                    self.rows.push(TextRow {
                        y: y + r as u16,
                        x: code_x,
                        line,
                        col,
                    });
                }
                let end = draw_wrapped(c, b, mode, line, segs, code_x, y, width, &starts[..rows]);
                if let Some(fold_end) = fold {
                    let (row, x) = place(&starts, end);
                    if row < rows {
                        draw_fold(c, b, fold_end, code_x, y + row as u16, x);
                    }
                }
                y += rows as u16;
            } else {
                self.rows.push(TextRow {
                    y,
                    x: code_x,
                    line,
                    col: left,
                });
                let end = draw_line(c, b, mode, line, segs, code_x, y, left, width);
                if let Some(fold_end) = fold {
                    draw_fold(c, b, fold_end, code_x, y, end.saturating_sub(left));
                }
                y += 1;
            }
        }
        self.draw_problems(c, body, body.x + 1, num_w);
    }
}

impl Open {
    /// Works out the gutter's marks again when the text or its base changed.
    fn remark(&mut self) {
        let Some(base) = &self.buf.base else {
            return;
        };
        if self
            .marks
            .as_ref()
            .is_some_and(|(v, _)| *v == self.buf.version)
        {
            return;
        }
        let marks = gutter::marks(base, &self.buf.text.to_string());
        self.marks = Some((self.buf.version, marks));
    }

    /// Highlights the text again when it changed since last time.
    fn recolor(&mut self) {
        if self
            .colors
            .as_ref()
            .is_some_and(|(v, _)| *v == self.buf.version)
        {
            return;
        }
        let text = self.buf.text.to_string();
        let colors = syntax::highlight_file(&self.buf.name, &text);
        self.colors = Some((self.buf.version, colors));
    }
}

/// Each char's color in a line, from its highlight segments, which count UTF-16 units.
pub(crate) fn char_colors(text: &str, segs: &[Segment]) -> Vec<Color> {
    let mut out = Vec::with_capacity(text.len());
    let mut segs = segs.iter().copied();
    let mut current = segs.next();
    for ch in text.chars() {
        let color = current
            .and_then(|(class, _)| class)
            .and_then(|c| HIGHLIGHT_NAMES.get(c as usize))
            .map_or(FG, |name| theme::syntax(name));
        out.push(color);
        if let Some((_, len)) = current.as_mut() {
            let used = ch.len_utf16() as u32;
            if *len > used {
                *len -= used;
            } else {
                current = segs.next();
            }
        }
    }
    out
}

/// After a closed fold's first line: a mark for the hidden lines, and the last line when
/// it's only a closing bracket or so.
fn draw_fold(c: &mut Canvas, b: &Buffer, end: usize, x0: u16, y: u16, col: usize) {
    let x = c.put(x0 + col as u16, y, " ⋯ ", theme::fg(FAINT).bg(BG));
    let last = b.slice(b.line_start(end), b.line_end(end));
    let last = last.trim();
    if last.chars().count() <= 3 {
        c.put(x, y, last, theme::fg(FG).bg(BG));
    }
}

/// A bracket matching the one at the cursor: bold on a faint tint.
fn match_style(fg: Color) -> Style {
    theme::fg(fg)
        .bg(MATCH)
        .add_modifier(ratatui::style::Modifier::BOLD)
}

/// The bracket at the cursor and its match, kept while the text and cursor stay put, since
/// every line drawn asks.
fn cursor_pair(b: &Buffer, mode: Mode) -> Option<(usize, usize)> {
    type Key = (std::path::PathBuf, u64, usize, bool);
    type Last = Option<(Key, Option<(usize, usize)>)>;
    thread_local! {
        static LAST: std::cell::RefCell<Last> = const { std::cell::RefCell::new(None) };
    }
    let insert = mode == Mode::Insert;
    let key = (b.path.clone(), b.version, b.sel.head, insert);
    LAST.with_borrow_mut(|last| match last {
        Some((k, pair)) if *k == key => *pair,
        _ => {
            let pair = pairs::cursor_pair(b, insert);
            *last = Some((key, pair));
            pair
        }
    })
}

/// Draws a line of text. Returns the column after it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_line(
    c: &mut Canvas,
    b: &Buffer,
    mode: Mode,
    line: usize,
    segs: &[Segment],
    x0: u16,
    y: u16,
    left: usize,
    width: usize,
) -> usize {
    paint_line(c, b, mode, line, segs, |col| {
        (col >= left && col < left + width).then(|| (x0 + (col - left) as u16, y))
    })
}

/// Draws a line of text wrapped at `width` columns, its rows starting at the columns
/// `starts`, from `y`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_wrapped(
    c: &mut Canvas,
    b: &Buffer,
    mode: Mode,
    line: usize,
    segs: &[Segment],
    x0: u16,
    y: u16,
    width: usize,
    starts: &[usize],
) -> usize {
    let start = b.line_start(line);
    let text = b.slice(start, b.line_end(line));
    let eol = column(b, start + text.trim_end_matches('\r').chars().count());
    paint_line(c, b, mode, line, segs, |col| {
        let (row, mut x) = place(starts, col);
        // The end of a full last row shows on its last cell.
        if col == eol && x == width && row + 1 == starts.len() {
            x = width.saturating_sub(1);
        }
        (row < starts.len() && x < width).then(|| (x0 + x as u16, y + row as u16))
    })
}

/// Paints a line's chars where `at` puts each column, if anywhere. Returns the column after
/// the line.
fn paint_line(
    c: &mut Canvas,
    b: &Buffer,
    mode: Mode,
    line: usize,
    segs: &[Segment],
    at: impl Fn(usize) -> Option<(u16, u16)>,
) -> usize {
    let start = b.line_start(line);
    let end = b.line_end(line);
    let text: String = b.text.slice(start..end).chars().collect();
    let text = text.strip_suffix('\r').unwrap_or(&text);
    let colors = char_colors(text, segs);
    let end_at = start + text.chars().count();
    let extra: Vec<Sel> = b
        .extra
        .iter()
        .filter(|e| e.to() >= start && e.from() <= end_at)
        .copied()
        .collect();
    let in_sel = |s: &Sel, i: usize| match mode {
        Mode::Insert => s.holds_while_inserting(i),
        _ => i >= s.from() && i <= s.to(),
    };
    let selected = |i: usize| in_sel(&b.sel, i) || extra.iter().any(|e| in_sel(e, i));
    let cursor = |i: usize| i == b.sel.head;
    let other = |i: usize| !cursor(i) && extra.iter().any(|e| e.head == i);
    let other_block = theme::fg(BG).bg(MUTED);
    let pair = cursor_pair(b, mode);
    let matched = |i: usize| pair.is_some_and(|(a, m)| i == m || (mode == Mode::Insert && i == a));
    // Insert mode shows the terminal's bar before the char instead of a block on it.
    let block = match mode {
        Mode::Normal => Some(theme::fg(BG).bg(FG)),
        Mode::Select => Some(theme::fg(BG).bg(AMBER)),
        Mode::Insert => None,
    };
    let mut col = 0usize;
    let cell = |c: &mut Canvas, col: usize, s: &str, style: Style| {
        if let Some((x, y)) = at(col) {
            c.put(x, y, s, style);
        }
    };
    let guides = guides::line(b, line);
    for (k, ch) in text.chars().enumerate() {
        let i = start + k;
        let w = cols::of(ch);
        let fg = colors.get(k).copied().unwrap_or(FG);
        if cursor(i)
            && block.is_none()
            && let Some((x, y)) = at(col)
        {
            c.bar_at(x, y);
        }
        let style = if let Some(block) = block.filter(|_| cursor(i)) {
            block
        } else if other(i) {
            other_block
        } else if matched(i) {
            match_style(fg)
        } else if selected(i) {
            theme::fg(fg).bg(SEL)
        } else {
            theme::fg(fg).bg(BG)
        };
        let plain = !(cursor(i) || other(i) || selected(i) || matched(i));
        if let Some(g) = guides.as_ref().filter(|g| plain && k < g.chars) {
            for n in 0..w {
                let (s, style) = g.at(col + n).map_or((" ", style), |st| (guides::GUIDE, st));
                cell(c, col + n, s, style);
            }
            col += w;
            continue;
        }
        if ch == '\t' {
            // The cursor's block takes the tab's first cell, not its whole width.
            let rest = if (block.is_some() && cursor(i)) || other(i) {
                theme::fg(fg).bg(if selected(i) { SEL } else { BG })
            } else {
                style
            };
            for n in 0..w {
                cell(c, col + n, " ", if n == 0 { style } else { rest });
            }
        } else if at(col).is_some() && at(col + w - 1).is_some() {
            cell(c, col, ch.encode_utf8(&mut [0; 4]), style);
        } else {
            // A wide char an edge cuts.
            for n in 0..w {
                cell(c, col + n, " ", style);
            }
        }
        col += w;
    }
    // The newline, or the end of the text, when the cursor or selection is on it.
    let eol = start + text.chars().count();
    if cursor(eol) {
        match block {
            Some(block) => cell(c, col, " ", block),
            None => {
                if let Some((x, y)) = at(col) {
                    c.bar_at(x, y);
                }
            }
        }
    } else if other(eol) {
        cell(c, col, " ", other_block);
    } else if selected(eol) && eol < b.len() {
        cell(c, col, " ", theme::fg(FG).bg(SEL));
    }
    // A blank line carries the guides of the lines around it.
    if let Some(g) = guides.as_ref().filter(|_| text.trim().is_empty()) {
        let busy = |n: usize| n == col && (cursor(eol) || other(eol) || selected(eol));
        for n in col..g.width {
            if let Some(style) = g.at(n).filter(|_| !busy(n)) {
                cell(c, n, guides::GUIDE, style);
            }
        }
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_colors_follow_utf16_segments() {
        let keyword = HIGHLIGHT_NAMES
            .iter()
            .position(|n| *n == "keyword")
            .unwrap() as u8;
        // "😀" is two UTF-16 units: the keyword run covers "fn" and stops before it.
        let colors = char_colors(
            "fn😀x",
            &[(Some(keyword), 2), (None, 2), (Some(keyword), 1)],
        );
        let kw = theme::syntax("keyword");
        assert_eq!(colors, vec![kw, kw, FG, kw]);
    }
}
