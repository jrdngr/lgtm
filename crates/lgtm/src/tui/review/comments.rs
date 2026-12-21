//! Comments for the agent: `c` writes one under the cursor's row, numbered C1, C2, …; the
//! agent reads them with `lgtm agent review comments` and marks them done, which hides them. `d` deletes one.

use lgtm_core::diff::RowKind;
use lgtm_core::jj::FileDiff;
use lgtm_core::review::comments::{self as core, RowText};
use lgtm_core::store::{AgentComment, Store};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::Review;
use super::rows::{Line, NoteKey, Notes};
use super::undo::Step;
use super::wrap::wrap;
use crate::tui::field::{Field, Typed};

/// A comment being written under a row.
pub struct Input {
    file: usize,
    hunk: usize,
    row: usize,
    /// The first row of a comment on a range, as (hunk, row).
    start: Option<(usize, usize)>,
    /// Whether this edits comment `number` rather than writing a new one.
    editing: bool,
    number: i64,
    /// The comment's file and code when it was started, which find its rows again after the
    /// files change.
    about: AgentComment,
    pub field: Field,
}

/// A comment's file and its first and last (hunk, row).
pub type CommentedRows = (usize, (usize, usize), (usize, usize));

/// A comment, and the file, hunk and row it's on now. `None` when its code is gone.
pub type Placed = (AgentComment, Option<(usize, usize, usize)>);

/// Where `c` is in `files`: its file, then the hunk and row [`core::place`] finds.
pub fn place(files: &[FileDiff], c: &AgentComment) -> Option<(usize, usize, usize)> {
    let (f, file) = files
        .iter()
        .enumerate()
        .find(|(_, d)| d.path == c.path || d.old_path.as_deref() == Some(&c.path))?;
    let (h, r) = core::place(rows(file), c)?;
    Some((f, h, r))
}

/// A file's rows by hunk and row, as placing and listing comments see them.
pub fn rows(file: &FileDiff) -> impl Iterator<Item = ((usize, usize), RowText<'_>)> + Clone {
    file.hunks.iter().enumerate().flat_map(|(h, hunk)| {
        hunk.rows.iter().enumerate().map(move |(i, r)| {
            let text = RowText {
                kind: r.kind,
                old_line: r.old_line,
                new_line: r.new_line,
                text: &r.text,
            };
            ((h, i), text)
        })
    })
}

impl Review {
    /// Reads the open comments on the review's files from the store.
    pub fn load_comments(&mut self, store: &Store) {
        if let Some(input) = self.homeless.take() {
            self.keep_homeless(store, input);
        }
        let mut paths: Vec<&str> = Vec::new();
        for f in &self.files {
            paths.push(&f.path);
            paths.extend(f.old_path.as_deref());
        }
        match store.agent_comments_for_paths(&paths) {
            Ok(found) => {
                self.comments = found
                    .into_iter()
                    .map(|c| {
                        let at = place(&self.files, &c);
                        (c, at)
                    })
                    .filter(|(c, at)| core::shows_in(c, &self.revset, self.kind_at(*at)))
                    .collect();
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        self.relayout();
    }

    /// The kind of the row at `at`.
    fn kind_at(&self, at: Option<(usize, usize, usize)>) -> Option<RowKind> {
        at.map(|(f, h, r)| self.files[f].hunks[h].rows[r].kind)
    }

    pub fn typing(&self) -> bool {
        self.input.is_some() || self.cmd.is_some() || self.confirm.is_some()
    }

    /// The notes under rows and at the tops of files, for the layout.
    pub(super) fn notes(&self) -> Notes {
        let mut notes = Notes::default();
        let editing = self.input.as_ref().filter(|i| i.editing).map(|i| i.number);
        for (c, at) in self
            .comments
            .iter()
            .filter(|(c, _)| self.shown(c) && Some(c.number) != editing)
        {
            let note = (NoteKey::Comment(c.number), self.comment_lines(c).len());
            match *at {
                Some(at) => notes.at_row.entry(at).or_default().push(note),
                None => {
                    let file = self
                        .files
                        .iter()
                        .position(|f| f.path == c.path || f.old_path.as_deref() == Some(&c.path));
                    if let Some(f) = file {
                        notes.at_file.entry(f).or_default().push(note);
                    }
                }
            }
        }
        self.thread_notes(&mut notes);
        if let Some(i) = &self.input {
            notes
                .at_row
                .entry((i.file, i.hunk, i.row))
                .or_default()
                .push((NoteKey::Input, self.input_lines().len() + 2));
        }
        notes
    }

    /// A comment's body wrapped to the diff, beside its number.
    pub(super) fn comment_lines(&self, c: &AgentComment) -> Vec<String> {
        let id = format!("C{} ", c.number).len() + c.author.as_ref().map_or(0, |b| b.len() + 2);
        wrap(&c.body, self.width.saturating_sub(5 + id))
    }

    /// How wide the comment being written wraps, inside its box with room for the cursor.
    fn input_width(&self) -> usize {
        self.width.saturating_sub(9).max(4)
    }

    /// The comment being written, wrapped inside its box.
    pub(super) fn input_lines(&self) -> Vec<String> {
        let Some(i) = &self.input else {
            return vec![String::new()];
        };
        let chars: Vec<char> = i.field.text().chars().collect();
        i.field
            .lines(self.input_width())
            .into_iter()
            .map(|r| chars[r].iter().collect())
            .collect()
    }

    /// The cursor's line and column in [`Self::input_lines`].
    pub(super) fn input_cursor(&self) -> (usize, usize) {
        self.input
            .as_ref()
            .map_or((0, 0), |i| i.field.spot(self.input_width()))
    }

    /// Puts the cursor in the comment being written at its line `line` and column `col`.
    pub(super) fn click_input(&mut self, line: usize, col: usize) {
        let width = self.input_width();
        if let Some(i) = self.input.as_mut() {
            i.field.place(width, line, col);
        }
    }

    /// How many open comments a file has: the agent's, and its PR threads while they show.
    pub(super) fn open_comments(&self, file: usize) -> usize {
        let path = &self.files[file].path;
        let comments = self
            .comments
            .iter()
            .filter(|(c, _)| &c.path == path && !c.done)
            .count();
        let threads = if self.hide_pr {
            0
        } else {
            self.threads.iter().filter(|t| t.file == file).count()
        };
        comments + threads
    }

    /// How many of a file's comments are resolved, while resolved ones show; else none.
    pub(super) fn resolved_comments(&self, file: usize) -> usize {
        if !self.show_resolved {
            return 0;
        }
        let path = &self.files[file].path;
        self.comments
            .iter()
            .filter(|(c, _)| &c.path == path && c.done)
            .count()
    }

    pub(super) fn comment(&self, number: i64) -> Option<&AgentComment> {
        self.comments
            .iter()
            .map(|(c, _)| c)
            .find(|c| c.number == number)
    }

    /// The rows the comment being written is on, else those of the comment the cursor is on,
    /// as their file and first and last (hunk, row).
    pub(super) fn commented_rows(&self) -> Option<CommentedRows> {
        if let Some(i) = &self.input {
            return Some((i.file, i.start.unwrap_or((i.hunk, i.row)), (i.hunk, i.row)));
        }
        let Some(Line::Note {
            key: NoteKey::Comment(number),
            ..
        }) = self.current()
        else {
            return None;
        };
        let (c, (file, hunk, row)) = self
            .comments
            .iter()
            .find_map(|(c, at)| Some((c, (*at)?)).filter(|(c, _)| c.number == number))?;
        let start = core::start_of(c)
            .and_then(|s| core::place(rows(&self.files[file]), &s))
            .filter(|&s| s <= (hunk, row))
            .unwrap_or((hunk, row));
        Some((file, start, (hunk, row)))
    }

    pub(super) fn input_number(&self) -> i64 {
        self.input.as_ref().map_or(0, |i| i.number)
    }

    /// Starts a comment under the cursor's row, or the selection's last row for a comment on
    /// the selected rows.
    pub(super) fn start_comment(&mut self, store: Option<&Store>) {
        let (Some((file, first, (hunk, row))), Some(store)) = (self.selected_rows(), store) else {
            return;
        };
        let start = (first != (hunk, row)).then_some(first);
        self.anchor = None;
        match store.next_agent_comment_number() {
            Ok(number) => {
                self.input = Some(Input {
                    file,
                    hunk,
                    row,
                    start,
                    editing: false,
                    number,
                    about: self.comment_at(file, start, (hunk, row), ""),
                    field: Field::default(),
                });
                self.relayout();
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
    }

    /// Edits the comment the cursor is on, in a box where it is.
    pub(super) fn edit_comment(&mut self, number: i64) {
        let Some((c, Some((file, hunk, row)))) = self
            .comments
            .iter()
            .find(|(c, _)| c.number == number && !c.done)
        else {
            return;
        };
        self.input = Some(Input {
            file: *file,
            hunk: *hunk,
            row: *row,
            start: None,
            editing: true,
            number,
            about: c.clone(),
            field: Field::new(&c.body),
        });
        self.relayout();
    }

    /// Deletes the comment the cursor is on.
    pub(super) fn delete_comment(&mut self, store: Option<&Store>) {
        let (
            Some(Line::Note {
                key: NoteKey::Comment(number),
                ..
            }),
            Some(store),
        ) = (self.current(), store)
        else {
            return;
        };
        let deleted = self.comment(number).cloned();
        self.lingering = None;
        match store.delete_agent_comment(number) {
            Ok(()) => self.history.extend(deleted.map(Step::Deleted)),
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        self.load_comments(store);
    }

    /// Handles a key while writing a comment.
    pub(super) fn input_key(&mut self, key: KeyEvent, store: Option<&Store>) {
        let width = self.input_width();
        let Some(input) = self.input.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.input = None;
                self.relayout();
            }
            KeyCode::Enter
                if !key
                    .modifiers
                    .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
            {
                let input = self.input.take().expect("checked above");
                let body = input.field.text().trim();
                if let (false, Some(store)) = (body.is_empty(), store) {
                    let saved = if input.editing {
                        let before = self.comment(input.number).map(|c| c.body.clone());
                        store.set_agent_comment_body(input.number, body).map(|()| {
                            before.map(|before| Step::Edited {
                                number: input.number,
                                before,
                                after: body.to_string(),
                            })
                        })
                    } else {
                        store
                            .add_agent_comment(&self.comment_at(
                                input.file,
                                input.start,
                                (input.hunk, input.row),
                                body,
                            ))
                            .map(|c| Some(Step::Added(c)))
                    };
                    match saved {
                        Ok(step) => self.history.extend(step),
                        Err(e) => self.notice = Some(format!("{e:#}")),
                    }
                    self.load_comments(store);
                } else {
                    self.relayout();
                }
            }
            _ => {
                if input.field.key(key, width) == Typed::Changed {
                    self.relayout();
                }
            }
        }
    }

    /// Puts the comment being written back under its code after the files changed, or under
    /// the nearest row when its code is gone.
    pub(super) fn place_input(&mut self) {
        let Some(mut input) = self.input.take() else {
            return;
        };
        let near = |c: AgentComment| place(&self.files, &AgentComment { done: true, ..c });
        let Some((file, hunk, row)) = near(input.about.clone()) else {
            self.homeless = Some(input);
            return;
        };
        input.start = input
            .start
            .and_then(|_| near(core::start_of(&input.about)?))
            .filter(|&(f, h, r)| f == file && (h, r) < (hunk, row))
            .map(|(_, h, r)| (h, r));
        (input.file, input.hunk, input.row) = (file, hunk, row);
        self.input = Some(input);
    }

    /// Saves what was written so far of a comment whose file left the review.
    fn keep_homeless(&mut self, store: &Store, input: Input) {
        let body = input.field.text().trim();
        if body.is_empty() {
            return;
        }
        let saved = if input.editing {
            store
                .set_agent_comment_body(input.number, body)
                .map(|()| input.number)
        } else {
            let comment = AgentComment {
                body: body.to_string(),
                ..input.about.clone()
            };
            store.add_agent_comment(&comment).map(|c| c.number)
        };
        self.notice = Some(match saved {
            Ok(number) => format!("{} left the review; saved C{number}", input.about.path),
            Err(e) => format!("{e:#}"),
        });
    }

    /// A comment saying `body` on `file`'s row `end`, or on the rows from `start` to it.
    fn comment_at(
        &self,
        file: usize,
        start: Option<(usize, usize)>,
        end: (usize, usize),
        body: &str,
    ) -> AgentComment {
        let file = &self.files[file];
        let text = |h: usize, r: usize| {
            let row = &file.hunks[h].rows[r];
            RowText {
                kind: row.kind,
                old_line: row.old_line,
                new_line: row.new_line,
                text: &row.text,
            }
        };
        core::new_comment(
            &file.path,
            file.old_path.as_deref(),
            start.map(|(h, r)| text(h, r)),
            text(end.0, end.1),
            body,
            &self.revset,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lgtm_core::anchor::Side;
    use lgtm_core::diff::{FileStatus, Hunk, Row};

    fn row(kind: RowKind, old: Option<u32>, new: Option<u32>, text: &str) -> Row {
        Row {
            kind,
            old_line: old,
            new_line: new,
            text: text.into(),
        }
    }

    fn comment(side: Side, line: u32, text: &str) -> AgentComment {
        AgentComment {
            id: 0,
            number: 1,
            path: "a.rs".into(),
            side,
            line,
            line_text: text.into(),
            start: None,
            body: String::new(),
            review: String::new(),
            created_at: 0,
            done: false,
            author: None,
        }
    }

    fn diff() -> FileDiff {
        FileDiff {
            path: "a.rs".into(),
            old_path: None,
            status: FileStatus::Modified,
            binary: false,
            conflict: false,
            old_exec: false,
            new_exec: false,
            blobs: None,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 3,
                section: String::new(),
                rows: vec![
                    row(RowKind::Context, Some(1), Some(1), "}"),
                    row(RowKind::Removed, Some(2), None, "x();"),
                    row(RowKind::Added, None, Some(2), "x();"),
                    row(RowKind::Context, Some(3), Some(3), "}"),
                ],
            }],
        }
    }

    #[test]
    fn the_rows_of_a_comment_being_written_or_under_the_cursor_show_picked() {
        let store = Store::in_memory();
        let mut r = Review::new(1, crate::tui::load::Target::Revset("@".into()));
        r.loaded(Ok((vec![], vec![diff()])));
        let line_of = |r: &Review, row: usize| {
            r.lines
                .iter()
                .position(|l| matches!(*l, Line::Code { old, new, .. } if new.or(old) == Some(row)))
                .unwrap()
        };
        r.cursor = line_of(&r, 0);
        r.extend(2);
        let picked = r.picked_lines();
        r.start_comment(Some(&store));
        // The selection goes, but its rows stay picked while the comment is written.
        assert!(r.selection().is_none());
        assert_eq!(r.picked_lines(), picked);
        r.input = None;
        assert_eq!(r.picked_lines(), None);

        let mut c = comment(Side::New, 2, "x();");
        c.start = Some((1, "}".into()));
        store.add_agent_comment(&c).unwrap();
        r.load_comments(&store);
        r.cursor = r
            .lines
            .iter()
            .position(|l| matches!(l, Line::Note { .. }))
            .unwrap();
        assert_eq!(r.picked_lines(), Some(line_of(&r, 0)..=line_of(&r, 2)));
    }

    #[test]
    fn a_comment_being_written_stays_on_its_code_when_files_change() {
        let store = Store::in_memory();
        let named = |path: &str| FileDiff {
            path: path.into(),
            ..diff()
        };
        let mut r = Review::new(1, crate::tui::load::Target::Revset("@".into()));
        r.loaded(Ok((vec![], vec![named("b.rs")])));
        r.cursor = r.lines.len() - 1;
        r.start_comment(Some(&store));
        let press = |r: &mut Review, code| {
            r.key(KeyEvent::new(code, KeyModifiers::NONE), None);
        };
        press(&mut r, KeyCode::Char('x'));

        let mut short = named("b.rs");
        short.hunks[0].rows.remove(1);
        r.loaded(Ok((vec![], vec![named("a.rs"), short])));
        assert_eq!(r.commented_rows(), Some((1, (0, 2), (0, 2))));

        r.loaded(Ok((vec![], vec![named("a.rs")])));
        r.load_comments(&store);
        assert!(r.commented_rows().is_none());
        let saved = store.agent_comments_for_paths(&["b.rs"]).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!((saved[0].body.as_str(), saved[0].line), ("x", 3));
    }

    #[test]
    fn a_comment_lands_on_the_nearest_row_with_its_code_on_its_side() {
        let files = [FileDiff {
            path: "a.rs".into(),
            old_path: None,
            status: FileStatus::Modified,
            binary: false,
            conflict: false,
            old_exec: false,
            new_exec: false,
            blobs: None,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 3,
                section: String::new(),
                rows: vec![
                    row(RowKind::Context, Some(1), Some(1), "}"),
                    row(RowKind::Removed, Some(2), None, "x();"),
                    row(RowKind::Added, None, Some(2), "x();"),
                    row(RowKind::Context, Some(3), Some(3), "}"),
                ],
            }],
        }];
        assert_eq!(place(&files, &comment(Side::New, 4, "}")), Some((0, 0, 3)));
        assert_eq!(
            place(&files, &comment(Side::Old, 2, "x();")),
            Some((0, 0, 1))
        );
        assert_eq!(
            place(&files, &comment(Side::New, 2, "x();")),
            Some((0, 0, 2))
        );
        assert_eq!(place(&files, &comment(Side::New, 2, "gone();")), None);
        // Resolved, it goes on the nearest row of its side instead.
        let resolved = AgentComment {
            done: true,
            author: None,
            ..comment(Side::New, 4, "gone();")
        };
        assert_eq!(place(&files, &resolved), Some((0, 0, 3)));
    }
}
