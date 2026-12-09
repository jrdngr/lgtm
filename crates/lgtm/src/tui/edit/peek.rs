//! The file beside a list being picked from: its text, colored, around the line picked.

use std::io::Read;
use std::path::Path;
use std::rc::Rc;

use lgtm_core::syntax::{self, Segment};
use ratatui::layout::Rect;
use ropey::Rope;

use super::draw::char_colors;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, FG, PANEL, SEL};

/// The most of a file read to show.
const MAX_READ: u64 = 1 << 20;
/// How much of a file's start tells whether it's binary.
const SNIFF: u64 = 8 << 10;
/// Files bigger than this show uncolored.
const MAX_COLOR: usize = 256 << 10;
/// How many files' texts are kept.
const KEEP: usize = 8;
const TAB: &str = "    ";

/// An open buffer's text, so it shows with its unsaved edits.
pub struct Opened<'a> {
    pub name: &'a str,
    pub version: u64,
    pub text: &'a Rope,
    /// The cursor's line, from 0.
    pub cursor: usize,
}

struct Text {
    lines: Vec<String>,
    /// Highlight segments per line, empty when uncolored.
    segs: Vec<Vec<Segment>>,
}

/// A file's path and, for an open buffer, its version.
type Key = (String, Option<u64>);

/// The texts shown last.
#[derive(Default)]
pub struct Peek {
    kept: Vec<(Key, Option<Rc<Text>>)>,
}

impl Peek {
    /// Drops what was read, so files show as they are now.
    pub fn forget(&mut self) {
        self.kept.clear();
    }

    fn text(&mut self, root: &Path, path: &str, open: Option<&Opened>) -> Option<Rc<Text>> {
        let key = (path.to_string(), open.map(|o| o.version));
        if let Some((_, t)) = self.kept.iter().find(|(k, _)| *k == key) {
            return t.clone();
        }
        let source = match open {
            Some(o) => Some(o.text.to_string()),
            None => read(&root.join(path)),
        };
        let text = source.map(|s| {
            let segs = if s.len() <= MAX_COLOR {
                syntax::highlight_file(path, &s)
            } else {
                vec![]
            };
            Rc::new(Text {
                lines: s.lines().map(str::to_string).collect(),
                segs,
            })
        });
        if self.kept.len() >= KEEP {
            self.kept.remove(0);
        }
        self.kept.push((key, text.clone()));
        text
    }

    /// Draws `path` in a box filling `area`, its `line`, from 0, in the middle and marked.
    pub fn draw(
        &mut self,
        c: &mut Canvas,
        area: Rect,
        root: &Path,
        path: &str,
        line: Option<usize>,
        open: Option<&Opened>,
    ) {
        super::popup::frame(c, area.x, area.y, area.width, area.height);
        let Some(text) = self.text(root, path, open) else {
            return;
        };
        let inner = Rect::new(
            area.x + 2,
            area.y + 1,
            area.width.saturating_sub(4),
            area.height.saturating_sub(2),
        );
        let rows = inner.height as usize;
        let top = line.map_or(0, |l| l.saturating_sub(rows / 2));
        if let Some(l) = line.filter(|l| (top..top + rows).contains(l) && *l < text.lines.len()) {
            let y = inner.y + (l - top) as u16;
            c.fill(area.x + 1, y, area.width.saturating_sub(2), SEL);
        }
        let mut sub = Canvas::new(&mut *c.buf, inner);
        for (n, src) in text.lines.iter().enumerate().skip(top).take(rows) {
            let y = inner.y + (n - top) as u16;
            let bg = if Some(n) == line { SEL } else { PANEL };
            let colors = text
                .segs
                .get(n)
                .map(|s| char_colors(src, s))
                .unwrap_or_default();
            let mut x = inner.x;
            for (i, ch) in src.chars().enumerate() {
                if x >= inner.right() {
                    break;
                }
                let style = theme::fg(colors.get(i).copied().unwrap_or(FG)).bg(bg);
                x = match ch {
                    '\t' => sub.put(x, y, TAB, style),
                    ch => sub.put(x, y, ch.encode_utf8(&mut [0; 4]), style),
                };
            }
        }
    }
}

/// Up to `MAX_READ` bytes of the file at `path`, unless it's binary.
fn read(path: &Path) -> Option<String> {
    let bytes = read_text(path, MAX_READ)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Up to `max` bytes of the file at `path`, unless it's binary by its start or isn't a
/// regular file, like a pipe, which reading could wait on forever.
pub(super) fn read_text(path: &Path, max: u64) -> Option<Vec<u8>> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(SNIFF.min(max))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let rest = max.saturating_sub(bytes.len() as u64);
    file.take(rest).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::buffer::Buffer as Screen;

    fn row(screen: &Screen, y: u16) -> String {
        (0..screen.area.width)
            .map(|x| screen[(x, y)].symbol())
            .collect::<String>()
    }

    #[test]
    fn a_file_shows_with_its_line_in_the_middle_and_marked_and_an_open_one_with_its_edits() {
        let dir = tempfile::tempdir().unwrap();
        let text: String = (0..30).map(|n| format!("line {n}\n")).collect();
        std::fs::write(dir.path().join("a.txt"), &text).unwrap();
        let area = Rect::new(0, 0, 20, 10);
        let mut screen = Screen::empty(area);
        let mut peek = Peek::default();
        peek.draw(
            &mut Canvas::new(&mut screen, area),
            area,
            dir.path(),
            "a.txt",
            Some(20),
            None,
        );
        assert_eq!(row(&screen, 1).trim(), "│ line 16          │");
        assert_eq!(row(&screen, 5).trim(), "│ line 20          │");
        assert_eq!(screen[(1, 5)].bg, SEL);
        assert_eq!(screen[(1, 4)].bg, PANEL);

        let edited = Rope::from_str("edited\n");
        let open = Opened {
            name: "a.txt",
            version: 3,
            text: &edited,
            cursor: 0,
        };
        let mut screen = Screen::empty(area);
        let at = Some(0);
        let mut c = Canvas::new(&mut screen, area);
        peek.draw(&mut c, area, dir.path(), "a.txt", at, Some(&open));
        assert_eq!(row(&screen, 1).trim(), "│ edited           │");
    }
}
