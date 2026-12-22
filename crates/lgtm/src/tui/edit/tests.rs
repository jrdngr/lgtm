use ratatui::crossterm::event::KeyEvent;

use super::*;

pub(super) fn editor_on(text: &str) -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), text).unwrap();
    let mut e = Editor::new(dir.path());
    e.open("a.txt", 1).unwrap();
    (dir, e)
}

#[test]
fn p_pastes_lines_yanked_in_review_below_the_cursor_line() {
    let (_dir, mut e) = editor_on("one\ntwo\n");
    e.set_register(crate::edit::ops::Register {
        text: "a\nb\n".into(),
        lines: true,
        parts: vec![],
    });
    press(&mut e, "p");
    assert_eq!(e.open[0].buf.text.to_string(), "one\na\nb\ntwo\n");
}

#[test]
fn markdown_files_open_rendered_or_not_as_the_last_one_was_left() {
    let dir = tempfile::tempdir().unwrap();
    for f in ["a.md", "b.md", "c.md", "d.txt"] {
        std::fs::write(dir.path().join(f), "# Title\n").unwrap();
    }
    let mut e = Editor::new(dir.path());
    let rendered = |e: &Editor| e.previewing();
    e.open("a.md", 1).unwrap();
    assert!(!rendered(&e));
    press(&mut e, "<space>p");
    assert!(rendered(&e) && e.render_markdown);
    e.open("b.md", 1).unwrap();
    assert!(rendered(&e));
    e.open("d.txt", 1).unwrap();
    assert!(!rendered(&e));
    e.open("b.md", 1).unwrap();
    press(&mut e, "<space>p");
    assert!(!rendered(&e) && !e.render_markdown);
    e.open("c.md", 1).unwrap();
    assert!(!rendered(&e));
}

#[test]
fn the_wheel_keeps_a_selection_and_alt_click_stretches_it() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;
    let (_dir, mut e) = editor_on(&"xy\n".repeat(20));
    e.files = false;
    let area = Rect::new(0, 0, 30, 6);
    let draw = |e: &mut Editor| {
        e.draw(
            &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
            area,
        )
    };
    let mouse = |e: &mut Editor, kind, row, modifiers| {
        e.mouse(MouseEvent {
            kind,
            column: 7,
            row,
            modifiers,
        })
    };
    draw(&mut e);
    press(&mut e, "x");
    let sel = e.current().unwrap().sel;
    for _ in 0..2 {
        mouse(&mut e, MouseEventKind::ScrollDown, 1, KeyModifiers::NONE);
        draw(&mut e);
    }
    let top = e.open[0].top;
    assert!(top > 0);
    assert_eq!(e.current().unwrap().sel, sel);
    let down = MouseEventKind::Down(MouseButton::Left);
    mouse(&mut e, down, 1, KeyModifiers::ALT);
    let b = e.current().unwrap();
    assert_eq!((b.sel.anchor, b.line_of(b.sel.head)), (sel.anchor, top + 1));
    press(&mut e, "j");
    assert!(!e.open[0].loose);
}

#[test]
fn colon_q_leaves_the_editor_but_not_with_unsaved_edits() {
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    let quit = |e: &mut Editor| {
        for c in [':', 'q'] {
            e.key(KeyEvent::from(KeyCode::Char(c)));
        }
        e.key(KeyEvent::from(KeyCode::Enter))
    };
    let (dir, mut e) = editor_on("one\n");
    assert!(matches!(quit(&mut e), Outcome::Quit));
    e.open[0].buf.insert(0, "x");
    assert!(matches!(quit(&mut e), Outcome::None));
    assert!(e.notice.as_deref().is_some_and(|n| n.contains("a.txt")));

    // The unsaved file comes into view.
    std::fs::write(dir.path().join("b.txt"), "two\n").unwrap();
    e.open("b.txt", 1).unwrap();
    e.in_sidebar = true;
    assert!(matches!(quit(&mut e), Outcome::None));
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("a.txt"));
    assert!(!e.in_sidebar);
}

#[test]
fn a_clean_buffer_takes_what_was_written_to_its_file() {
    let (dir, mut e) = editor_on("one\n");
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    e.check_disk();
    assert_eq!(e.open[0].buf.text.to_string(), "one\ntwo\n");
    assert!(!e.open[0].buf.dirty());
    assert!(!e.open[0].conflict);
}

#[test]
fn a_buffer_with_edits_keeps_them_and_is_in_conflict_until_reload() {
    let (dir, mut e) = editor_on("one\n");
    e.open[0].buf.insert(0, "x");
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    e.check_disk();
    assert_eq!(e.open[0].buf.text.to_string(), "xone\n");
    assert!(e.open[0].conflict);
    e.run_command("reload");
    assert_eq!(e.open[0].buf.text.to_string(), "one\ntwo\n");
    assert!(!e.open[0].conflict);
    // Undo brings the edits back.
    e.open[0].buf.undo();
    assert_eq!(e.open[0].buf.text.to_string(), "xone\n");
}

pub(super) fn press(e: &mut Editor, keys: &str) {
    for key in crate::edit::spec::keys(keys) {
        e.key(key);
    }
}

#[test]
fn space_w_wraps_long_lines_and_the_view_follows_the_cursor_down_the_rows() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::layout::Rect;
    let long = "abcdefghijklmnopqrstuvwxyz";
    let (_dir, mut e) = editor_on(&format!("{long}\nend\n").repeat(3));
    e.files = false;
    // Three columns of numbers and three of gutter leave ten for the text.
    let area = Rect::new(0, 0, 16, 4);
    let draw = |e: &mut Editor| {
        let mut screen = Screen::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        (0..area.height)
            .map(|y| {
                (6..area.width)
                    .map(|x| screen[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(draw(&mut e), ["abcdefghij", "end", "abcdefghij", "end"]);
    press(&mut e, "<space>w");
    assert_eq!(draw(&mut e), ["abcdefghij", "klmnopqrst", "uvwxyz", "end"]);
    // Four rows down is the second long line; its last row is the fifth row, so the view
    // moves a line.
    press(&mut e, "jjjj$");
    assert_eq!(draw(&mut e), ["end", "abcdefghij", "klmnopqrst", "uvwxyz"]);
}

#[test]
fn dragging_onto_the_bottom_row_selects_past_it_and_the_view_scrolls() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;
    let (_dir, mut e) = editor_on("l0\nl1\nl2\nl3\nl4\nl5\n");
    e.files = false;
    let area = Rect::new(0, 0, 30, 3);
    let draw = |e: &mut Editor| {
        e.draw(
            &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
            area,
        )
    };
    let mouse = |e: &mut Editor, kind, row| {
        e.mouse(MouseEvent {
            kind,
            column: 7,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let head_line = |e: &Editor| e.current().map(|b| b.line_of(b.sel.head)).unwrap();
    draw(&mut e);
    mouse(&mut e, MouseEventKind::Down(MouseButton::Left), 0);
    for _ in 0..2 {
        mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), 2);
        draw(&mut e);
    }
    // Each drag selects a line past the bottom row, and the view keeps a row under it.
    assert_eq!((head_line(&e), e.open[0].top), (5, 4));
    assert_eq!(e.current().unwrap().sel.anchor, 1);
    mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), 0);
    assert_eq!(head_line(&e), 3);
}

#[test]
fn clicking_moves_the_cursor_and_dragging_selects_in_any_mode() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;
    let (_dir, mut e) = editor_on("one\n\ttwo\nthree\n");
    e.files = false;
    let area = Rect::new(0, 0, 30, 6);
    e.draw(
        &mut crate::tui::paint::Canvas::new(&mut Screen::empty(area), area),
        area,
    );
    // The text starts at column 6, after the gutter and the numbers.
    let mouse = |e: &mut Editor, kind, column, row| {
        e.mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let sel = |e: &Editor| e.current().map(|b| (b.sel.anchor, b.sel.head)).unwrap();
    let down = MouseEventKind::Down(MouseButton::Left);
    let drag = MouseEventKind::Drag(MouseButton::Left);
    let up = MouseEventKind::Up(MouseButton::Left);

    press(&mut e, "i");
    // Past the tab's four columns, on the "w" of "two".
    mouse(&mut e, down, 11, 1);
    mouse(&mut e, up, 11, 1);
    assert_eq!((sel(&e), e.keys.mode), ((6, 6), Mode::Insert));

    // Past the end of "one", the cursor goes on its newline.
    mouse(&mut e, down, 20, 0);
    assert_eq!(sel(&e), (3, 3));
    mouse(&mut e, drag, 8, 2);
    mouse(&mut e, up, 8, 2);
    assert_eq!((sel(&e), e.keys.mode), ((3, 11), Mode::Normal));

    press(&mut e, "v");
    mouse(&mut e, down, 6, 0);
    mouse(&mut e, drag, 7, 0);
    assert_eq!((sel(&e), e.keys.mode), ((0, 1), Mode::Select));
    // A double click selects the word, leaving insert mode.
    press(&mut e, "<esc>i");
    for _ in 0..2 {
        mouse(&mut e, down, 12, 1);
        mouse(&mut e, up, 12, 1);
    }
    assert_eq!((sel(&e), e.keys.mode), ((5, 7), Mode::Normal));
}

#[test]
fn ctrl_w_angle_brackets_move_the_divider_until_another_key_and_then_they_indent() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::layout::Rect;
    let (dir, mut e) = editor_on("one\n");
    e.set_files(crate::tui::walk::list(dir.path()));
    let area = Rect::new(0, 0, 120, 10);
    let mut screen = Screen::empty(area);
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    let angle = |e: &mut Editor, c| e.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    let before = e.sidebar_width;
    press(&mut e, "<C-w>");
    angle(&mut e, '<');
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    angle(&mut e, '<');
    assert_eq!(e.files_width.map(|w| w.abs_diff(before)), Some(8));
    assert_eq!(e.open[e.cur].buf.text.to_string(), "one\n");
    press(&mut e, "l");
    angle(&mut e, '>');
    assert_ne!(e.open[e.cur].buf.text.to_string(), "one\n");
}

#[test]
fn ctrl_w_runs_in_a_preview_as_in_the_text_and_leaves_the_preview_keys_alone() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::layout::Rect;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# One\n\ntwo\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.open("a.md", 1).unwrap();
    e.set_files(crate::tui::walk::list(dir.path()));
    let area = Rect::new(0, 0, 120, 10);
    let mut screen = Screen::empty(area);
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    press(&mut e, "<space>p");
    let before = e.sidebar_width;
    press(&mut e, "<C-w>");
    assert!(e.pending_menu().iter().any(|(k, _)| k == "v"));
    press(&mut e, "<lt>");
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    press(&mut e, "<lt>");
    assert_eq!(e.files_width.map(|w| w.abs_diff(before)), Some(8));
    press(&mut e, "j<C-w>x");
    assert!(e.previewing() && e.pending_menu().is_empty());
    press(&mut e, "<esc>");
    assert!(!e.previewing());
    assert_eq!(e.open[e.cur].buf.text.to_string(), "# One\n\ntwo\n");
}

#[test]
fn the_file_tree_hides_on_a_narrow_screen_until_space_b_shows_it() {
    use ratatui::buffer::Buffer as Screen;
    use ratatui::layout::Rect;
    let (dir, mut e) = editor_on("one\n");
    e.set_files(crate::tui::walk::list(dir.path()));
    let draw = |e: &mut Editor, width| {
        let area = Rect::new(0, 0, width, 10);
        let mut screen = Screen::empty(area);
        e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
        e.sidebar_width > 0
    };
    assert!(draw(&mut e, 120));
    assert!(!draw(&mut e, 80));
    press(&mut e, "<space>b");
    assert!(draw(&mut e, 80));
    press(&mut e, "<space>b");
    assert!(!draw(&mut e, 80));
    // Shown by hand, it still goes when the screen gets narrower.
    press(&mut e, "<space>b");
    assert!(draw(&mut e, 80));
    assert!(!draw(&mut e, 76));
    assert!(!draw(&mut e, 80));
}

#[test]
fn space_a_sends_the_selected_lines() {
    let (_dir, mut e) = editor_on("one\ntwo\nthree\n");
    let out = press_last(&mut e, "j<space>a");
    assert!(matches!(out, Outcome::Mention(t) if t == "a.txt:2"));
    press(&mut e, "xx");
    let out = press_last(&mut e, "<space>a");
    assert!(matches!(out, Outcome::Mention(t) if t == "a.txt:2-3"));
}

#[test]
fn space_m_switches_only_to_the_modes_offered_and_the_review_lands_on_the_cursors_line() {
    let (_dir, mut e) = editor_on("one\ntwo\n");
    let out = press_last(&mut e, "j<space>mr");
    assert!(matches!(out, Outcome::Review(p, 2, t) if p == "a.txt" && t == "two"));
    e.modes = vec![mode::Mode::Issues];
    assert!(matches!(press_last(&mut e, "<space>mr"), Outcome::None));
    assert_eq!(e.pending_menu(), []);
    press(&mut e, "<space>m");
    assert_eq!(e.pending_menu(), [("i".to_string(), "issues")]);
    assert!(matches!(press_last(&mut e, "i"), Outcome::Issues));
}

#[test]
fn space_m_switches_from_the_tree_and_a_preview_but_space_types_while_inserting() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
    std::fs::write(dir.path().join("b.txt"), "x\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.browse();
    press(&mut e, "<space>");
    assert_eq!(
        e.pending_menu(),
        [
            ("j".to_string(), "revisions"),
            ("n".to_string(), "notes"),
            ("O".to_string(), "reveal in Finder"),
            ("m".to_string(), "mode")
        ]
    );
    let out = press_last(&mut e, "mr");
    assert!(matches!(out, Outcome::Review(p, 0, _) if p.is_empty()));
    e.open("a.md", 1).unwrap();
    press(&mut e, "<space>p");
    assert!(e.previewing());
    assert!(matches!(press_last(&mut e, "<space>mi"), Outcome::Issues));
    assert!(e.previewing());
    e.open("b.txt", 1).unwrap();
    press(&mut e, "i<space>m<esc>");
    assert_eq!(e.current().unwrap().text.to_string(), " mx\n");
}

#[test]
fn a_preview_has_the_editors_space_menu_less_what_works_on_the_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.open("a.md", 1).unwrap();
    press(&mut e, "<space>p<space>");
    let keys: Vec<String> = e.pending_menu().into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        [
            "o", "/", "'", "f", "b", "m", "a", "n", "p", "j", "O", "d", "s", "S"
        ]
    );
    press(&mut e, "c");
    assert_eq!(e.current().unwrap().text.to_string(), "# Title\n");
    press(&mut e, "<space>p");
    assert!(!e.previewing());
    press(&mut e, "<space>p<space>f");
    assert!(e.in_sidebar);
}

#[test]
fn space_j_asks_for_the_revisions_from_the_text_the_tree_and_a_preview() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# Title\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.browse();
    assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
    e.open("a.md", 1).unwrap();
    assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
    press(&mut e, "<space>p");
    assert!(matches!(press_last(&mut e, "<space>j"), Outcome::Revisions));
}

#[test]
fn s_shows_its_matches_as_the_pattern_is_typed_and_esc_brings_the_selection_back() {
    let (_dir, mut e) = editor_on("ab ab b\n");
    let sels = |e: &Editor| {
        let b = e.current().unwrap();
        let mut all: Vec<(usize, usize)> = std::iter::once(b.sel)
            .chain(b.extra.iter().copied())
            .map(|s| (s.from(), s.to()))
            .collect();
        all.sort();
        all
    };
    press(&mut e, "%sb");
    assert_eq!(sels(&e), [(1, 1), (4, 4), (6, 6)]);
    press(&mut e, "<lt>");
    // `b<` matches nothing yet, so the whole file shows selected again.
    assert_eq!(sels(&e), [(0, 7)]);
    press(&mut e, "<bs><esc>");
    assert_eq!(sels(&e), [(0, 7)]);
    press(&mut e, "sab<ret>");
    assert_eq!(sels(&e), [(0, 1), (3, 4)]);
}

fn press_last(e: &mut Editor, keys: &str) -> Outcome {
    let mut out = Outcome::None;
    for key in crate::edit::spec::keys(keys) {
        out = e.key(key);
    }
    out
}

#[test]
fn alt_enter_opens_behind_the_list_and_space_quote_brings_the_list_back_as_left() {
    let (dir, mut e) = editor_on("one\n");
    for f in ["b.txt", "c.txt"] {
        std::fs::write(dir.path().join(f), "x\n").unwrap();
    }
    e.set_files(crate::tui::walk::list(dir.path()));
    let name = |e: &Editor| e.current().map(|b| b.name.clone()).unwrap();
    press(&mut e, "<space>otxt<down><A-ret>");
    let picked = name(&e);
    assert!(e.finder.is_some() && picked != "a.txt");
    press(&mut e, "<esc>");
    e.open("a.txt", 0).unwrap();
    press(&mut e, "<space>'");
    assert!(e.finder.is_some());
    press(&mut e, "<ret>");
    assert_eq!((name(&e), e.finder.is_none()), (picked, true));
}

#[test]
fn a_file_picked_that_is_gone_says_so_and_a_paste_narrows_the_list() {
    let (dir, mut e) = editor_on("one\n");
    for f in ["b.txt", "c.txt"] {
        std::fs::write(dir.path().join(f), "x\n").unwrap();
    }
    e.set_files(crate::tui::walk::list(dir.path()));
    press(&mut e, "<space>o");
    e.paste("c.txt");
    std::fs::remove_file(dir.path().join("c.txt")).unwrap();
    press(&mut e, "<ret>");
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("a.txt"));
    assert!(
        e.notice
            .as_deref()
            .unwrap()
            .starts_with("couldn't open c.txt: ")
    );
}

#[test]
fn space_f_moves_to_the_file_tree_where_folders_open_and_enter_opens_a_file() {
    let (dir, mut e) = editor_on("one\n");
    std::fs::create_dir(dir.path().join("b")).unwrap();
    std::fs::write(dir.path().join("b/c.txt"), "see\n").unwrap();
    e.set_files(crate::tui::walk::list(dir.path()));
    e.sidebar.reveal("a.txt");
    press(&mut e, "<space>fk");
    assert_eq!(e.sidebar.selected(), Some("b"));
    press(&mut e, "lj");
    assert_eq!(e.sidebar.selected(), Some("b/c.txt"));
    // Keys that edit text do nothing here.
    press(&mut e, "x");
    press(&mut e, "<ret>");
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/c.txt"));
    assert_eq!(e.open[0].buf.text.to_string(), "one\n");
    press(&mut e, "d");
    assert_eq!(e.open[1].buf.text.to_string(), "ee\n");
    press(&mut e, "<space>f<esc>");
    assert_eq!(e.sidebar.selected(), Some("b/c.txt"));
}

#[test]
fn e_opens_a_new_file_that_w_creates_and_close_leaves_the_list_of_files() {
    let (dir, mut e) = editor_on("one\n");
    e.set_files(crate::tui::walk::list(dir.path()));
    let new = dir.path().join("b/new.txt");
    e.run_command(&format!("e {}", new.display()));
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/new.txt"));
    e.open[1].buf.insert(0, "hi\n");
    assert!(matches!(e.run_command("close"), Outcome::None));
    assert_eq!(e.open.len(), 2);
    e.run_command("wa");
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "hi\n");
    assert!(e.sidebar.files().any(|p| p == "b/new.txt"));
    e.run_command("c");
    e.run_command("c");
    assert!(e.open.is_empty());
    assert!(e.in_sidebar && e.finder.is_none());
}

#[test]
fn wc_saves_and_closes_and_close_bang_drops_edits() {
    let (dir, mut e) = editor_on("one\n");
    let path = dir.path().join("a.txt");
    e.open[0].buf.insert(0, "zero\n");
    e.run_command("wc");
    assert!(e.open.is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "zero\none\n");

    e.run_command(&format!("e {}", path.display()));
    e.open[0].buf.insert(0, "dropped\n");
    e.run_command("c!");
    assert!(e.open.is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "zero\none\n");
}

#[test]
fn with_no_file_open_keys_stay_in_the_sidebar_where_n_makes_a_file_in_its_folder() {
    let (dir, mut e) = editor_on("one\n");
    std::fs::create_dir(dir.path().join("b")).unwrap();
    std::fs::write(dir.path().join("b/c.txt"), "see\n").unwrap();
    e.set_files(crate::tui::walk::list(dir.path()));
    e.run_command("close");
    press(&mut e, "<esc>");
    assert!(e.in_sidebar);
    e.sidebar.reveal("b/c.txt");
    press(&mut e, "n");
    assert_eq!(e.prompt().map(|(line, _)| line), Some("new: b/".into()));
    press(&mut e, "new/d.txt<ret>");
    let made = dir.path().join("b/new/d.txt");
    assert_eq!(std::fs::read_to_string(&made).unwrap(), "");
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("b/new/d.txt"));
    assert!(!e.in_sidebar);
    assert!(e.sidebar.files().any(|p| p == "b/new/d.txt"));
    // An existing file opens as it is.
    press(&mut e, "<space>f");
    e.sidebar.reveal("a.txt");
    press(&mut e, "na.txt<ret>");
    assert_eq!(
        e.current().map(|b| b.text.to_string()),
        Some("one\n".into())
    );
}

#[test]
fn a_path_cut_back_from_the_sidebars_folder_makes_the_file_higher_up() {
    let (dir, mut e) = editor_on("one\n");
    std::fs::create_dir_all(dir.path().join("src/sub")).unwrap();
    std::fs::write(dir.path().join("src/sub/c.txt"), "").unwrap();
    e.set_files(crate::tui::walk::list(dir.path()));
    press(&mut e, "<space>f");
    e.sidebar.reveal("src/sub/c.txt");
    press(&mut e, "n<bs><bs><bs><bs>x.txt<ret>");
    assert!(dir.path().join("src/x.txt").is_file());
    press(&mut e, "<space>f");
    e.sidebar.reveal("src/sub/c.txt");
    press(
        &mut e,
        &format!("n{}y.txt<ret>", "<bs>".repeat("src/sub/".len())),
    );
    assert!(dir.path().join("y.txt").is_file());
    assert_eq!(e.current().map(|b| b.name.as_str()), Some("y.txt"));
}

#[test]
fn w_with_a_path_saves_there_and_edits_that_file_after() {
    let (dir, mut e) = editor_on("one\n");
    e.open[0].buf.insert(0, "x");
    let out = std::env::temp_dir().join(format!("lgtm-save-as-{}", std::process::id()));
    e.run_command(&format!("w {}", out.display()));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "xone\n");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(e.open[0].buf.name, out.to_string_lossy());
    std::fs::remove_file(out).unwrap();
}

#[test]
fn the_gutter_has_no_base_for_ignored_files_or_files_outside() {
    let (dir, mut e) = editor_on("one\n");
    std::fs::write(dir.path().join(".gitignore"), "*.log\n").unwrap();
    std::fs::write(dir.path().join("b.log"), "").unwrap();
    e.open("b.log", 1).unwrap();
    e.open("/etc/hostname", 1).unwrap();
    // Not until the files are listed.
    assert!(e.take_base_requests().is_empty());
    e.set_files(crate::tui::walk::list(dir.path()));
    e.bases_stale();
    assert_eq!(e.take_base_requests(), ["a.txt"]);
}

#[test]
fn a_terminal_paste_types_into_insert_mode_the_command_line_or_after_the_selection() {
    let (_dir, mut e) = editor_on("ab\n");
    press(&mut e, "i");
    e.paste("x\r\ny");
    press(&mut e, "<esc>");
    assert_eq!(e.open[0].buf.text.to_string(), "x\nyab\n");
    e.open[0].buf.sel = Sel::point(0);
    e.paste("Z");
    assert_eq!(e.open[0].buf.text.to_string(), "xZ\nyab\n");
    press(&mut e, ":");
    e.paste("w\n");
    assert_eq!(e.prompt.as_ref().map(|p| p.input.text()), Some("w "));
}

#[test]
fn g_n_and_g_p_step_through_the_open_files_and_wrap_around() {
    let (dir, mut e) = editor_on("a\n");
    for name in ["b.txt", "c.txt"] {
        std::fs::write(dir.path().join(name), "x\n").unwrap();
        e.open(name, 1).unwrap();
    }
    let name = |e: &Editor| e.current().map(|b| b.name.clone()).unwrap();
    press(&mut e, "gn");
    assert_eq!(name(&e), "a.txt");
    press(&mut e, "gn");
    assert_eq!(name(&e), "b.txt");
    press(&mut e, "gp");
    press(&mut e, "gp");
    assert_eq!(name(&e), "c.txt");
}

#[test]
fn space_p_shows_a_markdown_file_rendered_and_back_at_the_line_it_scrolled_to() {
    let dir = tempfile::tempdir().unwrap();
    let md: String = (0..40).map(|i| format!("para {i}\n\n")).collect();
    std::fs::write(dir.path().join("a.md"), md).unwrap();
    std::fs::write(dir.path().join("b.txt"), "x\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.open("b.txt", 1).unwrap();
    press(&mut e, " p");
    assert!(!e.previewing());
    assert_eq!(e.notice.as_deref(), Some("not markdown"));
    e.open("a.md", 1).unwrap();
    press(&mut e, " p");
    assert!(e.previewing());
    let area = ratatui::layout::Rect::new(0, 0, 60, 10);
    let mut screen = ratatui::buffer::Buffer::empty(area);
    e.files = false;
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    // Typing doesn't reach the text.
    press(&mut e, "ixjjjj");
    assert!(!e.open[1].buf.dirty());
    press(&mut e, " p");
    assert!(!e.previewing());
    let b = e.current().unwrap();
    assert_eq!(b.line_of(b.sel.head), 4);
}

#[test]
fn space_a_over_a_preview_sends_the_source_lines_of_the_selected_text() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.md"), "# Title\n\nfirst\nsecond\nthird\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.files = false;
    e.open("a.md", 1).unwrap();
    press(&mut e, "<space>p");
    let area = ratatui::layout::Rect::new(0, 0, 60, 10);
    let mut screen = ratatui::buffer::Buffer::empty(area);
    e.draw(&mut crate::tui::paint::Canvas::new(&mut screen, area), area);
    assert!(matches!(press_last(&mut e, "<space>a"), Outcome::None));
    let at = |word: &str| {
        (0..area.height)
            .find_map(|y| {
                let row: String = (0..area.width).map(|x| screen[(x, y)].symbol()).collect();
                row.find(word).map(|x| (x as u16, y))
            })
            .unwrap()
    };
    let (x, y) = at("first second third");
    let mouse = |e: &mut Editor, kind, column| {
        e.mouse(MouseEvent {
            kind,
            column,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
    };
    mouse(&mut e, MouseEventKind::Down(MouseButton::Left), x);
    mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), x + 3);
    mouse(&mut e, MouseEventKind::Up(MouseButton::Left), x + 3);
    let out = press_last(&mut e, "<space>a");
    assert!(matches!(out, Outcome::Mention(t) if t == "a.md:3"));
    // "second third", within the one rendered line.
    mouse(&mut e, MouseEventKind::Down(MouseButton::Left), x + 6);
    mouse(&mut e, MouseEventKind::Drag(MouseButton::Left), x + 17);
    let out = press_last(&mut e, "<space>a");
    assert!(matches!(out, Outcome::Mention(t) if t == "a.md:4-5"));
}

#[test]
fn a_file_opened_while_the_tree_has_the_keys_takes_them() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").unwrap();
    let mut e = Editor::new(dir.path());
    e.browse();
    e.open("a.txt", 1).unwrap();
    press(&mut e, "j");
    let b = e.current().unwrap();
    assert_eq!(b.line_of(b.sel.head), 1);
}
