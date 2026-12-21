//! Drawing the picker's log.

use lgtm_core::jj::LogCommit;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use super::{Item, Picker, bright, jj_style};
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, ACCENT, AMBER, BG, FAINT, FG, MUTED, PANEL, RED, SEL};
use crate::tui::versions::{self, Versions};

/// Draws a line of jj's graph from `x`, `commit`'s node in jj's colors. Returns where it
/// ends.
fn draw_graph(
    c: &mut Canvas,
    mut x: u16,
    y: u16,
    graph: &str,
    bg: Color,
    commit: Option<&LogCommit>,
) -> u16 {
    for ch in graph.trim_end().chars() {
        let node = match commit {
            Some(_) if ch == '@' => Some(Color::Green),
            Some(k) if ch == '×' || k.conflict && "○◆@".contains(ch) => Some(Color::Red),
            Some(_) if ch == '◆' => Some(Color::LightCyan),
            _ => None,
        };
        let look = match node {
            Some(color) => Style::new().fg(color).bg(bg).add_modifier(Modifier::BOLD),
            None => Style::new().fg(Color::Reset).bg(bg),
        };
        x = c.put(x, y, &ch.to_string(), look);
    }
    x
}

/// How many columns a line of graph takes, without its trailing spaces.
fn width_of(graph: &str) -> u16 {
    graph.trim_end().chars().count() as u16
}

/// A version under its change's row: its time, commit and label.
fn draw_version(c: &mut Canvas, x0: u16, y: u16, v: &versions::Shown, bg: ratatui::style::Color) {
    if let Some(mark) = v.mark {
        c.put(x0 + 1, y, mark, theme::fg(ACCENT).bg(bg));
    }
    c.put(x0 + 3, y, "│", theme::fg(MUTED).bg(bg));
    let (dot, color) = match v.label {
        Some(_) => ("◇", AMBER),
        None => ("·", FAINT),
    };
    c.put(x0 + 6, y, dot, theme::fg(color).bg(bg));
    let id: String = v.version.commit_id.chars().take(8).collect();
    let x = c.put(x0 + 8, y, &id, theme::fg(MUTED).bg(bg));
    if let Some(label) = v.label {
        c.put(x + 2, y, label, theme::fg(FG).bg(bg));
    }
    c.put_right(y, 1, &v.version.clock, theme::fg(MUTED).bg(bg));
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// A short age, like jj's: `5m`, `3h`, `2d`.
pub(super) fn ago(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        86400..604800 => format!("{}d", s / 86400),
        604800..2592000 => format!("{}w", s / 604800),
        2592000..31536000 => format!("{}mo", s / 2592000),
        _ => format!("{}y", s / 31536000),
    }
}

impl Picker {
    /// Draws the log into `body`, the cursor's row lit when `focused`.
    pub fn draw(&mut self, c: &mut Canvas, body: Rect, focused: bool) {
        self.area = body;
        let x0 = body.x;
        if let Some(e) = &self.error {
            c.put_lines(x0 + 1, body.y + 1, e, theme::fg(RED));
            return;
        }
        let height = body.height.saturating_sub(1) as usize;
        let (lines, cursor) = self.lines();
        let cursor_item = lines.get(cursor).map(|&(item, _)| item);
        let cursor_end = cursor
            + lines
                .iter()
                .skip(cursor)
                .take_while(|l| Some(l.0) == cursor_item)
                .count();
        if cursor < self.top {
            self.top = cursor;
        } else if height > 0 && cursor_end > self.top + height {
            self.top = cursor_end.saturating_sub(height);
        }
        let list = self.snapshots.as_deref().unwrap_or_default();
        let shown: Vec<_> = list.iter().map(Versions::shown).collect();
        let now = now();
        for (n, &(item, line)) in lines.iter().skip(self.top).take(height).enumerate() {
            let y = body.y + 1 + n as u16;
            let bg = match Some(item) == cursor_item {
                true if focused => SEL,
                true => PANEL,
                false => BG,
            };
            c.fill(x0, y, body.width, bg);
            match item {
                Item::Row(i) if line == 0 => self.draw_row(c, x0, y, i, bg, now),
                Item::Row(i) => self.draw_description(c, x0, y, i, bg),
                Item::Version(k, j) => draw_version(c, x0, y, &shown[k][j], bg),
            }
        }
        let error = list.iter().find_map(|v| v.error.as_deref());
        if let Some(e) = error {
            let y = body.y + 1 + lines.len().saturating_sub(self.top).min(height) as u16;
            c.put_lines(x0 + 1, y, e, theme::fg(RED));
        }
    }

    pub(super) fn draw_row(
        &self,
        c: &mut Canvas,
        x0: u16,
        y: u16,
        i: usize,
        bg: ratatui::style::Color,
        now: f64,
    ) {
        let row = &self.rows[i];
        let w = c.area.width;
        let (first, last) = self.range();
        if self.anchor.is_some() && (first..=last).contains(&i) {
            let mark = match i {
                _ if first == last => "▸",
                _ if i == first => "┌",
                _ if i == last => "└",
                _ => "│",
            };
            c.put(x0 + 1, y, mark, theme::fg(ACCENT).bg(bg));
        }
        let Some(commit) = &row.commit else {
            draw_graph(c, x0 + 3, y, &row.graph[0], bg, None);
            return;
        };
        let mut x = draw_graph(c, x0 + 3, y, &row.graph[0], bg, Some(commit));
        let wc = commit.working_copy;
        let style = |color: Color| jj_style(color, wc, bg);
        x += 2;
        let id: String = commit.change_id.chars().take(8).collect();
        let unique = (commit.unique as usize).min(id.len());
        let change = bright(Color::Magenta, wc);
        x = c.put(
            x,
            y,
            &id[..unique],
            style(change).add_modifier(Modifier::BOLD),
        );
        x = c.put(x, y, &id[unique..], style(Color::DarkGray));
        let root = commit.commit_id.bytes().all(|b| b == b'0');
        if root {
            c.put(x + 1, y, "root()", style(Color::Green));
            return;
        }
        let when = ago(now - commit.time);
        let room = x0 + w - (when.len() as u16 + 3);
        let names = commit.bookmarks.iter().map(|b| (b.clone(), Color::Magenta));
        let spaces = commit
            .workspaces
            .iter()
            .map(|n| (format!("{n}@"), Color::Green));
        for (name, color) in names.chain(spaces) {
            if x + 1 >= room {
                break;
            }
            let mut sub = Canvas::new(&mut *c.buf, Rect::new(x + 1, y, room - x - 1, 1));
            x = sub.put(x + 1, y, &name, style(bright(color, wc)));
        }
        c.put_right(y, 1, &when, style(bright(Color::Cyan, wc)));
    }

    /// A commit's second line: its graph, then its description's first line.
    pub(super) fn draw_description(
        &self,
        c: &mut Canvas,
        x0: u16,
        y: u16,
        i: usize,
        bg: ratatui::style::Color,
    ) {
        let row = &self.rows[i];
        let (first, last) = self.range();
        if self.anchor.is_some() && first <= i && i < last {
            c.put(x0 + 1, y, "│", theme::fg(ACCENT).bg(bg));
        }
        let graph = row.graph.get(1).map_or("", String::as_str);
        let x = draw_graph(c, x0 + 3, y, graph, bg, None);
        let Some(commit) = &row.commit else { return };
        if commit.commit_id.bytes().all(|b| b == b'0') {
            return;
        }
        let wc = commit.working_copy;
        let style = |color: Color| jj_style(color, wc, bg);
        let green = style(bright(Color::Green, wc));
        let summary = commit.description.lines().next().unwrap_or("");
        let (text, look) = match summary {
            "" if commit.empty => ("(no description set)", green),
            "" => ("(no description set)", style(Color::Yellow)),
            s => (s, style(Color::Reset)),
        };
        let x = (x + 2).max(x0 + 3 + width_of(&row.graph[0]) + 2);
        let right = x0 + c.area.width - 1;
        if x < right {
            let mut sub = Canvas::new(&mut *c.buf, Rect::new(x, y, right - x, 1));
            let x = match commit.empty {
                true => sub.put(x, y, "(empty)", green) + 1,
                false => x,
            };
            sub.put(x, y, text, look);
        }
    }
}
