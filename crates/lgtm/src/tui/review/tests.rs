use lgtm_core::diff::{FileStatus, Hunk, Row, RowKind};
use lgtm_core::store::Store;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use super::*;

pub(super) fn file(path: &str, hunks: usize) -> FileDiff {
    let row = |kind| Row {
        kind,
        old_line: Some(1),
        new_line: Some(1),
        text: String::new(),
    };
    FileDiff {
        path: path.into(),
        old_path: None,
        status: FileStatus::Modified,
        binary: false,
        conflict: false,
        old_exec: false,
        new_exec: false,
        blobs: None,
        hunks: (0..hunks)
            .map(|_| Hunk {
                old_start: 1,
                old_lines: 1,
                new_start: 1,
                new_lines: 1,
                section: String::new(),
                rows: vec![row(RowKind::Removed), row(RowKind::Added)],
            })
            .collect(),
    }
}

pub(super) fn press(r: &mut Review, code: KeyCode) {
    r.key(KeyEvent::new(code, KeyModifiers::NONE), None);
}

pub(super) fn review() -> Review {
    let mut r = Review::new(1, Target::Revset("@".into()));
    r.loaded(Ok((vec![], vec![file("a.rs", 2), file("b.rs", 1)])));
    r
}

fn on_change(file: usize, hunk: usize) -> Option<Line> {
    Some(Line::Code {
        file,
        hunk,
        old: Some(0),
        new: None,
        part: 0,
    })
}

#[test]
fn a_click_on_a_headers_checkbox_checks_the_file_and_one_on_its_path_only_folds() {
    let mut store = Store::in_memory();
    let mut r = Review::new(1, Target::Revset("@".into()));
    r.loaded(Ok((vec![], vec![file("a.rs", 2)])));
    r.marks = Some(super::marks::tests::marks());
    r.diff_area = Rect::new(30, 1, 80, 20);
    let mut click = |r: &mut Review, column| {
        let ev = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row: 1,
            modifiers: KeyModifiers::NONE,
        };
        r.mouse(ev, Some(&mut store));
    };
    let folded = |r: &Review| r.folded.contains("a.rs");
    click(&mut r, 32);
    assert_eq!((r.file_check(0), folded(&r)), (Some(false), true));
    click(&mut r, 40);
    assert_eq!((r.file_check(0), folded(&r)), (Some(false), false));
    click(&mut r, 31);
    assert_eq!((r.file_check(0), folded(&r)), (None, false));
}

#[test]
fn space_b_hides_and_shows_the_file_list() {
    let mut r = review();
    let space = |r: &mut Review, c| {
        press(r, KeyCode::Char(' '));
        r.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE), None)
    };
    assert!(matches!(space(&mut r, 'b'), Outcome::None));
    assert!(!r.settings(&Settings::default()).files);
    space(&mut r, 'b');
    assert!(r.settings(&Settings::default()).files);
}

#[test]
fn space_m_switches_from_the_file_list_and_while_selecting() {
    let mut r = review();
    let keys = |r: &mut Review, k: &str| {
        let mut out = Outcome::None;
        for key in crate::edit::spec::keys(k) {
            out = r.key(key, None);
        }
        out
    };
    r.set_in_list(true);
    assert!(matches!(keys(&mut r, "<space>mi"), Outcome::Issues));
    r.set_in_list(false);
    keys(&mut r, "v");
    assert!(r.selecting.is_some());
    assert!(matches!(keys(&mut r, "<space>me"), Outcome::Editor(_)));
    // A space after `f` is the character to find.
    keys(&mut r, "f<space>");
    assert!(!r.space);
}

#[test]
fn the_wheel_keeps_moving_the_cursor_once_the_view_stops_at_the_top_or_bottom() {
    let mut r = review();
    r.height = 3;
    let last = r.lines.len() - 1;
    r.scroll(3);
    assert_eq!((r.top, r.cursor), (3, 3));
    r.scroll(-1);
    assert_eq!((r.top, r.cursor), (2, 2));
    r.scroll(-3);
    assert_eq!((r.top, r.cursor), (0, 0));
    r.scroll(100);
    assert_eq!((r.top, r.cursor), (last + 1 - 3, last));
}

/// Puts the cursor on `line`.
pub(super) fn go(r: &mut Review, line: Option<Line>) {
    r.cursor = r.lines.iter().position(|l| Some(*l) == line).unwrap();
}

#[test]
fn n_and_shift_n_move_between_files() {
    let mut r = review();
    go(&mut r, on_change(0, 1));
    press(&mut r, KeyCode::Char('n'));
    assert_eq!(r.current(), Some(Line::File(1)));
    press(&mut r, KeyCode::Char('N'));
    assert_eq!(r.current(), Some(Line::File(0)));
}

#[test]
fn enter_on_a_file_header_folds_the_file_and_unfolds_it_again() {
    let mut r = review();
    go(&mut r, on_change(0, 0));
    // Enter on code does nothing.
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.current(), on_change(0, 0));
    press(&mut r, KeyCode::Char('N'));
    press(&mut r, KeyCode::Enter);
    assert_eq!(r.current(), Some(Line::File(0)));
    // The rule between the headers is stepped over both ways.
    press(&mut r, KeyCode::Down);
    assert_eq!(r.current(), Some(Line::File(1)));
    press(&mut r, KeyCode::Up);
    assert_eq!(r.current(), Some(Line::File(0)));
    press(&mut r, KeyCode::Down);
    press(&mut r, KeyCode::Char('N'));
    press(&mut r, KeyCode::Enter);
    press(&mut r, KeyCode::Down);
    assert_eq!(r.current(), Some(Line::Hunk(0, 0)));
}

#[test]
fn jumps_put_the_file_at_the_top() {
    let mut r = review();
    press(&mut r, KeyCode::Char('n'));
    assert_eq!(r.snap, Some(r.cursor));
    press(&mut r, KeyCode::Char('j'));
    assert_eq!(r.snap, None);
    // Picking a file in the list puts it at the top too.
    r.list_step(-1);
    assert_eq!(r.current(), Some(Line::File(0)));
    assert_eq!(r.snap, Some(r.cursor));
}

#[test]
fn the_diff_shows_files_in_the_file_lists_order() {
    let mut r = Review::new(1, Target::Revset("@".into()));
    r.loaded(Ok((vec![], vec![file("z.rs", 1), file("a.rs", 1)])));
    let headers: Vec<&str> = r
        .lines
        .iter()
        .filter_map(|l| match l {
            Line::File(f) => Some(r.files[*f].path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(headers, ["a.rs", "z.rs"]);
}

#[test]
fn h_l_scroll_sideways_no_further_than_the_widest_row_needs() {
    let mut r = review();
    // Ten columns wider than the 67 an 80-column unified view shows.
    r.width = 80;
    r.files[0].hunks[0].rows[0].text = "x".repeat(77);
    press(&mut r, KeyCode::Char('l'));
    press(&mut r, KeyCode::Char('l'));
    assert_eq!(r.left, 8);
    press(&mut r, KeyCode::Char('l'));
    assert_eq!(r.left, 10);
    press(&mut r, KeyCode::Char('h'));
    assert_eq!(r.left, 6);
}

#[test]
fn a_sideways_or_shift_wheel_scrolls_the_code_unless_it_wraps() {
    let mut r = review();
    r.width = 80;
    r.files[0].hunks[0].rows[0].text = "x".repeat(77);
    let wheel = |r: &mut Review, kind, modifiers| {
        let ev = MouseEvent {
            kind,
            column: 10,
            row: 5,
            modifiers,
        };
        r.mouse(ev, None);
        r.left
    };
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollRight, KeyModifiers::NONE),
        3
    );
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollDown, KeyModifiers::SHIFT),
        6
    );
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollRight, KeyModifiers::NONE),
        9
    );
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollRight, KeyModifiers::NONE),
        10
    );
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollLeft, KeyModifiers::NONE),
        7
    );
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollUp, KeyModifiers::SHIFT),
        4
    );
    r.wrap = true;
    r.left = 0;
    assert_eq!(
        wheel(&mut r, MouseEventKind::ScrollRight, KeyModifiers::NONE),
        0
    );
}

#[test]
fn the_file_list_moves_a_file_at_a_time() {
    let mut r = review();
    press(&mut r, KeyCode::Char('N'));
    press(&mut r, KeyCode::Tab);
    press(&mut r, KeyCode::Down);
    assert_eq!(r.current(), Some(Line::File(1)));
    press(&mut r, KeyCode::Up);
    assert_eq!(r.current(), Some(Line::File(0)));
    press(&mut r, KeyCode::Enter);
    press(&mut r, KeyCode::Down);
    assert_eq!(r.current(), Some(Line::Hunk(0, 0)));
}
