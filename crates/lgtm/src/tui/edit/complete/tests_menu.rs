//! The menu against everything else that changes the text, the cursors or the file in view.

use std::path::Path;

use lgtm_lsp::{Item, Pos, Range, pos};
use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

use super::tests::{item, menu_on, press, pu, text};
use super::*;

fn line_range(line: u32, from: u32, to: u32) -> Range {
    Range {
        start: Pos { line, col: from },
        end: Pos { line, col: to },
    }
}

fn texts(e: &Editor) -> Vec<String> {
    e.open.iter().map(|o| o.buf.text.to_string()).collect()
}

#[test]
fn a_pick_left_showing_stays_in_its_file_when_another_file_or_line_is_edited() {
    let (dir, mut e) = menu_on("x.pu|;\nkeep\n", pu());
    std::fs::write(dir.path().join("b.txt"), "other\n").unwrap();
    press(&mut e, "<tab>");
    e.open("b.txt", 1).unwrap();
    press(&mut e, "iz<esc>");
    assert_eq!(texts(&e), ["x.push;\nkeep\n", "zother\n"]);

    e.open("a.txt", 2).unwrap();
    press(&mut e, "iyz");
    assert_eq!(text(&e), "x.push;\nyzkeep\n");
    assert!(e.menu.is_none());
}

#[test]
fn a_paste_puts_the_pick_in_first_and_the_next_key_keeps_both() {
    let (_dir, mut e) = menu_on("x.pu|;\n", pu());
    press(&mut e, "<tab>");
    e.paste("ZZ");
    press(&mut e, "q");
    assert_eq!(text(&e), "x.pushZZq;\n");
    assert!(e.menu.is_none());
}

#[test]
fn the_wheel_puts_the_pick_in_instead_of_moving_it() {
    let (_dir, mut e) = menu_on("x.pu|;\n", pu());
    press(&mut e, "<tab>");
    e.mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 0,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(text(&e), "x.push;\n");
    assert!(e.menu.is_none());
}

/// An editor inserting at `|` in `text`, its completions asked for there.
fn asked_at(text: &str) -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let at = text.find('|').unwrap();
    std::fs::write(dir.path().join("a.txt"), text.replace('|', "")).unwrap();
    let mut e = Editor::new(dir.path());
    e.open("a.txt", 1).unwrap();
    e.open[e.cur].buf.sel = Sel::point(at);
    press(&mut e, "i");
    e.ask_completion(None);
    (dir, e)
}

#[test]
fn completions_that_come_after_the_line_changed_are_dropped() {
    let mut push = item("push", "1");
    push.edit = Some((line_range(1, 6, 8), "push".into()));
    let (_dir, mut e) = asked_at("fn f() {\n    x.pu|\n}\n");
    press(&mut e, "<ret>");
    e.completed(vec![push], false, pos::Encoding::Utf16);
    assert!(e.menu.is_none());
    press(&mut e, "<tab><esc>");
    assert!(text(&e).contains("    x.pu\n"), "{}", text(&e));
}

#[test]
fn completions_that_come_after_more_of_the_word_was_typed_narrow_to_it() {
    let (_dir, mut e) = asked_at("x.|;\n");
    press(&mut e, "s");
    e.completed(
        vec![item("pop", "1"), item("sort", "2")],
        false,
        pos::Encoding::Utf16,
    );
    let m = e.menu.as_ref().unwrap();
    assert_eq!(
        (m.from, m.shown.len(), m.item(0).label.as_str()),
        (2, 1, "sort")
    );
    press(&mut e, "<tab><ret>");
    assert_eq!(text(&e), "x.sort;\n");
}

#[test]
fn dot_puts_a_completion_in_again_at_every_cursor() {
    let (_dir, mut e) = menu_on("x.pu|;\ny.pu;\nz.pu;\nw.pu;\n", pu());
    let o = &mut e.open[e.cur];
    o.buf.extra = vec![Sel::point(10)];
    e.menu.as_mut().unwrap().narrow(&o.buf);
    press(&mut e, "<tab><esc>");
    assert_eq!(text(&e), "x.push;\ny.push;\nz.pu;\nw.pu;\n");
    let b = &mut e.open[e.cur].buf;
    b.sel = Sel::point(b.line_start(2) + 4);
    b.extra = vec![Sel::point(b.line_start(3) + 4)];
    press(&mut e, ".");
    assert_eq!(text(&e), "x.push;\ny.push;\nz.push;\nw.push;\n");
}

#[test]
fn an_import_resolving_brings_after_the_pick_went_in_goes_in_then() {
    let (_dir, mut e) = menu_on("x.pu|;\n", pu());
    press(&mut e, "<tab>");
    e.servers.resolve_item.push((7, 0));
    press(&mut e, "<ret>x");
    let mut push = item("push", "1");
    push.more = vec![(line_range(0, 0, 0), "use v::push;\n".into())];
    e.item_resolved(7, Some(push));
    press(&mut e, "y");
    assert_eq!(text(&e), "use v::push;\nx.pushxy;\n");
}

#[test]
fn an_edit_elsewhere_that_ends_before_it_starts_goes_in_over_the_chars_between() {
    let mut b = Buffer::with_text(Path::new("/a.rs"), "a.rs", "ab x.pu;\n");
    b.sel = Sel::point(7);
    let mut push: Item = item("push", "1");
    push.edit = Some((line_range(0, 5, 7), "push".into()));
    push.more = vec![(line_range(0, 2, 1), "Q".into())];
    apply::put(&mut b, &push, 5, pos::Encoding::Utf16, true);
    assert_eq!(b.text.to_string(), "aQ x.push;\n");
}
