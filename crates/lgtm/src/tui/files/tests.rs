use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;

fn tree(paths: &[&str]) -> FileTree {
    let mut t = FileTree::default();
    t.set_listing(Listing {
        files: paths.iter().map(|p| p.to_string()).collect(),
        ..Listing::default()
    });
    t
}

fn shown(t: &FileTree) -> Vec<String> {
    t.rows
        .iter()
        .map(|r| match r {
            Row::Dir {
                name, depth, open, ..
            } => {
                format!(
                    "{}{}{name}/",
                    "  ".repeat(*depth),
                    if *open { "-" } else { "+" }
                )
            }
            Row::File { name, depth, .. } => format!("{}{name}", "  ".repeat(*depth)),
        })
        .collect()
}

const PATHS: &[&str] = &[
    "README.md",
    "justfile",
    "src/main.tsx",
    "src-tauri/crates/lgtm/src/main.rs",
    "src-tauri/crates/lgtm/src/tui/editor.rs",
    "src-tauri/crates/lgtm/Cargo.toml",
    "CLAUDE.md",
];

#[test]
fn folders_come_first_and_names_sort_ignoring_case() {
    let t = tree(PATHS);
    assert_eq!(
        shown(&t),
        [
            "+src/",
            "+src-tauri/crates/lgtm/",
            "CLAUDE.md",
            "justfile",
            "README.md"
        ]
    );
}

#[test]
fn a_scoped_tree_shows_only_its_folder_and_keeps_paths_from_the_root() {
    let mut t = tree(PATHS);
    t.set_scope("src-tauri/crates/lgtm");
    assert_eq!(shown(&t), ["+src/", "Cargo.toml"]);
    assert_eq!(t.rows[0].path(), "src-tauri/crates/lgtm/src");
    let files: Vec<&String> = t.files().collect();
    assert_eq!(files.len(), 3);
    t.set_query("edit".into());
    assert_eq!(
        t.selected(),
        Some("src-tauri/crates/lgtm/src/tui/editor.rs")
    );
    t.set_query("src/".into());
    assert_eq!(t.matched, 2);
}

#[test]
fn reveal_opens_the_folders_down_to_a_file() {
    let mut t = tree(PATHS);
    t.reveal("src-tauri/crates/lgtm/src/tui/editor.rs");
    assert_eq!(
        shown(&t)[1..5],
        [
            "-src-tauri/crates/lgtm/",
            "  -src/",
            "    -tui/",
            "      editor.rs"
        ]
    );
    assert_eq!(
        t.selected(),
        Some("src-tauri/crates/lgtm/src/tui/editor.rs")
    );
}

#[test]
fn a_search_shows_only_matches_with_their_folders_open() {
    let mut t = tree(PATHS);
    for c in "main".chars() {
        t.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    assert_eq!(
        shown(&t),
        [
            "-src/",
            "  main.tsx",
            "-src-tauri/crates/lgtm/src/",
            "  main.rs"
        ]
    );
    assert_eq!(t.matched, 2);
    let picked = t.selected().map(str::to_string);
    t.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(t.query.is_empty());
    assert_eq!(t.selected().map(str::to_string), picked);
}

#[test]
fn a_search_puts_the_cursor_on_the_best_match() {
    let mut t = tree(&["a/edit_tests.rs", "b/edit.rs", "c/sendItems.ts"]);
    t.set_query("edit".into());
    assert_eq!(t.selected(), Some("b/edit.rs"));
    // A slash matches folders too.
    t.set_query("c/send".into());
    assert_eq!(t.selected(), Some("c/sendItems.ts"));
}

#[test]
fn a_search_with_slashes_shows_the_folder_it_names() {
    let mut t = tree(&[
        "services/auth/docs/services/a.md",
        "services/auth/docs/services/b.md",
        "services/auth/docs/other.md",
        "services/billing/docs/services/c.md",
    ]);
    t.set_query("auth/docs/services".into());
    assert_eq!(t.matched, 2);
    assert_eq!(t.selected(), Some("services/auth/docs/services/a.md"));
    t.set_query("auth/docs/oth".into());
    assert_eq!(t.matched, 1);
    t.set_query("/auth".into());
    assert_eq!(t.matched, 0);
    t.set_query("docs/".into());
    assert_eq!(t.matched, 4);
}

#[test]
fn a_click_opens_a_folder_or_a_file() {
    let mut t = tree(PATHS);
    t.area = Rect::new(0, 5, 30, 10);
    assert!(matches!(t.click(5), Outcome::None));
    assert_eq!(shown(&t)[..2], ["-src/", "  main.tsx"]);
    assert!(matches!(t.click(6), Outcome::Open(p) if p == "src/main.tsx"));
    assert!(matches!(t.click(40), Outcome::None));
}

#[test]
fn enter_toggles_a_folder_and_left_goes_up_to_it() {
    let mut t = tree(PATHS);
    let press = |t: &mut FileTree, code| t.key(KeyEvent::new(code, KeyModifiers::NONE));
    press(&mut t, KeyCode::Enter);
    assert_eq!(shown(&t)[..2], ["-src/", "  main.tsx"]);
    press(&mut t, KeyCode::Down);
    press(&mut t, KeyCode::Left);
    assert_eq!(t.selected(), Some("src"));
    press(&mut t, KeyCode::Left);
    assert_eq!(shown(&t)[0], "+src/");
    assert!(matches!(press(&mut t, KeyCode::Enter), Outcome::None));
    press(&mut t, KeyCode::Down);
    assert_eq!(t.selected(), Some("src/main.tsx"));
    assert!(matches!(press(&mut t, KeyCode::Enter), Outcome::Open(p) if p == "src/main.tsx"));
}

#[test]
fn files_made_or_removed_outside_make_the_listing_stale() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/a.rs"), "").unwrap();
    let mut t = FileTree::default();
    t.set_listing(Listing {
        root: dir.path().to_path_buf(),
        files: vec!["src/a.rs".into(), "gone.rs".into()],
        ..Listing::default()
    });
    assert!(!t.stale(&["src/a.rs".into(), "src".into()]));
    assert!(t.stale(&["gone.rs".into()]));
    std::fs::write(dir.path().join("src/new.rs"), "").unwrap();
    assert!(t.stale(&["src/new.rs".into()]));
    std::fs::create_dir(dir.path().join("empty")).unwrap();
    assert!(t.stale(&["empty".into()]));
}

#[test]
fn ignored_files_show_dimmed_and_an_ignored_folder_is_read_when_opened() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("target/debug")).unwrap();
    std::fs::write(dir.path().join("target/out"), "").unwrap();
    let mut t = FileTree::default();
    t.set_listing(Listing {
        root: dir.path().to_path_buf(),
        files: vec!["a.rs".into()],
        ignored: vec!["a.log".into()],
        ignored_dirs: vec!["target".into()],
        ..Listing::default()
    });
    let dimmed = |t: &FileTree| -> Vec<(String, bool)> {
        t.rows
            .iter()
            .map(|r| match r {
                Row::Dir { path, ignored, .. } | Row::File { path, ignored, .. } => {
                    (path.clone(), *ignored)
                }
            })
            .collect()
    };
    assert_eq!(
        dimmed(&t),
        [
            ("target".to_string(), true),
            ("a.log".into(), true),
            ("a.rs".into(), false)
        ]
    );
    assert_eq!(t.files().collect::<Vec<_>>(), ["a.rs"]);
    t.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(shown(&t)[..3], ["-target/", "  +debug/", "  out"]);
    assert!(t.is_ignored("target/debug/new.rs"));
    assert!(!t.is_ignored("src/new.rs"));
    // A new listing reads the folders that were open again.
    t.set_listing(Listing {
        root: dir.path().to_path_buf(),
        files: vec!["a.rs".into(), "b.rs".into()],
        ignored: vec![],
        ignored_dirs: vec!["target".into()],
        ..Listing::default()
    });
    assert_eq!(shown(&t)[..3], ["-target/", "  +debug/", "  out"]);
}

#[test]
fn files_made_in_an_ignored_folder_make_the_listing_stale_once_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("local/notes")).unwrap();
    std::fs::create_dir_all(dir.path().join("target")).unwrap();
    let mut t = FileTree::default();
    t.set_listing(Listing {
        root: dir.path().to_path_buf(),
        ignored_dirs: vec!["local".into(), "target".into()],
        ..Listing::default()
    });
    std::fs::write(dir.path().join("target/out"), "").unwrap();
    std::fs::write(dir.path().join("local/notes/plan.md"), "").unwrap();
    assert!(!t.stale(&["target/out".into(), "local/notes/plan.md".into()]));
    t.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(shown(&t)[..2], ["-local/", "  +notes/"]);
    assert!(!t.stale(&["local/notes/plan.md".into()]));
    t.key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    t.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(shown(&t)[..3], ["-local/", "  -notes/", "    plan.md"]);
    std::fs::write(dir.path().join("local/notes/decisions.md"), "").unwrap();
    assert!(t.stale(&["local/notes/decisions.md".into()]));
    assert!(!t.stale(&["target/out".into()]));
}

#[test]
fn a_walk_finishing_after_a_later_one_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "").unwrap();
    let older = crate::tui::walk::list(dir.path());
    std::fs::write(dir.path().join("new.rs"), "").unwrap();
    let newer = crate::tui::walk::list(dir.path());
    let mut t = FileTree::default();
    t.set_listing(newer);
    t.set_listing(older);
    assert_eq!(shown(&t), ["a.rs", "new.rs"]);
}

#[test]
fn empty_folders_show_in_the_tree() {
    let mut t = FileTree::default();
    t.set_listing(Listing {
        files: vec!["src/a.rs".into()],
        empty_dirs: vec!["docs".into()],
        ..Listing::default()
    });
    assert_eq!(shown(&t), ["+docs/", "+src/"]);
    assert!(!t.is_ignored("docs"));
}

#[test]
fn a_file_selected_before_the_listing_gets_the_cursor_once_it_lands() {
    let mut t = FileTree::default();
    t.set_open_folders(&["src".into()]);
    t.select("src/main.tsx");
    t.set_listing(Listing {
        files: PATHS.iter().map(|p| p.to_string()).collect(),
        ..Listing::default()
    });
    assert_eq!(t.selected(), Some("src/main.tsx"));
}
