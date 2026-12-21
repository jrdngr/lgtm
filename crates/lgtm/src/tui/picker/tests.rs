use lgtm_core::jj::LogCommit;
use ratatui::crossterm::event::KeyModifiers;

use super::draw::ago;
use super::*;

fn commit(change: &str, divergent: bool) -> LogRow {
    LogRow {
        graph: vec!["○  ".into()],
        commit: Some(LogCommit {
            commit_id: format!("{change}-commit"),
            change_id: change.into(),
            unique: 2,
            name: None,
            description: String::new(),
            bookmarks: vec![],
            author: String::new(),
            time: 0.0,
            working_copy: false,
            immutable: false,
            conflict: false,
            divergent,
            empty: false,
            workspaces: vec![],
        }),
    }
}

fn press(p: &mut Picker, code: KeyCode) -> Outcome {
    p.key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn opened(o: Outcome) -> String {
    match o {
        Outcome::Open(Target::Revset(r)) => r,
        _ => panic!("nothing opened"),
    }
}

#[test]
fn enter_opens_the_commit_or_the_range_oldest_first() {
    let graph_only = LogRow {
        graph: vec!["│".into()],
        commit: None,
    };
    let mut p = Picker::default();
    p.loaded(Ok(vec![
        commit("aaa", false),
        graph_only,
        commit("bbb", true),
        commit("ccc", false),
    ]));
    press(&mut p, KeyCode::Char('j'));
    // The line of graph alone is skipped.
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "bbb-commit");
    press(&mut p, KeyCode::Char('J'));
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "ccc::bbb-commit");
    press(&mut p, KeyCode::Esc);
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "ccc");
}

#[test]
fn a_new_change_takes_the_cursor_once_and_other_reloads_keep_it() {
    let log = |at: &str| {
        ["new", "aaa", "bbb"]
            .iter()
            .map(|c| {
                let mut row = commit(c, false);
                row.commit.as_mut().unwrap().working_copy = *c == at;
                row
            })
            .collect::<Vec<_>>()
    };
    let mut p = Picker::default();
    p.loaded(Ok(log("bbb")));
    press(&mut p, KeyCode::Char('j'));
    p.to_working_copy = true;
    p.loaded(Ok(log("new")));
    assert_eq!(p.id(p.sel).as_deref(), Some("new"));
    press(&mut p, KeyCode::Char('j'));
    p.loaded(Ok(log("new")));
    assert_eq!(p.id(p.sel).as_deref(), Some("aaa"));
}

#[test]
fn focus_clears_the_range_and_puts_the_cursor_on_a_commit() {
    let mut p = Picker::default();
    p.loaded(Ok(vec![
        commit("aaa", false),
        commit("bbb", false),
        commit("ccc", false),
    ]));
    press(&mut p, KeyCode::Char('J'));
    p.focus("ccc-commit");
    assert!(!p.anchored());
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "ccc");
    press(&mut p, KeyCode::Char('K'));
    p.focus("zzz-commit");
    assert!(!p.anchored());
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "bbb");
}

#[test]
fn a_commit_takes_two_lines_with_its_join_on_the_second() {
    let mut fork = commit("bbb", false);
    fork.graph = vec!["│ ○  ".into(), "├─╯  ".into()];
    let mut plain = commit("ccc", false);
    plain.graph = vec!["○  ".into(), "│  ".into()];
    let mut p = Picker::default();
    p.loaded(Ok(vec![fork, plain]));
    let (lines, cursor) = p.lines();
    let shown: Vec<_> = lines.iter().map(|&(_, line)| line).collect();
    assert_eq!(shown, [0, 1, 0, 1]);
    assert_eq!(cursor, 0);
    press(&mut p, KeyCode::Char('j'));
    assert_eq!(p.lines().1, 2);
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "ccc");
}

#[test]
fn a_click_on_either_line_of_a_commit_picks_it_and_a_second_click_opens_it() {
    let mut p = Picker::default();
    p.loaded(Ok(vec![commit("aaa", false), commit("bbb", false)]));
    // The log's first line is under its title row.
    p.area = Rect::new(0, 5, 40, 10);
    assert!(matches!(p.click(8), Outcome::None));
    assert!(matches!(p.click(7), Outcome::None));
    assert_eq!(opened(p.click(6)), "aaa");
    // Below the last line does nothing.
    assert!(matches!(p.click(10), Outcome::None));
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "aaa");
}

fn version(id: &str, label: Option<&str>) -> (lgtm_core::jj::Version, Option<String>) {
    let v = lgtm_core::jj::Version {
        commit_id: id.into(),
        clock: "15:00".into(),
    };
    (v, label.map(str::to_string))
}

#[test]
fn s_shows_every_changes_snapshots_and_j_walks_through_them() {
    let mut p = Picker::default();
    p.loaded(Ok(vec![commit("aaa", false), commit("bbb", false)]));
    match press(&mut p, KeyCode::Char('v')) {
        Outcome::Versions(revs) => assert_eq!(revs, ["aaa", "bbb"]),
        _ => panic!("no versions asked for"),
    }
    p.versions_loaded("aaa", Ok(vec![version("a1", Some("one"))]));
    p.versions_loaded(
        "bbb",
        Ok(vec![version("b2", None), version("b1", Some("two"))]),
    );
    press(&mut p, KeyCode::Char('j'));
    assert!(matches!(
        press(&mut p, KeyCode::Enter),
        Outcome::Open(Target::Between { from, .. }) if from == "a1"
    ));
    press(&mut p, KeyCode::Char('j'));
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "bbb");
    // The unlabeled version stays hidden.
    press(&mut p, KeyCode::Char('j'));
    assert!(matches!(
        press(&mut p, KeyCode::Enter),
        Outcome::Open(Target::Between { from, to, .. }) if from == "b1" && to == "bbb"
    ));
    press(&mut p, KeyCode::Char('v'));
    assert_eq!(opened(press(&mut p, KeyCode::Enter)), "bbb");
}

#[test]
fn ages_round_down_to_the_largest_unit() {
    assert_eq!(ago(59.0), "59s");
    assert_eq!(ago(7200.0), "2h");
    assert_eq!(ago(86400.0 * 9.0), "1w");
}
