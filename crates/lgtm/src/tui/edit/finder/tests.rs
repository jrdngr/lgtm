use super::*;
use crate::tui::paint::Canvas;
use ratatui::layout::Rect;

fn typed(f: &mut Finder, text: &str) {
    for c in text.chars() {
        f.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn paths(list: &[&str]) -> Vec<(String, bool)> {
    list.iter().map(|p| (p.to_string(), false)).collect()
}

#[test]
fn files_narrow_by_fuzzy_match_and_enter_opens_the_best() {
    let mut f = Finder::new(
        Pick::Files,
        Path::new("."),
        paths(&["src/versions.rs", "src/review/mod.rs", "README.md"]),
    );
    assert_eq!(f.items.len(), 3);
    typed(&mut f, "revmod");
    assert_eq!(f.items.len(), 1);
    let enter = f.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(enter, Outcome::Pick(it, How::Here) if it.path == "src/review/mod.rs"));
}

fn found(f: &mut Finder) -> Vec<Item> {
    f.search.as_mut().unwrap().settle();
    (0..f.len()).filter_map(|n| f.item(n)).collect()
}

#[test]
fn a_search_lists_each_line_holding_the_text() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "fn one() {}\n    let Two = 2;\n").unwrap();
    std::fs::write(dir.path().join("b.rs"), "two\n").unwrap();
    std::fs::write(dir.path().join("bin"), b"two\0").unwrap();
    let mut f = Finder::new(Pick::Grep, dir.path(), paths(&["a.rs", "b.rs", "bin"]));
    typed(&mut f, "two");
    let items = found(&mut f);
    let at: Vec<(&str, Option<u32>, &str)> = items
        .iter()
        .map(|it| (it.path.as_str(), it.line, it.text.as_str()))
        .collect();
    assert_eq!(
        at,
        [("a.rs", Some(2), "let Two = 2;"), ("b.rs", Some(1), "two")]
    );
    assert_eq!(items[0].hits, [4, 5, 6]);
    f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    f.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    typed(&mut f, "Two");
    let enter = f.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        matches!(enter, Outcome::Pick(it, How::Here) if it.path == "a.rs" && it.line == Some(2))
    );
}

#[test]
fn ctrl_r_searches_for_a_regex_and_back() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "one\nt.o\ntwo\n").unwrap();
    let mut f = Finder::new(Pick::Grep, dir.path(), paths(&["a.rs"]));
    typed(&mut f, "t.o");
    assert_eq!((f.regex(), found(&mut f).len()), (Some(false), 1));
    press(&mut f, "<A-r>");
    assert_eq!((f.regex(), found(&mut f).len()), (Some(true), 2));
    press(&mut f, "<A-r>");
    assert_eq!(found(&mut f).len(), 1);
}

#[test]
fn alt_i_takes_in_ignored_files_and_leaves_them_out_again() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("target")).unwrap();
    std::fs::write(dir.path().join("a.rs"), "two\n").unwrap();
    std::fs::write(dir.path().join("target/b.rs"), "two\n").unwrap();
    let mut f = Finder::new(Pick::Grep, dir.path(), paths(&["a.rs"]));
    typed(&mut f, "two");
    assert_eq!(found(&mut f).len(), 1);
    let alt_i = KeyEvent::new(KeyCode::Char('i'), KeyModifiers::ALT);
    f.key(alt_i);
    assert!(f.with_ignored());
    let mut paths: Vec<String> = found(&mut f).into_iter().map(|it| it.path).collect();
    paths.sort();
    assert_eq!(paths, ["a.rs", "target/b.rs"]);
    f.key(alt_i);
    assert_eq!(found(&mut f).len(), 1);
}

fn press(f: &mut Finder, keys: &str) -> Vec<usize> {
    crate::edit::spec::keys(keys)
        .into_iter()
        .map(|k| {
            f.key(k);
            f.sel
        })
        .collect()
}

#[test]
fn tab_steps_through_the_list_wrapping_and_pages_go_by_the_rows_shown() {
    let names: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut f = Finder::new(Pick::Files, Path::new("."), paths(&names));
    f.rows = 4;
    assert_eq!(press(&mut f, "<S-tab><tab><tab>"), [9, 0, 1]);
    f.key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
    assert_eq!(f.sel, 5);
    assert_eq!(press(&mut f, "<C-d><C-u>"), [9, 5]);
    f.key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
    assert_eq!(f.sel, 1);
    assert_eq!(press(&mut f, "<end><home><up><C-p><down>"), [9, 0, 9, 8, 9]);
}

#[test]
fn alt_enter_opens_behind_the_list_and_ctrl_s_ctrl_v_in_splits() {
    let mut f = Finder::new(Pick::Files, Path::new("."), paths(&["a.rs", "b.rs"]));
    f.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    let how = |out| match out {
        Outcome::Pick(it, how) => Some((it.path, how)),
        _ => None,
    };
    let alt_enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT);
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    assert_eq!(how(f.key(alt_enter)), Some(("b.rs".into(), How::Behind)));
    let below = Some(("b.rs".into(), How::Split { right: false }));
    assert_eq!(how(f.key(ctrl('s'))), below);
    let right = Some(("b.rs".into(), How::Split { right: true }));
    assert_eq!(how(f.key(ctrl('v'))), right);
}

#[test]
fn a_pipe_is_neither_searched_nor_shown() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "two\n").unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe"))
        .status();
    assert!(made.unwrap().success());
    let root = dir.path().to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    // Reading a pipe with no writer waits forever, so this fails rather than hangs.
    std::thread::spawn(move || {
        let mut f = Finder::new(Pick::Grep, &root, paths(&["pipe", "a.rs"]));
        typed(&mut f, "two");
        let found = found(&mut f).len();
        let mut f = Finder::new(Pick::Files, &root, paths(&["pipe"]));
        let area = Rect::new(0, 0, 100, 20);
        let mut screen = ratatui::buffer::Buffer::empty(area);
        f.draw(&mut Canvas::new(&mut screen, area), area, &[]);
        tx.send(found).unwrap();
    });
    let found = rx.recv_timeout(std::time::Duration::from_secs(5));
    assert_eq!(found, Ok(1));
}
