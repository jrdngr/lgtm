//! An open file: its text, its selection, what's on disk, and its undo history.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use ropey::Rope;

/// A selection: the chars from `anchor` to `head`, both included. `head` is the cursor. In
/// insert mode `head` is the gap typing goes into, before that char.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn point(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }

    /// Whether char `i` is in the selection in insert mode, where `head` is a gap: the chars
    /// from the anchor up to the gap, or from the gap through the anchor. One with its anchor
    /// on the gap is only the gap.
    pub fn holds_while_inserting(&self, i: usize) -> bool {
        if self.head > self.anchor {
            (self.anchor..self.head).contains(&i)
        } else {
            self.head < self.anchor && (self.head..=self.anchor).contains(&i)
        }
    }
}

#[derive(Clone)]
struct State {
    text: Rope,
    sel: Sel,
    extra: Vec<Sel>,
}

/// Where position `p` goes when `len` chars go in at `at`.
fn shift_in(p: usize, at: usize, len: usize) -> usize {
    if p >= at { p + len } else { p }
}

/// Where position `p` goes when chars `from..to` come out.
fn shift_out(p: usize, from: usize, to: usize) -> usize {
    if p >= to {
        p - (to - from)
    } else {
        p.min(from)
    }
}

/// An edit: chars `from..to` became `len` chars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub from: usize,
    pub to: usize,
    pub len: usize,
}

impl Change {
    /// Where position `p` goes: on past the edit, or to its start from inside what went.
    pub fn map(&self, p: usize) -> usize {
        if p < self.from {
            p
        } else if p >= self.to {
            p - (self.to - self.from) + self.len
        } else {
            self.from
        }
    }
}

/// The change from `old` to `new`, as one edit between what they start and end with.
pub fn diff(old: &Rope, new: &Rope) -> Change {
    let same =
        |a: ropey::iter::Chars, b: ropey::iter::Chars| a.zip(b).take_while(|(x, y)| x == y).count();
    let from = same(old.chars(), new.chars());
    let most = old.len_chars().min(new.len_chars()) - from;
    let back = same(
        old.chars_at(old.len_chars()).reversed(),
        new.chars_at(new.len_chars()).reversed(),
    )
    .min(most);
    Change {
        from,
        to: old.len_chars() - back,
        len: new.len_chars() - back - from,
    }
}

pub struct Buffer {
    pub text: Rope,
    /// The primary selection.
    pub sel: Sel,
    /// The other selections, when there are several. Edits move them along with the text.
    pub extra: Vec<Sel>,
    /// Where the file is.
    pub path: PathBuf,
    /// Its path in the workspace.
    pub name: String,
    /// The text as last read from or written to disk.
    saved: Rope,
    /// Bumps on every change to the text, for what's derived from it.
    pub version: u64,
    undo: Vec<State>,
    redo: Vec<State>,
    /// What the next edit does to the history first.
    due: Due,
    /// The column `j` and `k` keep to across shorter lines.
    pub column: Option<usize>,
    /// The file's time and size when last read or written, to notice other writes.
    stamp: Option<(SystemTime, u64)>,
    /// The file at `@-`, for the diff gutter and the change keys: `None` until it's read. A
    /// file not there is empty.
    pub base: Option<Arc<str>>,
    /// The edits since `take_changes`, for positions kept outside the buffer.
    changes: Vec<Change>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Due {
    #[default]
    Nothing,
    /// A checkpoint, after undo or redo while inserting.
    Checkpoint,
    /// Clearing redo, after a checkpoint that kept it.
    ClearRedo,
}

/// When the file at `path` last changed, and its size.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Buffer {
    /// The file at `path`, `name` in the workspace, or an empty one when there's none yet.
    pub fn open(path: &Path, name: &str) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        Ok(Self::with_text(path, name, &text))
    }

    pub fn with_text(path: &Path, name: &str, text: &str) -> Self {
        let text = Rope::from_str(text);
        Self {
            saved: text.clone(),
            text,
            sel: Sel::default(),
            extra: vec![],
            path: path.to_path_buf(),
            name: name.to_string(),
            version: 0,
            undo: vec![],
            redo: vec![],
            due: Due::Nothing,
            column: None,
            stamp: stamp(path),
            base: None,
            changes: vec![],
        }
    }

    /// Whether the text differs from what's on disk.
    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::io::BufWriter::new(std::fs::File::create(&self.path)?);
        self.text.write_to(&mut file)?;
        std::io::Write::flush(&mut file)?;
        self.saved = self.text.clone();
        self.stamp = stamp(&self.path);
        Ok(())
    }

    /// The file's text when something else wrote it since it was last read or written.
    pub fn disk_text(&mut self) -> Option<String> {
        let now = stamp(&self.path);
        if now == self.stamp {
            return None;
        }
        self.stamp = now;
        let text = std::fs::read_to_string(&self.path).ok()?;
        if self.saved == text.as_str() {
            return None;
        }
        if self.text == text.as_str() {
            self.saved = self.text.clone();
            return None;
        }
        Some(text)
    }

    /// Takes `text` from disk as the buffer's. Undo brings back what was there.
    pub fn take_disk(&mut self, text: &str) {
        self.checkpoint();
        self.extra.clear();
        self.set_text(Rope::from_str(text));
        self.saved = self.text.clone();
        self.clamp();
    }

    /// Reads the file again, over any edits.
    pub fn reload(&mut self) -> std::io::Result<()> {
        let text = std::fs::read_to_string(&self.path)?;
        self.stamp = stamp(&self.path);
        self.take_disk(&text);
        Ok(())
    }

    /// Marks where an undo step starts: undo comes back to the text and selection now.
    pub fn checkpoint(&mut self) {
        self.undo.push(State {
            text: self.text.clone(),
            sel: self.sel,
            extra: self.extra.clone(),
        });
        self.redo.clear();
        self.due = Due::Nothing;
    }

    /// A checkpoint that keeps redo until an edit comes, for insert mode.
    pub fn checkpoint_keeping_redo(&mut self) {
        let redo = std::mem::take(&mut self.redo);
        self.checkpoint();
        self.redo = redo;
        self.due = Due::ClearRedo;
    }

    /// Drops the last checkpoint when nothing changed after it.
    pub fn drop_empty_checkpoint(&mut self) {
        if std::mem::replace(&mut self.due, Due::Nothing) != Due::Checkpoint
            && self.undo.last().is_some_and(|s| s.text == self.text)
        {
            self.undo.pop();
        }
    }

    /// Readies the history for an edit. Edits do this themselves; callers that move
    /// selections around an edit do it first.
    pub fn edit_starts(&mut self) {
        match std::mem::replace(&mut self.due, Due::Nothing) {
            Due::Nothing => {}
            Due::Checkpoint => self.checkpoint(),
            Due::ClearRedo => self.redo.clear(),
        }
    }

    /// How many undo steps there are, for `merge_undo`.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Makes the undo steps added after there were `len` into one.
    pub fn merge_undo(&mut self, len: usize) {
        self.undo.truncate(len + 1);
    }

    /// Makes the undo step added after there were `len` come back to `sel` and `extra`.
    pub fn undo_to(&mut self, len: usize, sel: Sel, extra: Vec<Sel>) {
        if let Some(state) = self.undo.get_mut(len) {
            state.sel = sel;
            state.extra = extra;
        }
    }

    pub fn undo(&mut self) -> bool {
        self.step(true)
    }

    pub fn redo(&mut self) -> bool {
        self.step(false)
    }

    /// Undo, or redo, with edits still going on: what's changed since the last checkpoint is
    /// a step of its own, and the next edit starts another.
    pub fn step_while_editing(&mut self, back: bool) -> bool {
        let empty =
            self.due != Due::Checkpoint && self.undo.last().is_some_and(|s| s.text == self.text);
        if empty {
            self.undo.pop();
        }
        let stepped = self.step(back);
        if stepped || empty {
            self.due = Due::Checkpoint;
        }
        stepped
    }

    fn step(&mut self, back: bool) -> bool {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(state) = from.pop() else {
            return false;
        };
        let text = self.text.clone();
        to.push(State {
            text,
            sel: self.sel,
            extra: std::mem::replace(&mut self.extra, state.extra),
        });
        self.sel = state.sel;
        self.put_text(state.text);
        self.clamp();
        true
    }

    /// Puts `text` in place of the buffer's.
    pub fn set_text(&mut self, text: Rope) {
        self.edit_starts();
        self.put_text(text);
    }

    fn put_text(&mut self, text: Rope) {
        self.changes.push(diff(&self.text, &text));
        self.text = text;
        self.version += 1;
    }

    /// Takes the edits made since the last call, oldest first.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Inserts `s` at char `at`.
    pub fn insert(&mut self, at: usize, s: &str) {
        self.edit_starts();
        self.text.insert(at, s);
        self.version += 1;
        let len = s.chars().count();
        self.changes.push(Change {
            from: at,
            to: at,
            len,
        });
        for e in &mut self.extra {
            *e = Sel::new(shift_in(e.anchor, at, len), shift_in(e.head, at, len));
        }
    }

    /// Removes chars `from..to`.
    pub fn remove(&mut self, from: usize, to: usize) {
        if from < to {
            self.edit_starts();
            self.text.remove(from..to);
            self.version += 1;
            self.changes.push(Change { from, to, len: 0 });
            for e in &mut self.extra {
                *e = Sel::new(shift_out(e.anchor, from, to), shift_out(e.head, from, to));
            }
        }
    }

    pub fn len(&self) -> usize {
        self.text.len_chars()
    }

    pub fn char(&self, i: usize) -> Option<char> {
        (i < self.len()).then(|| self.text.char(i))
    }

    pub fn line_of(&self, i: usize) -> usize {
        self.text.char_to_line(i.min(self.len()))
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.text.line_to_char(line)
    }

    /// The char index of `line`'s end: its newline, or the text's end.
    pub fn line_end(&self, line: usize) -> usize {
        let next = self.line_start((line + 1).min(self.text.len_lines()));
        if line + 1 < self.text.len_lines() {
            next - 1
        } else {
            self.len()
        }
    }

    /// The line break the text uses: its first line's, or `\n` without one.
    pub fn line_ending(&self) -> &'static str {
        let end = self.line_end(0);
        if end < self.len() && end > 0 && self.char(end - 1) == Some('\r') {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// The last line that has text or follows a newline the text doesn't end on. A text
    /// ending in a newline has no line after it.
    pub fn last_line(&self) -> usize {
        let lines = self.text.len_lines();
        if lines > 1 && self.line_start(lines - 1) == self.len() {
            lines - 2
        } else {
            lines - 1
        }
    }

    /// The last char a normal-mode cursor can be on.
    pub fn last_char(&self) -> usize {
        self.len().saturating_sub(1)
    }

    /// The selection kept inside the text.
    pub fn clamp(&mut self) {
        let max = self.last_char();
        self.sel.anchor = self.sel.anchor.min(max);
        self.sel.head = self.sel.head.min(max);
        for e in &mut self.extra {
            *e = Sel::new(e.anchor.min(max), e.head.min(max));
        }
    }

    /// Every selection, first in the text first, and which is the primary.
    pub fn all(&self) -> (Vec<Sel>, usize) {
        let mut all = self.extra.clone();
        all.push(self.sel);
        all.sort_by_key(|s| (s.from(), s.to()));
        let main = all.iter().position(|s| *s == self.sel).unwrap_or(0);
        (all, main)
    }

    /// Takes `all` as the selections, `main` the primary.
    pub fn set_all(&mut self, mut all: Vec<Sel>, main: usize) {
        if all.is_empty() {
            return;
        }
        let main = main.min(all.len() - 1);
        self.sel = all.remove(main);
        self.extra = all;
    }

    /// The text of chars `from..to`.
    pub fn slice(&self, from: usize, to: usize) -> String {
        self.text
            .slice(from.min(self.len())..to.min(self.len()))
            .to_string()
    }

    /// `line`'s leading spaces and tabs.
    pub fn indent(&self, line: usize) -> String {
        let start = self.line_start(line);
        let end = self.line_end(line);
        self.text
            .slice(start..end)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }
}
