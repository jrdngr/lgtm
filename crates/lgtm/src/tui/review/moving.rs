//! Moving through the diff: by lines, hunks, files and comments, and sideways.

use std::collections::HashSet;

use lgtm_core::diff::RowKind;
use lgtm_tui_kit::cols;

use super::Review;
use super::draw::{CODE_X, NUM};
use super::rows::{self, Line};

impl Review {
    /// Moves the cursor to the next or previous line `is` accepts.
    pub(super) fn jump(&mut self, forward: bool, is: impl Fn(&Line) -> bool) {
        let found = if forward {
            self.lines
                .iter()
                .skip(self.cursor + 1)
                .position(&is)
                .map(|i| self.cursor + 1 + i)
        } else {
            self.lines[..self.cursor].iter().rposition(&is)
        };
        if let Some(i) = found {
            self.cursor = i;
        }
    }

    /// Moves to the first line of the next or previous comment or PR thread, wrapping around.
    pub(super) fn next_comment(&mut self, forward: bool) {
        let starts: Vec<usize> = (0..self.lines.len())
            .filter(|&i| {
                matches!(
                    self.lines[i],
                    Line::Note {
                        key: rows::NoteKey::Comment(_) | rows::NoteKey::Thread(_),
                        part: 0,
                        ..
                    }
                )
            })
            .collect();
        let next = if forward {
            starts.iter().find(|&&i| i > self.cursor).or(starts.first())
        } else {
            starts
                .iter()
                .rev()
                .find(|&&i| i < self.cursor)
                .or(starts.last())
        };
        if let Some(&i) = next {
            self.cursor = i;
        }
    }

    /// Moves to the next or previous file's header.
    pub(super) fn jump_file(&mut self, forward: bool) {
        self.jump(forward, |l| matches!(l, Line::File(_)));
        self.snap = Some(self.cursor);
    }

    /// Columns of code a line shows: one side's in split view.
    pub(super) fn code_width(&self) -> usize {
        if self.split {
            (self.width.saturating_sub(3) / 2).saturating_sub(NUM as usize + 1)
        } else {
            self.width.saturating_sub(CODE_X as usize)
        }
        .max(4)
    }

    /// Scrolls code `n` columns sideways, no further than the widest row needs.
    pub(super) fn scroll_side(&mut self, n: isize) {
        if self.wrap {
            return;
        }
        let widest = self
            .lines
            .iter()
            .filter_map(|l| match *l {
                Line::Code {
                    file,
                    hunk,
                    old,
                    new,
                    ..
                } => Some((file, hunk, [old, new])),
                _ => None,
            })
            .flat_map(|(f, h, rows)| {
                let hunk = &self.files[f].hunks[h];
                rows.into_iter()
                    .flatten()
                    .map(move |r| hunk.rows[r].text.chars().map(cols::of).sum::<usize>())
            })
            .max()
            .unwrap_or(0);
        let most = widest.saturating_sub(self.code_width()) as isize;
        self.left = (self.left as isize + n).clamp(0, most.max(0)) as usize;
    }

    pub(super) fn by(&mut self, n: isize) {
        let last = self.lines.len().saturating_sub(1) as isize;
        self.cursor = (self.cursor as isize + n).clamp(0, last.max(0)) as usize;
        if matches!(self.lines.get(self.cursor), Some(Line::Gap(_))) {
            self.cursor = (self.cursor as isize + n.signum()).clamp(0, last) as usize;
        }
    }

    /// The hunk `line` is in. A file with one hunk has no divider, so its header stands for it.
    pub(super) fn hunk_at(&self, line: Line) -> Option<usize> {
        line.hunk().or(match line {
            Line::File(f) if self.files[f].hunks.len() == 1 => Some(0),
            _ => None,
        })
    }

    /// Where each hunk starts on screen: its first changed line. Folded files have none.
    pub(super) fn hunk_starts(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (i, &line) in self.lines.iter().enumerate() {
            let start = match line {
                Line::Code {
                    file,
                    hunk,
                    old,
                    new,
                    ..
                } => {
                    let rows = &self.files[file].hunks[hunk].rows;
                    let changed = [old, new]
                        .into_iter()
                        .flatten()
                        .any(|r| rows[r].kind != RowKind::Context);
                    changed.then_some((file, hunk))
                }
                Line::Gap(_) | Line::File(_) | Line::Hunk(..) | Line::Note { .. } => None,
            };
            if let Some(key) = start
                && seen.insert(key)
            {
                out.push(i);
            }
        }
        out
    }

    /// Scrolls the diff `n` lines, the cursor moving with it to stay where it is on screen.
    /// Once the view can't scroll further the cursor keeps going, to the first or last line.
    pub(super) fn scroll(&mut self, n: isize) {
        let max_top = self.lines.len().saturating_sub(self.height);
        self.top = (self.top as isize + n).clamp(0, max_top as isize) as usize;
        let last = self.lines.len().saturating_sub(1);
        self.cursor = (self.cursor as isize + n).clamp(0, last as isize) as usize;
    }
}
