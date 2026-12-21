//! The file tree's keys, clicks and wheel.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{FileTree, Outcome, Row};

impl FileTree {
    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let searching = !self.query.trim().is_empty();
        match key.code {
            KeyCode::Down => self.step(1),
            KeyCode::Up => self.step(-1),
            KeyCode::Char('n' | 'j') if ctrl => self.step(1),
            KeyCode::Char('p' | 'k') if ctrl => self.step(-1),
            KeyCode::PageDown => self.step(20),
            KeyCode::PageUp => self.step(-20),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.step(isize::MAX / 2),
            KeyCode::Enter => match self.rows.get(self.sel).cloned() {
                Some(Row::File { path, .. }) => return Outcome::Open(path),
                Some(Row::Dir { path, open, .. }) if !searching => self.set_open(&path, !open),
                _ => {}
            },
            KeyCode::Right if !searching => {
                if let Some(Row::Dir {
                    path, open: false, ..
                }) = self.rows.get(self.sel).cloned()
                {
                    self.set_open(&path, true);
                }
            }
            KeyCode::Left if !searching => match self.rows.get(self.sel).cloned() {
                Some(Row::Dir {
                    path, open: true, ..
                }) => self.set_open(&path, false),
                Some(row) => self.go_to_parent(&row),
                None => {}
            },
            KeyCode::Esc => self.set_query(String::new()),
            KeyCode::Backspace => {
                let mut q = self.query.clone();
                q.pop();
                self.set_query(q);
            }
            KeyCode::Char(c) if !ctrl => {
                let q = format!("{}{c}", self.query);
                self.set_query(q);
            }
            _ => {}
        }
        Outcome::None
    }

    pub(super) fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1) as isize;
        self.sel = (self.sel as isize + by).clamp(0, last.max(0)) as usize;
    }

    /// Scrolls the rows by `n` without moving the cursor.
    pub fn scroll(&mut self, n: isize) {
        let max = self.rows.len().saturating_sub(self.area.height as usize);
        self.top = (self.top as isize + n).clamp(0, max as isize) as usize;
    }

    /// Whether the rows were last drawn over the cell at `x`, `y`.
    pub fn contains(&self, x: u16, y: u16) -> bool {
        self.area.contains(ratatui::layout::Position::new(x, y))
    }

    /// A click on the screen row `y`: opens a file, or opens or closes a folder.
    pub fn click(&mut self, y: u16) -> Outcome {
        let Some(n) = y.checked_sub(self.area.y) else {
            return Outcome::None;
        };
        let i = self.top + n as usize;
        if i >= self.rows.len() {
            return Outcome::None;
        }
        self.sel = i;
        // The click's row stays where it was clicked.
        self.drawn_sel = Some(i);
        match self.rows[i].clone() {
            Row::File { path, .. } => Outcome::Open(path),
            Row::Dir { path, open, .. } => {
                if self.query.trim().is_empty() {
                    let top = self.top;
                    self.set_open(&path, !open);
                    self.top = top;
                    self.drawn_sel = Some(self.sel);
                }
                Outcome::None
            }
        }
    }

    /// Moves the cursor to the folder that holds `row`.
    pub(super) fn go_to_parent(&mut self, row: &Row) {
        let depth = match row {
            Row::Dir { depth, .. } | Row::File { depth, .. } => *depth,
        };
        if depth == 0 {
            return;
        }
        let above = self.rows[..self.sel]
            .iter()
            .rposition(|r| matches!(r, Row::Dir { depth: d, .. } if *d < depth));
        if let Some(i) = above {
            self.sel = i;
        }
    }
}
