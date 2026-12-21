//! The repo's jj workspaces to pick one to open lgtm in: in the revisions drawer on `w`, and
//! on its own for `lgtm -w` with no name.

use lgtm_tui_kit::cols;
use std::path::{Path, PathBuf};
use std::time::Instant;

use lgtm_core::jj::WorkspaceInfo;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use super::paint::Canvas;
use super::picker::{DOUBLE_CLICK, bright, jj_style};
use super::theme::{self, AMBER, BG, FG, SEL};

pub enum Outcome {
    None,
    Close,
    /// Open lgtm in the workspace at this root.
    Pick(PathBuf),
}

pub struct Workspaces {
    items: Vec<WorkspaceInfo>,
    /// The root of the workspace lgtm is in.
    current: PathBuf,
    sel: usize,
    top: usize,
    /// Where the rows were last drawn, for clicks.
    area: Rect,
    clicked: Option<(usize, Instant)>,
}

impl Workspaces {
    /// The workspaces, the cursor on the one at `current`.
    pub fn new(items: Vec<WorkspaceInfo>, current: &Path) -> Self {
        let sel = items.iter().position(|w| w.root == current).unwrap_or(0);
        Self {
            items,
            current: current.to_path_buf(),
            sel,
            top: 0,
            area: Rect::default(),
            clicked: None,
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.step(true),
            KeyCode::Char('k') | KeyCode::Up => self.step(false),
            KeyCode::Enter => return self.pick(),
            KeyCode::Esc => return Outcome::Close,
            _ => {}
        }
        Outcome::None
    }

    /// A click moves the cursor, a double click picks, and the wheel moves.
    pub fn mouse(&mut self, ev: MouseEvent) -> Outcome {
        match ev.kind {
            MouseEventKind::ScrollDown => self.step(true),
            MouseEventKind::ScrollUp => self.step(false),
            MouseEventKind::Down(MouseButton::Left) => {
                let at = self.top + usize::from(ev.row.saturating_sub(self.area.y));
                if !self.area.contains((ev.column, ev.row).into()) || at >= self.items.len() {
                    return Outcome::None;
                }
                let now = Instant::now();
                let double = self
                    .clicked
                    .is_some_and(|(was, when)| was == at && now - when < DOUBLE_CLICK);
                self.clicked = (!double).then_some((at, now));
                self.sel = at;
                if double {
                    return self.pick();
                }
            }
            _ => {}
        }
        Outcome::None
    }

    fn step(&mut self, down: bool) {
        self.sel = match down {
            true => (self.sel + 1).min(self.items.len().saturating_sub(1)),
            false => self.sel.saturating_sub(1),
        };
    }

    fn pick(&self) -> Outcome {
        match self.items.get(self.sel) {
            Some(w) if w.root == self.current => Outcome::Close,
            Some(w) => Outcome::Pick(w.root.clone()),
            None => Outcome::Close,
        }
    }

    /// Draws the list framed in `r`, one workspace a row.
    pub fn draw(&mut self, c: &mut Canvas, r: Rect) {
        frame(c, r, "Workspaces", AMBER);
        let body = Rect::new(
            r.x + 1,
            r.y + 1,
            r.width.saturating_sub(2),
            r.height.saturating_sub(2),
        );
        self.area = body;
        let height = usize::from(body.height);
        if self.sel < self.top {
            self.top = self.sel;
        } else if height > 0 && self.sel >= self.top + height {
            self.top = self.sel + 1 - height;
        }
        let name_w = self.items.iter().map(|w| cols::text(&w.name) + 1).max();
        let name_w = name_w.unwrap_or(0) as u16;
        for (n, w) in self.items.iter().enumerate().skip(self.top).take(height) {
            let y = body.y + (n - self.top) as u16;
            let bg = if n == self.sel { SEL } else { BG };
            c.fill(body.x, y, body.width, bg);
            let mut sub = Canvas::new(&mut *c.buf, Rect::new(body.x, y, body.width, 1));
            let here = w.root == self.current;
            let style = |color: Color| jj_style(color, here, bg);
            let x = body.x + 2;
            sub.put(
                x,
                y,
                &format!("{}@", w.name),
                style(bright(Color::Green, here)),
            );
            let mut x = x + name_w + 2;
            let id: String = w.change_id.chars().take(8).collect();
            let unique = (w.unique as usize).min(id.len());
            let change = style(bright(Color::Magenta, here)).add_modifier(Modifier::BOLD);
            x = sub.put(x, y, &id[..unique], change);
            x = sub.put(x, y, &id[unique..], style(Color::DarkGray));
            let summary = w.description.lines().next().unwrap_or("");
            let (text, look) = match summary {
                "" => ("(no description set)", style(Color::Yellow)),
                s => (s, style(Color::Reset)),
            };
            sub.put(x + 1, y, text, look);
        }
    }
}

/// A rounded frame around `r`, titled.
pub(super) fn frame(c: &mut Canvas, r: Rect, title: &str, color: Color) -> u16 {
    if r.width < 4 || r.height < 2 {
        return r.x;
    }
    let line = theme::fg(color).bg(BG);
    let (right, bottom) = (r.right() - 1, r.bottom() - 1);
    let across = "─".repeat(usize::from(r.width - 2));
    c.put(r.x, r.y, &format!("╭{across}╮"), line);
    c.put(r.x, bottom, &format!("╰{across}╯"), line);
    for y in r.y + 1..bottom {
        c.put(r.x, y, "│", line);
        c.put(right, y, "│", line);
    }
    c.put(r.x + 2, r.y, &format!(" {title} "), theme::bold(FG).bg(BG))
}

/// Shows the workspaces on their own until one is picked. `None` when none was.
pub fn pick(items: Vec<WorkspaceInfo>, current: &Path) -> anyhow::Result<Option<PathBuf>> {
    let mut list = Workspaces::new(items, current);
    let mut term = super::term::Term::start();
    let picked = loop {
        term.terminal.draw(|f| {
            let area = f.area();
            list.draw(&mut Canvas::new(f.buffer_mut(), area), area);
        })?;
        let read = event::read();
        let outcome = match read? {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                list.key(super::term::plain(key))
            }
            Event::Mouse(ev) => list.mouse(ev),
            _ => Outcome::None,
        };
        match outcome {
            Outcome::None => {}
            Outcome::Close => break None,
            Outcome::Pick(root) => break Some(root),
        }
    };
    term.stop();
    Ok(picked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;

    fn info(name: &str) -> WorkspaceInfo {
        WorkspaceInfo {
            name: name.into(),
            root: PathBuf::from(format!("/ws/{name}")),
            change_id: "abcdefgh".into(),
            unique: 2,
            description: String::new(),
        }
    }

    fn press(w: &mut Workspaces, code: KeyCode) -> Outcome {
        w.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn it_starts_on_the_current_workspace_and_enter_picks_another() {
        let items = vec![info("default"), info("agent-1"), info("agent-2")];
        let mut w = Workspaces::new(items, Path::new("/ws/agent-1"));
        assert!(matches!(press(&mut w, KeyCode::Enter), Outcome::Close));
        press(&mut w, KeyCode::Char('j'));
        press(&mut w, KeyCode::Char('j'));
        match press(&mut w, KeyCode::Enter) {
            Outcome::Pick(root) => assert_eq!(root, PathBuf::from("/ws/agent-2")),
            _ => panic!("expected a pick"),
        }
    }
}
