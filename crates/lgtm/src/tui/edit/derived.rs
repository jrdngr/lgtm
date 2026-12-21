//! What's worked out from a file's whole text: its colors, its folds and the gutter's marks.
//! A file that takes a while is worked on away from the screen, and until that's done what
//! was known moves along with the edits, so typing never waits.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use lgtm_core::syntax::{self, Segment};
use ropey::Rope;

use crate::edit::buffer::{Buffer, Change, diff};
use crate::edit::fold::{self, Folds, Range};
use crate::edit::gutter::{self, Mark};

/// Work that took no longer than this last time is done before drawing.
const QUICK: Duration = Duration::from_millis(3);

/// A file this long or shorter, in bytes, is worked on before it's first drawn.
const SHORT: usize = 60_000;

struct Found {
    version: u64,
    base: Option<Arc<str>>,
    colors: Vec<Vec<Segment>>,
    folds: Vec<Range>,
    marks: Vec<Option<Mark>>,
    took: Duration,
}

/// What one piece of work reads.
struct Job {
    name: String,
    version: u64,
    text: Rope,
    base: Option<Arc<str>>,
}

impl Job {
    fn run(self) -> Found {
        let start = Instant::now();
        let text = self.text.to_string();
        Found {
            colors: syntax::highlight_file(&self.name, &text),
            folds: fold::ranges(&self.name, &text),
            marks: self
                .base
                .as_deref()
                .map_or(vec![], |base| gutter::marks(base, &text)),
            version: self.version,
            base: self.base,
            took: start.elapsed(),
        }
    }
}

#[derive(Default)]
pub struct Derived {
    /// Highlight segments per line.
    pub colors: Vec<Vec<Segment>>,
    /// The gutter's marks per line, none before the base is read.
    pub marks: Vec<Option<Mark>>,
    /// The version and base the values were found for.
    exact: Option<(u64, Option<Arc<str>>)>,
    /// The version and text the values line up with.
    at: Option<(u64, Rope)>,
    working: Option<Receiver<Found>>,
    took: Option<Duration>,
}

impl Derived {
    /// Brings the values and `folds` up to `b`'s text: exactly when that's quick or done,
    /// else moved along with the edits.
    pub fn update(&mut self, b: &Buffer, folds: &mut Folds) {
        match self.working.as_ref().map(Receiver::try_recv) {
            Some(Ok(found)) => {
                self.working = None;
                self.took = Some(found.took);
                if found.version == b.version && found.base == b.base {
                    self.take(found, b, folds);
                }
            }
            Some(Err(TryRecvError::Disconnected)) => self.working = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self
            .exact
            .as_ref()
            .is_some_and(|(v, base)| *v == b.version && *base == b.base)
        {
            return;
        }
        let quick = match self.took {
            Some(took) => took <= QUICK,
            None => b.text.len_bytes() <= SHORT,
        };
        if self.working.is_none() {
            let job = Job {
                name: b.name.clone(),
                version: b.version,
                text: b.text.clone(),
                base: b.base.clone(),
            };
            if quick {
                let found = job.run();
                self.took = Some(found.took);
                return self.take(found, b, folds);
            }
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || tx.send(job.run()));
            self.working = Some(rx);
        }
        self.follow(b, folds);
    }

    fn take(&mut self, found: Found, b: &Buffer, folds: &mut Folds) {
        self.colors = found.colors;
        self.marks = found.marks;
        folds.set(found.folds);
        self.exact = Some((found.version, found.base));
        self.at = Some((b.version, b.text.clone()));
    }

    /// Moves the values along with the edits since they last lined up.
    fn follow(&mut self, b: &Buffer, folds: &mut Folds) {
        let Some((version, old)) = &self.at else {
            return;
        };
        if *version == b.version {
            return;
        }
        let c = to_line_start(diff(old, &b.text), old, &b.text);
        let first = old.char_to_line(c.from);
        let (gone, new) = (
            old.char_to_line(c.to) - first,
            b.text.char_to_line(c.from + c.len) - first,
        );
        recolor(&mut self.colors, old, &b.text, c, first, gone, new);
        let whole = whole_lines(c, old, &b.text);
        if self.marks.len() > first + gone {
            let mut lines = vec![Some(Mark::Added); new + 1];
            if whole {
                lines[new] = self.marks[first + gone];
            } else {
                lines[0] = self.marks[first].or(Some(Mark::Modified));
            }
            self.marks.splice(first..=first + gone, lines);
        }
        // Whole lines put in or taken out leave the line they're before as it was.
        folds.shift(
            first + usize::from(!whole),
            first + gone,
            new as isize - gone as isize,
        );
        self.at = Some((b.version, b.text.clone()));
    }
}

/// The same edit from the start of its line, when it only puts in or takes out text that's
/// a run of whole lines seen from there.
fn to_line_start(c: Change, old: &Rope, text: &Rope) -> Change {
    let back = c.from - old.line_to_char(old.char_to_line(c.from));
    let (side, end) = match (c.from == c.to, c.len) {
        (true, len) => (text, c.from + len),
        (false, 0) => (old, c.to),
        _ => return c,
    };
    if side.slice(c.from - back..c.from) != side.slice(end - back..end) {
        return c;
    }
    Change {
        from: c.from - back,
        to: c.to - back,
        len: c.len,
    }
}

/// Whether the edit starts and ends at line starts, before and after.
fn whole_lines(c: Change, old: &Rope, text: &Rope) -> bool {
    let starts = |r: &Rope, at: usize| at == 0 || r.char(at - 1) == '\n';
    starts(old, c.from) && starts(old, c.to) && starts(text, c.from + c.len)
}

/// Puts colors for the edit `c` in place of its lines' in `old`: `gone + 1` lines from
/// `first`, now `new + 1`. What's typed takes the color it's typed into.
fn recolor(
    colors: &mut Vec<Vec<Segment>>,
    old: &Rope,
    text: &Rope,
    c: Change,
    first: usize,
    gone: usize,
    new: usize,
) {
    if colors.len() <= first + gone {
        return;
    }
    let units = |r: ropey::RopeSlice| -> u32 { r.chars().map(|c| c.len_utf16() as u32).sum() };
    let head = units(old.slice(old.line_to_char(first)..c.from));
    let last = first + gone;
    let tail = units(old.slice(old.line_to_char(last)..c.to));
    let (before, _) = cut(&colors[first], head);
    let (_, after) = cut(&colors[last], tail);
    let class = before.last().and_then(|s| s.0);
    let typed = text.slice(c.from..c.from + c.len);
    let mut lines: Vec<Vec<Segment>> = typed
        .lines()
        .take(new + 1)
        .map(|l| match units(l) {
            0 => vec![],
            n => vec![(class, n)],
        })
        .collect();
    lines.resize(new + 1, vec![]);
    lines[0].splice(0..0, before);
    lines[new].extend(after);
    colors.splice(first..=last, lines);
}

/// A line's segments before `at` UTF-16 units and after.
fn cut(segs: &[Segment], at: u32) -> (Vec<Segment>, Vec<Segment>) {
    let (mut before, mut after) = (vec![], vec![]);
    let mut col = 0;
    for &(class, len) in segs {
        let left = at.saturating_sub(col).min(len);
        if left > 0 {
            before.push((class, left));
        }
        if len > left {
            after.push((class, len - left));
        }
        col += len;
    }
    (before, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "fn a() {\n    let x = 1;\n}\n\nfn b() {\n    let y = 2;\n}\n";

    /// A buffer of `SRC` and its values, with everything after the first look done slowly.
    fn slow() -> (Buffer, Derived, Folds) {
        let mut b = Buffer::with_text(std::path::Path::new("a.rs"), "a.rs", SRC);
        b.base = Some(SRC.into());
        let (mut d, mut folds) = (Derived::default(), Folds::default());
        d.update(&b, &mut folds);
        d.took = Some(Duration::MAX);
        (b, d, folds)
    }

    /// Waits for the work going on, then looks again.
    fn settle(d: &mut Derived, b: &Buffer, folds: &mut Folds) {
        let mut found = d.working.take().unwrap().recv().unwrap();
        found.took = Duration::MAX;
        let (tx, rx) = mpsc::channel();
        tx.send(found).unwrap();
        d.working = Some(rx);
        d.update(b, folds);
    }

    #[test]
    fn until_the_work_is_done_values_move_with_the_lines_typed() {
        let (mut b, mut d, mut folds) = slow();
        let b_line = d.colors[4].clone();
        folds.apply(fold::Fold::Close, 4);
        b.insert(9, "    // one\n    // two\n");
        d.update(&b, &mut folds);
        assert_eq!(d.colors[6], b_line);
        assert_eq!(folds.hidden(), [(6, 8)]);
        assert_eq!(d.marks[3], None);
        settle(&mut d, &b, &mut folds);
        assert_eq!(
            d.colors,
            syntax::highlight_file("a.rs", &b.text.to_string())
        );
        assert_eq!(folds.hidden(), [(6, 8)]);
        assert_eq!(d.marks[1..3], [Some(Mark::Added); 2]);
    }

    #[test]
    fn a_char_typed_in_a_word_keeps_every_other_color_on_the_line() {
        let (mut b, mut d, mut folds) = slow();
        let at = SRC.find("et x").unwrap();
        let line = d.colors[1].clone();
        b.insert(at, "e");
        d.update(&b, &mut folds);
        let sum = |l: &[Segment]| l.iter().map(|s| s.1).sum::<u32>();
        assert_eq!(sum(&d.colors[1]), sum(&line) + 1);
        assert_eq!(d.colors[1].last(), line.last());
        b.remove(at, at + 1);
        d.update(&b, &mut folds);
        assert_eq!(sum(&d.colors[1]), sum(&line));
    }

    #[test]
    fn work_on_a_text_changed_since_is_done_again() {
        let (mut b, mut d, mut folds) = slow();
        b.insert(0, "\n");
        d.update(&b, &mut folds);
        b.insert(0, "\n");
        settle(&mut d, &b, &mut folds);
        assert!(d.working.is_some());
        settle(&mut d, &b, &mut folds);
        assert_eq!(d.exact, Some((b.version, b.base.clone())));
        assert!(d.working.is_none());
    }
}
