//! Where the view stands over the text: around the cursor with a margin, placed by `z` keys
//! and jumps, and moved by pages.

use super::{Editor, Open};
use crate::edit::buffer::Sel;
use crate::edit::keymap::Align;
use crate::edit::keys::Mode;
use crate::edit::wrap::{char_at, column, place, row_starts};

/// Rows and columns kept between the cursor and the view's edges, when there's room.
const SCROLLOFF: usize = 5;

/// Where the next draw puts the cursor in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Align(Align),
    /// The center, when the cursor is out of view.
    CenterIfHidden,
}

/// The text's part of the screen: rows, columns, and whether lines wrap.
#[derive(Clone, Copy)]
pub struct Area {
    pub height: usize,
    pub width: usize,
    pub wrap: bool,
}

impl Area {
    /// The rows kept above the cursor and below it.
    fn margins(self) -> (usize, usize) {
        let h = self.height;
        (SCROLLOFF.min(h.saturating_sub(1) / 2), SCROLLOFF.min(h / 2))
    }
}

impl Open {
    /// The screen rows `line` takes.
    fn rows(&self, line: usize, area: Area) -> usize {
        if area.wrap {
            row_starts(&self.buf, line, area.width).len()
        } else {
            1
        }
    }

    /// The cursor's row within its line.
    fn head_row(&self, area: Area) -> usize {
        if !area.wrap {
            return 0;
        }
        let b = &self.buf;
        let starts = row_starts(b, b.line_of(b.sel.head), area.width);
        place(&starts, column(b, b.sel.head)).0
    }

    /// Screen rows from the view's top to the cursor's row, negative above it.
    fn cursor_row(&self, visible: &[usize], area: Area) -> isize {
        let b = &self.buf;
        let at = visible.partition_point(|&l| l < b.line_of(b.sel.head));
        let top = visible.partition_point(|&l| l < self.top);
        let rows = |from: usize, to: usize| {
            visible[from..to]
                .iter()
                .map(|&l| self.rows(l, area))
                .sum::<usize>() as isize
        };
        let head = self.head_row(area) as isize;
        if at >= top {
            rows(top, at) + head
        } else {
            head - rows(at, top)
        }
    }

    /// Puts the top line so the cursor is `row` rows down, or as near as whole lines allow:
    /// at or below it when `below`, else at or above it.
    fn put_cursor_row(&mut self, visible: &[usize], area: Area, row: usize, below: bool) {
        let b = &self.buf;
        let mut top = visible.partition_point(|&l| l < b.line_of(b.sel.head));
        let mut at = self.head_row(area);
        while top > 0 && at < row {
            let rows = self.rows(visible[top - 1], area);
            if !below && at + rows > row {
                break;
            }
            at += rows;
            top -= 1;
        }
        self.top = visible.get(top).copied().unwrap_or(0);
    }

    /// Places the view as asked, then keeps the cursor in it with a margin on each side.
    pub(super) fn view(&mut self, visible: &[usize], area: Area) {
        if let Some(place) = self.place.take() {
            self.align(place, visible, area);
        }
        let h = area.height;
        let (above, below) = area.margins();
        let row = self.cursor_row(visible, area);
        if row < above as isize {
            self.put_cursor_row(visible, area, above, true);
        } else if h > 0 && row + below as isize >= h as isize {
            self.put_cursor_row(visible, area, h - below - 1, false);
        }
        if area.wrap {
            self.left = 0;
            return;
        }
        let w = area.width;
        let (left, right) = (SCROLLOFF.min(w.saturating_sub(1) / 2), SCROLLOFF.min(w / 2));
        let col = column(&self.buf, self.buf.sel.head);
        let last = (self.left + w.saturating_sub(1)).saturating_sub(right);
        if col > last {
            self.left += col - last;
        } else if col < self.left + left {
            self.left = col.saturating_sub(left);
        }
    }

    fn align(&mut self, place: Place, visible: &[usize], area: Area) {
        let last = area.height.saturating_sub(1);
        match place {
            Place::Align(Align::Top) => self.put_cursor_row(visible, area, 0, true),
            Place::Align(Align::Center) => self.put_cursor_row(visible, area, last / 2, false),
            Place::Align(Align::Bottom) => self.put_cursor_row(visible, area, last, false),
            Place::Align(Align::Middle) if !area.wrap => {
                let col = column(&self.buf, self.buf.sel.head);
                self.left = col.saturating_sub(area.width / 2);
            }
            Place::Align(Align::Middle) => {}
            Place::CenterIfHidden => {
                let row = self.cursor_row(visible, area);
                if row < 0 || row >= area.height as isize {
                    self.put_cursor_row(visible, area, last / 2, false);
                }
            }
        }
    }

    /// Moves the view `by` rows, down when positive, up to the last line at the top. Unless
    /// the cursor `moved` with it, it moves onto the first row in view past the margin, when
    /// it's left behind.
    fn scroll(&mut self, visible: &[usize], area: Area, by: isize, moved: bool, select: bool) {
        let mut top = visible.partition_point(|&l| l < self.top);
        let mut left = by;
        while left > 0 && top + 1 < visible.len() {
            left -= self.rows(visible[top], area) as isize;
            top += 1;
        }
        while left < 0 && top > 0 {
            top -= 1;
            left += self.rows(visible[top], area) as isize;
        }
        self.top = visible.get(top).copied().unwrap_or(0);
        if moved {
            return;
        }
        let (above, below) = area.margins();
        let row = self.cursor_row(visible, area);
        let to = if by > 0 && row < above as isize {
            above
        } else if by < 0 && row > area.height as isize - below as isize - 1 {
            area.height.saturating_sub(below + 1)
        } else {
            return;
        };
        let Some(at) = self.char_on_row(visible, area, top, to) else {
            return;
        };
        let b = &mut self.buf;
        b.sel = if select {
            Sel::new(b.sel.anchor, at)
        } else {
            Sel::point(at)
        };
        b.column = None;
    }

    /// The first char on the screen row `row` down from the line `visible[top]`, or the last
    /// row's when the text ends before it.
    fn char_on_row(&self, visible: &[usize], area: Area, top: usize, row: usize) -> Option<usize> {
        let b = &self.buf;
        let mut left = row;
        let mut found = None;
        for &line in visible.get(top..)? {
            let starts = if area.wrap {
                row_starts(b, line, area.width)
            } else {
                vec![0]
            };
            let r = left.min(starts.len() - 1);
            found = Some(char_at(b, line, starts[r]).min(b.last_char()));
            if left < starts.len() {
                break;
            }
            left -= starts.len();
        }
        found
    }
}

impl Editor {
    /// The text's part of the screen as last drawn.
    fn area(&self) -> Area {
        Area {
            height: self.height,
            width: self.text_width,
            wrap: self.wrap,
        }
    }

    /// Moves the view `by` rows, and the cursor with it unless it `moved` already.
    pub(super) fn scroll_by(&mut self, by: isize, moved: bool) {
        let area = self.area();
        let select = self.keys.mode == Mode::Select;
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        open.folds.update(&open.buf);
        let visible = open.folds.visible(open.buf.last_line());
        open.scroll(&visible, area, by, moved, select);
    }

    /// Moves the view `by` columns, right when positive, no further than the widest line in
    /// view needs, and leaves the cursor where it is until the next key.
    pub(super) fn scroll_side(&mut self, by: isize) {
        let area = self.area();
        if area.wrap {
            return;
        }
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        open.folds.update(&open.buf);
        let visible = open.folds.visible(open.buf.last_line());
        let first = visible.partition_point(|&l| l < open.top);
        let b = &open.buf;
        let widest = visible[first..]
            .iter()
            .take(area.height)
            .map(|&l| column(b, b.line_end(l)))
            .max()
            .unwrap_or(0);
        let most = widest.saturating_sub(area.width.saturating_sub(1));
        open.left = if by > 0 {
            (open.left + by as usize).min(most.max(open.left))
        } else {
            open.left.saturating_sub(by.unsigned_abs())
        };
        open.loose = true;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ratatui::buffer::Buffer as Screen;
    use ratatui::layout::Rect;

    /// An editor on `a.txt`, `b.txt` beside it, each with `n` lines, the view 20 rows by 24
    /// columns of text.
    pub fn editor(n: usize) -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let text: String = (0..n).map(|i| format!("x{i}\n")).collect();
        std::fs::write(dir.path().join("a.txt"), &text).unwrap();
        std::fs::write(dir.path().join("b.txt"), &text).unwrap();
        let mut e = Editor::new(dir.path());
        e.files = false;
        e.open("a.txt", 1).unwrap();
        draw(&mut e);
        (dir, e)
    }

    pub fn draw(e: &mut Editor) {
        let area = Rect::new(0, 0, 30, 20);
        e.draw(
            &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
            area,
        );
    }

    /// Presses `keys` and draws, and gives the top line and the cursor's.
    pub fn press(e: &mut Editor, keys: &str) -> (usize, usize) {
        for key in crate::edit::spec::keys(keys) {
            e.key(key);
        }
        draw(e);
        let b = e.current().unwrap();
        (e.open[e.cur].top, b.line_of(b.sel.head))
    }

    #[test]
    fn the_view_keeps_five_lines_and_columns_around_the_cursor() {
        let (_dir, mut e) = editor(100);
        assert_eq!(press(&mut e, "15j"), (1, 15));
        assert_eq!(press(&mut e, "10k"), (0, 5));
        std::fs::write(e.root.join("c.txt"), "y".repeat(100)).unwrap();
        e.open("c.txt", 1).unwrap();
        press(&mut e, "gl");
        assert_eq!(e.open[e.cur].left, 81);
        press(&mut e, "13h");
        assert_eq!(e.open[e.cur].left, 81);
        press(&mut e, "h");
        assert_eq!(e.open[e.cur].left, 80);
    }

    #[test]
    fn ctrl_d_and_ctrl_u_move_the_view_and_the_cursor_half_a_page() {
        let (_dir, mut e) = editor(100);
        press(&mut e, "7j");
        assert_eq!(press(&mut e, "<C-d>"), (10, 17));
        assert_eq!(press(&mut e, "3<C-d>"), (20, 27));
        assert_eq!(press(&mut e, "<C-u>"), (10, 17));
    }

    #[test]
    fn ctrl_f_and_ctrl_b_page_the_view_and_bring_the_cursor_inside_its_margin() {
        let (_dir, mut e) = editor(100);
        assert_eq!(press(&mut e, "<C-f>"), (20, 25));
        assert_eq!(press(&mut e, "<C-b>"), (0, 14));
        assert_eq!(press(&mut e, "vgg<C-f>"), (20, 25));
        let b = e.current().unwrap();
        assert_eq!(b.line_of(b.sel.anchor), 14);
    }

    #[test]
    fn z_puts_the_cursor_line_at_the_top_bottom_or_center_inside_the_margin() {
        let (_dir, mut e) = editor(100);
        assert_eq!(press(&mut e, "50gg"), (35, 49));
        assert_eq!(press(&mut e, "zt"), (44, 49));
        assert_eq!(press(&mut e, "zb"), (35, 49));
        assert_eq!(press(&mut e, "zz"), (40, 49));
        assert_eq!(press(&mut e, "zj"), (41, 49));
        assert_eq!(press(&mut e, "2zk"), (39, 49));
    }

    fn wheel(e: &mut Editor, down: bool, ticks: usize) -> (usize, usize) {
        use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
        let kind = if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        };
        for _ in 0..ticks {
            e.mouse(MouseEvent {
                kind,
                column: 10,
                row: 5,
                modifiers: KeyModifiers::NONE,
            });
            draw(e);
        }
        press(e, "")
    }

    #[test]
    fn the_wheel_scrolls_the_view_three_lines_and_the_cursor_only_to_stay_in_its_margin() {
        let (_dir, mut e) = editor(100);
        press(&mut e, "10j");
        assert_eq!(wheel(&mut e, true, 1), (3, 10));
        assert_eq!(wheel(&mut e, true, 1), (6, 11));
        assert_eq!(wheel(&mut e, false, 2), (0, 11));
        assert_eq!(wheel(&mut e, true, 40), (94, 99));
    }

    #[test]
    fn a_sideways_wheel_scrolls_columns_up_to_the_widest_line_in_view_and_a_key_brings_the_cursor_back()
     {
        use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
        let (_dir, mut e) = editor(100);
        std::fs::write(
            e.root.join("c.txt"),
            format!("{}\n{}\n", "y".repeat(40), "y".repeat(10)),
        )
        .unwrap();
        e.open("c.txt", 1).unwrap();
        draw(&mut e);
        let side = |e: &mut Editor, kind, ticks| {
            for _ in 0..ticks {
                e.mouse(MouseEvent {
                    kind,
                    column: 10,
                    row: 1,
                    modifiers: KeyModifiers::NONE,
                });
                draw(e);
            }
            e.open[e.cur].left
        };
        assert_eq!(side(&mut e, MouseEventKind::ScrollRight, 2), 6);
        assert_eq!(side(&mut e, MouseEventKind::ScrollRight, 10), 17);
        assert_eq!(side(&mut e, MouseEventKind::ScrollLeft, 1), 14);
        assert_eq!(e.current().unwrap().sel.head, 0);
        press(&mut e, "l");
        assert_eq!(e.open[e.cur].left, 0);
        e.wrap = true;
        assert_eq!(side(&mut e, MouseEventKind::ScrollRight, 1), 0);
    }

    fn folded() -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        let body: String = (0..10).map(|i| format!("    x{i};\n")).collect();
        std::fs::write(dir.path().join("a.rs"), format!("fn a() {{\n{body}}}\nb\n")).unwrap();
        let mut e = Editor::new(dir.path());
        e.files = false;
        e.open("a.rs", 1).unwrap();
        draw(&mut e);
        (dir, e)
    }

    fn hidden(e: &mut Editor) -> Vec<(usize, usize)> {
        let o = &mut e.open[e.cur];
        o.folds.update(&o.buf);
        o.folds.hidden()
    }

    #[test]
    fn a_jump_into_a_closed_fold_opens_it_and_closing_one_over_the_cursor_takes_it_along() {
        let (_dir, mut e) = folded();
        press(&mut e, "<space>zc");
        assert_eq!(hidden(&mut e), vec![(0, 11)]);
        assert_eq!(press(&mut e, "/x4<ret>").1, 5);
        assert_eq!(hidden(&mut e), vec![]);
        press(&mut e, "gg<space>zc:7<ret>");
        assert_eq!(hidden(&mut e), vec![]);
        assert_eq!(press(&mut e, "4j<space>zc"), (0, 0));
        assert_eq!(hidden(&mut e), vec![(0, 11)]);
    }

    #[test]
    fn capital_z_keeps_the_view_keys_until_esc() {
        let (_dir, mut e) = editor(100);
        press(&mut e, "30ggzz");
        assert_eq!(press(&mut e, "Zjj"), (22, 29));
        assert_eq!(
            e.pending_menu().first().map(|(k, _)| k.as_str()),
            Some("z, c")
        );
        assert_eq!(press(&mut e, "<esc>j"), (22, 30));
    }

    #[test]
    fn esc_on_a_search_brings_back_the_view_it_started_from() {
        let (_d, mut e) = editor(200);
        assert_eq!(press(&mut e, "100ggzb"), (85, 99));
        assert_eq!(press(&mut e, "/x150"), (141, 150));
        assert_eq!(press(&mut e, "<esc>"), (85, 99));
    }
}
