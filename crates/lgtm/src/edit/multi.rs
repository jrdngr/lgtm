//! Several selections: running a command at each, and the commands that make, drop and pick
//! among them.

use super::buffer::{Buffer, Sel};
use super::keys::{Action, Keys, Mode};
use super::ops::Register;

impl Keys {
    /// Runs `f` at each selection in turn, first in the text first, as one undo step. With
    /// `by_line`, a selection that starts on a line an earlier one ended on is skipped.
    pub(super) fn each(
        &mut self,
        b: &mut Buffer,
        by_line: bool,
        mut f: impl FnMut(&mut Self, &mut Buffer) -> Action,
    ) -> Action {
        self.yanks.clear();
        if b.extra.is_empty() {
            return f(self, b);
        }
        self.grown.clear();
        let mark = b.undo_len();
        let before = (b.sel, b.extra.clone());
        let (mut all, main) = b.all();
        self.cursors = all.len();
        let mut action = Action::None;
        let mut last_line = None;
        for i in 0..all.len() {
            if by_line && last_line.is_some_and(|l| b.line_of(all[i].from()) <= l) {
                continue;
            }
            self.index = i;
            b.sel = all[i];
            b.extra = others(&all, i);
            b.column = None;
            let a = f(self, b);
            if a != Action::None {
                action = a;
            }
            last_line = Some(b.line_of(b.sel.to()));
            all = std::mem::take(&mut b.extra);
            all.insert(i, b.sel);
        }
        b.merge_undo(mark);
        b.undo_to(mark, before.0, before.1);
        b.set_all(all, main);
        (self.index, self.cursors) = (0, 1);
        if self.yanks.len() > 1 {
            self.register = joined(&self.yanks);
            if let Action::Copy(_) = action {
                action = Action::Copy(self.register.text.clone());
            }
        }
        self.tidy(b);
        action
    }

    /// Keeps what a selection yanked.
    pub(super) fn keep(&mut self, r: Register) {
        self.yanks.push(r.clone());
        self.register = r;
    }

    /// What pastes at the selection a command runs at: its own part of the register when
    /// there are as many parts as selections, else all of it.
    pub(super) fn part(&self) -> Register {
        let r = &self.register;
        let text = match r.parts.get(self.index) {
            Some(part) if self.cursors > 1 && r.parts.len() == self.cursors => part.clone(),
            _ => r.text.clone(),
        };
        Register {
            text,
            lines: r.lines,
            parts: vec![],
        }
    }

    /// Merges selections that overlap, or gaps at the same place while inserting.
    pub(super) fn tidy(&self, b: &mut Buffer) {
        if b.extra.is_empty() {
            return;
        }
        if self.mode != Mode::Insert {
            b.clamp();
        }
        let (all, main) = b.all();
        let mut out: Vec<Sel> = Vec::new();
        let mut new_main = 0;
        for (i, s) in all.into_iter().enumerate() {
            match out.last_mut() {
                Some(last) if s.from() <= last.to() => {
                    let (from, to) = (last.from(), last.to().max(s.to()));
                    let kept = if i == main { s } else { *last };
                    *last = if kept.head < kept.anchor {
                        Sel::new(to, from)
                    } else {
                        Sel::new(from, to)
                    };
                }
                _ => out.push(s),
            }
            if i == main {
                new_main = out.len() - 1;
            }
        }
        b.set_all(out, new_main);
    }

    /// Adds a copy of each selection on the next lines below or above where it fits. The
    /// primary's copy becomes the primary.
    pub(super) fn copy_line(&self, b: &mut Buffer, below: bool) {
        let (all, _) = b.all();
        let primary = b.sel;
        for s in all {
            let Some(copy) = copy_of(b, s, below) else {
                continue;
            };
            if s == primary {
                b.extra.push(b.sel);
                b.sel = copy;
            } else {
                b.extra.push(copy);
            }
        }
        self.tidy(b);
    }

    /// Drops the primary selection; the next one takes its place.
    pub(super) fn remove_primary(&self, b: &mut Buffer) {
        if b.extra.is_empty() {
            return;
        }
        let (mut all, main) = b.all();
        all.remove(main);
        let next = main % all.len();
        b.set_all(all, next);
    }

    /// Makes the next selection in the text the primary, or the one before.
    pub(super) fn rotate(&self, b: &mut Buffer, forward: bool) {
        let (all, main) = b.all();
        let n = all.len();
        let next = (if forward { main + 1 } else { main + n - 1 }) % n;
        b.set_all(all, next);
    }

    /// Splits each selection into its lines, without their newlines.
    pub(super) fn split_lines(&self, b: &mut Buffer) {
        let (all, main) = b.all();
        let mut out = Vec::new();
        let mut new_main = 0;
        for (i, s) in all.into_iter().enumerate() {
            if i == main {
                new_main = out.len();
            }
            let before = out.len();
            for line in b.line_of(s.from())..=b.line_of(s.to()) {
                let from = s.from().max(b.line_start(line));
                let to = (s.to() + 1).min(b.line_end(line));
                if from < to {
                    out.push(Sel::new(from, to - 1));
                }
            }
            if out.len() == before {
                out.push(s);
            }
        }
        b.set_all(out, new_main);
    }

    /// Selects the matches of `pattern` inside the selections, or with `split` the text
    /// between them.
    pub fn select_matches(&mut self, b: &mut Buffer, pattern: &str, split: bool) -> Action {
        let re = match super::search::regex(b, pattern) {
            Ok(re) => re,
            Err(_) => return Action::Notice(format!("not a pattern: {pattern}")),
        };
        let (all, main) = b.all();
        let mut out = Vec::new();
        let mut new_main = None;
        for (i, s) in all.iter().enumerate() {
            let from = s.from();
            let text = b.slice(from, s.to() + 1);
            for (a, z) in pieces(&re, &text, split) {
                if i == main && new_main.is_none() {
                    new_main = Some(out.len());
                }
                out.push(Sel::new(from + a, from + z - 1));
            }
        }
        if out.is_empty() {
            return Action::Notice(format!("no match for {pattern}"));
        }
        b.set_all(out, new_main.unwrap_or(0));
        self.tidy(b);
        Action::None
    }
}

/// The selections but the `i`th.
fn others(all: &[Sel], i: usize) -> Vec<Sel> {
    all.iter()
        .enumerate()
        .filter(|&(j, _)| j != i)
        .map(|(_, s)| *s)
        .collect()
}

/// One register of what several selections yanked: whole lines run together, else a line
/// each.
fn joined(yanks: &[Register]) -> Register {
    let lines = yanks.iter().all(|r| r.lines);
    let parts: Vec<String> = yanks.iter().map(|r| r.text.clone()).collect();
    let text = if lines {
        parts.concat()
    } else {
        parts.join("\n")
    };
    Register { text, lines, parts }
}

/// `s` moved to the nearest lines below or above where both its ends fit, by its height
/// at a time.
fn copy_of(b: &Buffer, s: Sel, below: bool) -> Option<Sel> {
    let (al, hl) = (b.line_of(s.anchor), b.line_of(s.head));
    let (ac, hc) = (s.anchor - b.line_start(al), s.head - b.line_start(hl));
    let step = al.abs_diff(hl) + 1;
    let last = b.last_line();
    let at = |line: usize, col: usize| {
        let start = b.line_start(line);
        (start + col <= b.line_end(line) && start + col <= b.last_char()).then_some(start + col)
    };
    let mut by = step;
    loop {
        let (a, h) = if below {
            (al + by, hl + by)
        } else {
            (al.checked_sub(by)?, hl.checked_sub(by)?)
        };
        if a.max(h) > last {
            return None;
        }
        if let (Some(anchor), Some(head)) = (at(a, ac), at(h, hc)) {
            return Some(Sel::new(anchor, head));
        }
        by += step;
    }
}

/// The char ranges, end excluded, of `re`'s matches in `text`, or with `split` of the
/// non-empty runs between them.
fn pieces(re: &regex::Regex, text: &str, split: bool) -> Vec<(usize, usize)> {
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let char_at = |byte: usize| starts.partition_point(|&s| s < byte);
    let len = starts.len();
    let mut out = Vec::new();
    let mut prev = 0;
    for m in re.find_iter(text) {
        let (a, z) = (char_at(m.start()), char_at(m.end()));
        if split {
            if a > prev {
                out.push((prev, a));
            }
            prev = z;
        } else if a < z {
            out.push((a, z));
        }
    }
    if split && prev < len {
        out.push((prev, len));
    }
    out
}
