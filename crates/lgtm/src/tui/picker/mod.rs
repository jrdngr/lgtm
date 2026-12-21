//! Picking what to review from the jj log: one commit, a range picked with `J` and `K`, or
//! snapshots, which `v` shows under every change.

mod draw;
#[cfg(test)]
mod tests;

use lgtm_core::jj::LogRow;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use super::load::Target;
use super::motions;
use super::versions::Versions;

pub enum Outcome {
    None,
    Open(Target),
    /// Load the versions of these changes.
    Versions(Vec<String>),
}

/// A line of the picker: a row of the log, or the `j`th snapshot shown under the `k`th
/// change's row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Row(usize),
    Version(usize, usize),
}

#[derive(Default)]
pub struct Picker {
    rows: Vec<LogRow>,
    error: Option<String>,
    /// Index into `rows`, always a commit's row once there is one. With the cursor on a
    /// snapshot, its change's row.
    sel: usize,
    /// The other end of a range, set with Space.
    anchor: Option<usize>,
    top: usize,
    /// Every change's snapshots, under its row, while they're open.
    snapshots: Option<Vec<Versions>>,
    /// The snapshot the cursor is on, by its change and place among the shown ones.
    on: Option<(String, usize)>,
    /// Where the log was last drawn, for the mouse.
    area: Rect,
    /// The last click's line and when, to tell a double click.
    clicked: Option<(Item, std::time::Instant)>,
    /// The next log puts the cursor on the working copy, as after making a new change.
    pub to_working_copy: bool,
    /// Whether the log is git's, which keeps no snapshots and whose commits lgtm doesn't edit.
    pub git: bool,
}

/// Two clicks on a line within this make a double click.
pub(crate) const DOUBLE_CLICK: std::time::Duration = std::time::Duration::from_millis(400);

impl Picker {
    pub fn loaded(&mut self, result: anyhow::Result<Vec<LogRow>>) {
        match result {
            Ok(rows) => {
                let id_at = |rows: &[LogRow], i: Option<usize>| {
                    Some(rows.get(i?)?.commit.as_ref()?.change_id.clone())
                };
                let (sel, anchor) = (
                    id_at(&self.rows, Some(self.sel)),
                    id_at(&self.rows, self.anchor),
                );
                self.rows = rows;
                self.error = None;
                let find = |id: Option<String>| {
                    let id = id?;
                    self.rows
                        .iter()
                        .position(|r| r.commit.as_ref().is_some_and(|c| c.change_id == id))
                };
                let working_copy = std::mem::take(&mut self.to_working_copy)
                    .then(|| {
                        self.rows
                            .iter()
                            .position(|r| r.commit.as_ref().is_some_and(|c| c.working_copy))
                    })
                    .flatten();
                self.sel = working_copy
                    .or_else(|| find(sel))
                    .or_else(|| self.commits().first().copied())
                    .unwrap_or(0);
                self.anchor = find(anchor);
                if let Some(old) = self.snapshots.take() {
                    self.snapshots = Some(self.all_versions(old));
                }
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// A change's versions for every commit row, keeping those already loaded.
    fn all_versions(&self, mut old: Vec<Versions>) -> Vec<Versions> {
        self.commits()
            .into_iter()
            .filter_map(|i| {
                let rev = self.id(i)?;
                let mut v = match old.iter().position(|v| v.rev() == rev) {
                    Some(k) => old.swap_remove(k),
                    None => Versions::new(i, rev),
                };
                v.row = i;
                Some(v)
            })
            .collect()
    }

    /// The indexes of commits' rows.
    fn commits(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.commit.is_some())
            .map(|(i, _)| i)
            .collect()
    }

    /// The selected rows, newest first.
    fn range(&self) -> (usize, usize) {
        let a = self.anchor.unwrap_or(self.sel);
        (a.min(self.sel), a.max(self.sel))
    }

    /// How a review names the row's commit: by its name when it has one, else as jj tells it
    /// apart.
    fn id(&self, i: usize) -> Option<String> {
        let c = self.rows.get(i)?.commit.as_ref()?;
        if let Some(name) = &c.name {
            return Some(name.clone());
        }
        Some(if c.divergent {
            c.commit_id.clone()
        } else {
            c.change_id.clone()
        })
    }

    /// The changes whose versions are open.
    pub fn versions_revs(&self) -> Vec<String> {
        self.snapshots
            .iter()
            .flatten()
            .map(|v| v.rev().to_string())
            .collect()
    }

    /// Takes the versions of the change `rev`, each with its label.
    pub fn versions_loaded(
        &mut self,
        rev: &str,
        result: anyhow::Result<Vec<(lgtm_core::jj::Version, Option<String>)>>,
    ) {
        let Some(v) = self.snapshots.iter_mut().flatten().find(|v| v.rev() == rev) else {
            return;
        };
        match result {
            Ok(list) => {
                v.error = None;
                v.loaded(list);
            }
            Err(e) => v.error = Some(format!("{e:#}")),
        }
        // The cursor's snapshot may be gone.
        if self.on.as_ref().is_some_and(|(r, _)| r == rev) {
            self.on = None;
        }
    }

    /// The revset for the selection: the commit, or the range from its oldest to its newest.
    fn revset(&self) -> Option<String> {
        let (newest, oldest) = self.range();
        let (newest, oldest) = (self.id(newest)?, self.id(oldest)?);
        Some(if newest == oldest {
            newest
        } else {
            format!("{oldest}::{newest}")
        })
    }

    /// Clears the range and puts the cursor on the commit `id`, when the log has it.
    /// The working copy's commit id, once the log is loaded.
    pub fn working_copy_id(&self) -> Option<String> {
        self.rows
            .iter()
            .filter_map(|r| r.commit.as_ref())
            .find(|c| c.working_copy)
            .map(|c| c.commit_id.clone())
    }

    pub fn focus(&mut self, id: &str) {
        self.clear_ranges();
        let at = self
            .rows
            .iter()
            .position(|r| r.commit.as_ref().is_some_and(|c| c.commit_id == id));
        if let Some(i) = at {
            self.go(Item::Row(i));
        }
    }

    /// The versions of the change the cursor's on a snapshot of.
    fn on_versions(&mut self) -> Option<(&mut Versions, usize)> {
        let (rev, j) = self.on.clone()?;
        let v = self
            .snapshots
            .iter_mut()
            .flatten()
            .find(|v| v.rev() == rev)?;
        Some((v, j))
    }

    /// Clears every range, of rows and of snapshots.
    fn clear_ranges(&mut self) {
        self.anchor = None;
        self.snapshots
            .iter_mut()
            .flatten()
            .for_each(Versions::clear_anchor);
    }

    pub fn anchored(&self) -> bool {
        self.anchor.is_some() || self.snapshots.iter().flatten().any(Versions::anchored)
    }

    /// Moves the cursor to `item`. A snapshot range ends when the cursor leaves its change.
    fn go(&mut self, item: Item) {
        let left = self.on.as_ref().map(|(rev, _)| rev.clone());
        match item {
            Item::Row(i) => {
                self.sel = i;
                self.on = None;
            }
            Item::Version(k, j) => {
                let Some(v) = self.snapshots.as_mut().and_then(|s| s.get_mut(k)) else {
                    return;
                };
                v.select(j);
                self.sel = v.row;
                self.on = Some((v.rev().to_string(), j));
            }
        }
        let now = self.on.as_ref().map(|(rev, _)| rev);
        if left.is_some() && left.as_ref() != now {
            self.snapshots
                .iter_mut()
                .flatten()
                .for_each(Versions::clear_anchor);
        }
    }

    fn step(&mut self, down: bool) {
        let (items, cursor) = self.items();
        let is_line = |item: &Item| match *item {
            Item::Row(i) => self.rows[i].commit.is_some(),
            Item::Version(..) => true,
        };
        let next = if down {
            items[cursor + 1..].iter().find(|it| is_line(it))
        } else {
            items[..cursor].iter().rev().find(|it| is_line(it))
        };
        if let Some(&item) = next {
            self.go(item);
        }
    }

    /// Opens every change's snapshots, or closes them.
    fn toggle_snapshots(&mut self) -> Outcome {
        if self.snapshots.take().is_some() {
            self.on = None;
            return Outcome::None;
        }
        self.anchor = None;
        self.snapshots = Some(self.all_versions(vec![]));
        Outcome::Versions(self.versions_revs())
    }

    /// Shows every version in each change's evolog, or only the labeled ones.
    fn toggle_all(&mut self) {
        let Some(list) = self.snapshots.as_mut() else {
            return;
        };
        let all = !list.first().is_some_and(|v| v.all);
        list.iter_mut().for_each(|v| v.set_all(all));
        let at = self.on_versions().and_then(|(v, _)| v.at());
        self.on = at.and_then(|j| Some((self.on.take()?.0, j)));
    }

    /// Starts a range where the cursor is, if there's none yet, and moves its other end.
    fn extend(&mut self, down: bool) {
        let unanchored = self.anchor.is_none();
        match self.on_versions() {
            Some((v, _)) => {
                if !v.anchored() {
                    v.toggle_anchor();
                }
                self.anchor = None;
            }
            None if unanchored => {
                self.clear_ranges();
                self.anchor = Some(self.sel);
            }
            None => {}
        }
        self.step(down);
    }

    /// What the jj menu acts on: the cursor's commit, the picked range, and the cursor
    /// commit's description. `None` before the log loads.
    pub fn motion_target(&self) -> Option<motions::Target> {
        Some(motions::Target {
            cursor: self.id(self.sel)?,
            picked: self.revset()?,
            description: self
                .rows
                .get(self.sel)?
                .commit
                .as_ref()?
                .description
                .clone(),
        })
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        match key.code {
            KeyCode::Char('v') if !self.git => return self.toggle_snapshots(),
            KeyCode::Char('a') if !self.git => self.toggle_all(),
            KeyCode::Char('j') | KeyCode::Down => self.step(true),
            KeyCode::Char('k') | KeyCode::Up => self.step(false),
            KeyCode::Char(c @ ('J' | 'K')) => self.extend(c == 'J'),
            KeyCode::Esc if self.anchored() => self.clear_ranges(),
            KeyCode::Esc => {
                if self.snapshots.is_some() {
                    return self.toggle_snapshots();
                }
            }
            KeyCode::Enter => {
                let target = match self.on_versions() {
                    Some((v, _)) => v.open(),
                    None => self.revset().map(Target::Revset),
                };
                if let Some(t) = target {
                    return Outcome::Open(t);
                }
            }
            _ => {}
        }
        Outcome::None
    }

    /// Whether `(x, y)` is in the log as last drawn.
    pub fn contains(&self, x: u16, y: u16) -> bool {
        self.area.contains(ratatui::layout::Position { x, y })
    }

    /// A click puts the cursor on the item at row `y`, and a second click on it opens it as
    /// Enter does.
    pub fn click(&mut self, y: u16) -> Outcome {
        let (lines, _) = self.lines();
        let at = self.top + y.saturating_sub(self.area.y + 1) as usize;
        let Some(&(item, _)) = lines.get(at) else {
            return Outcome::None;
        };
        if matches!(item, Item::Row(i) if self.rows[i].commit.is_none()) {
            return Outcome::None;
        }
        let now = std::time::Instant::now();
        let double = self
            .clicked
            .is_some_and(|(was, when)| was == item && now - when < DOUBLE_CLICK);
        self.clicked = (!double).then_some((item, now));
        self.clear_ranges();
        self.go(item);
        if double {
            return self.key(KeyEvent::from(KeyCode::Enter));
        }
        Outcome::None
    }

    /// The wheel moves the cursor.
    pub fn scroll(&mut self, down: bool) {
        self.step(down);
    }

    /// The picker's lines, and which one the cursor is on.
    fn items(&self) -> (Vec<Item>, usize) {
        let mut items = Vec::new();
        let (mut row, mut on) = (0, None);
        let list = self.snapshots.as_deref().unwrap_or_default();
        for i in 0..self.rows.len() {
            if i == self.sel {
                row = items.len();
            }
            items.push(Item::Row(i));
            for (k, v) in list.iter().enumerate().filter(|(_, v)| v.row == i) {
                for j in 0..v.shown().len() {
                    if self
                        .on
                        .as_ref()
                        .is_some_and(|(r, at)| r == v.rev() && *at == j)
                    {
                        on = Some(items.len());
                    }
                    items.push(Item::Version(k, j));
                }
            }
        }
        (items, on.unwrap_or(row))
    }

    /// The picker's screen lines, each an item and which of its lines it is, and the first
    /// line of the cursor's item. A commit takes two lines, like jj's: its change, then its
    /// description.
    fn lines(&self) -> (Vec<(Item, u8)>, usize) {
        let (items, cursor) = self.items();
        let mut lines = Vec::with_capacity(items.len() * 2);
        let mut at = 0;
        for (n, item) in items.into_iter().enumerate() {
            if n == cursor {
                at = lines.len();
            }
            lines.push((item, 0));
            if matches!(item, Item::Row(i) if self.rows[i].commit.is_some()) {
                lines.push((item, 1));
            }
        }
        (lines, at)
    }
}

/// jj's look for a field of a commit's lines: bold on the working copy.
pub(super) fn jj_style(color: Color, working_copy: bool, bg: Color) -> Style {
    let style = Style::new().fg(color).bg(bg);
    match working_copy {
        true => style.add_modifier(Modifier::BOLD),
        false => style,
    }
}

/// The bright form of an ANSI color, which jj uses on the working copy.
pub(super) fn bright(color: Color, working_copy: bool) -> Color {
    match (color, working_copy) {
        (Color::Magenta, true) => Color::LightMagenta,
        (Color::Green, true) => Color::LightGreen,
        (Color::Cyan, true) => Color::LightCyan,
        (color, _) => color,
    }
}
