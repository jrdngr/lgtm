use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::Modifier;

use super::render::render;
use super::*;
use crate::theme::PANEL;

fn texts(md: &str, width: usize) -> Vec<String> {
    render(md, width)
        .iter()
        .map(|l| l.text().trim_end().to_string())
        .collect()
}

#[test]
fn headings_lose_their_hashes_and_the_top_two_levels_get_a_rule() {
    let lines = render("# Title\n\n## Part\n\n### Small\n", 10);
    let t: Vec<String> = lines.iter().map(|l| l.text()).collect();
    assert_eq!(
        t,
        ["Title", "━━━━━━━━━━", "", "Part", "──────────", "", "Small"]
    );
    assert!(lines[0].runs[0].style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn paragraphs_wrap_at_words_and_keep_inline_styles() {
    let lines = render("one **two** three four\nfive", 14);
    assert_eq!(
        lines.iter().map(|l| l.text()).collect::<Vec<_>>(),
        ["one two three", "four five"]
    );
    let two = lines[0]
        .runs
        .iter()
        .find(|r| r.text.contains("two"))
        .unwrap();
    assert!(two.style.add_modifier.contains(Modifier::BOLD));
    let one = &lines[0].runs[0];
    assert!(!one.style.add_modifier.contains(Modifier::BOLD));
}

#[test]
fn lists_get_bullets_numbers_and_checkboxes_and_wrapped_items_line_up() {
    let md = "- a long item here\n  - inner\n\n1. first\n2. second\n\n- [ ] todo\n- [x] done\n";
    assert_eq!(
        texts(md, 12),
        [
            "• a long",
            "  item here",
            "  ◦ inner",
            "",
            "1. first",
            "2. second",
            "",
            "☐ todo",
            "☑ done",
        ]
    );
}

#[test]
fn code_blocks_fill_their_lines_and_map_each_to_its_source_line() {
    let lines = render("text\n\n```rust\nfn a() {}\nlet b = 1;\n```\n", 20);
    let code: Vec<_> = lines.iter().filter(|l| l.fill == Some(PANEL)).collect();
    assert_eq!(
        code.iter().map(|l| l.text()).collect::<Vec<_>>(),
        [" fn a() {}", " let b = 1;"]
    );
    assert_eq!(code.iter().map(|l| l.src).collect::<Vec<_>>(), [3, 4]);
}

#[test]
fn quotes_keep_their_bar_on_every_line_between_paragraphs() {
    assert_eq!(texts("> one\n>\n> two\n", 20), ["▌ one", "▌", "▌ two"]);
}

#[test]
fn tables_line_up_their_columns_with_rules_between_rows_and_wrap_cells_that_cannot_fit() {
    let md = "| name | n |\n|---|--:|\n| alpha | 1 |\n| b | 22 |\n";
    assert_eq!(
        texts(md, 40),
        [
            " name  │   n",
            "───────┼─────",
            " alpha │   1",
            "───────┼─────",
            " b     │  22",
        ]
    );
    // The bar and spaces take five of eleven columns, which leaves three for each.
    assert_eq!(
        texts(md, 11),
        [
            " nam │   n",
            " e   │",
            "─────┼─────",
            " alp │   1",
            " ha  │",
            "─────┼─────",
            " b   │  22",
        ]
    );
    let md = "| who | does |\n|---|---|\n| ci | runs the tests |\n";
    assert_eq!(&texts(md, 16)[2..], [" ci  │ runs the", "     │ tests"]);
}

#[test]
fn links_are_found_where_they_were_drawn() {
    use ratatui::buffer::Buffer;
    let md = "see [docs](https://x.dev) now";
    let area = Rect::new(0, 0, 40, 3);
    let mut screen = Buffer::empty(area);
    let mut p = Preview::new(0);
    p.draw(&mut Canvas::new(&mut screen, area), area, md, 1);
    // Two columns of margin, then "see ".
    assert_eq!(p.link_at(6, 0), Some("https://x.dev"));
    assert_eq!(p.link_at(5, 0), None);
    assert_eq!(p.link_at(10, 0), None);
}

#[test]
fn it_opens_at_the_source_line_given_and_tells_the_line_at_its_top() {
    use ratatui::buffer::Buffer;
    let md: String = (0..30).map(|i| format!("para {i}\n\n")).collect();
    let area = Rect::new(0, 0, 40, 5);
    let mut screen = Buffer::empty(area);
    let mut p = Preview::new(20);
    p.draw(&mut Canvas::new(&mut screen, area), area, &md, 1);
    assert_eq!(p.src_line(), 20);
    assert_eq!(p.key(KeyEvent::from(KeyCode::Char('j'))), Outcome::None);
    assert_eq!(p.src_line(), 20, "the blank row after para 10 maps to it");
    p.key(KeyEvent::from(KeyCode::Char('j')));
    assert_eq!(p.src_line(), 22);
    p.key(KeyEvent::from(KeyCode::Char('g')));
    p.key(KeyEvent::from(KeyCode::Char('e')));
    assert_eq!(p.top, p.lines.len() - 5);
    p.key(KeyEvent::from(KeyCode::Char(' ')));
    assert_eq!(p.key(KeyEvent::from(KeyCode::Char('p'))), Outcome::Close);
}

#[test]
fn a_drag_selects_rendered_text_across_lines_and_a_click_clears_it() {
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let md = "first line here\n\nsecond **line** too";
    let area = Rect::new(0, 0, 40, 4);
    let mut screen = Buffer::empty(area);
    let mut p = Preview::new(0);
    p.draw(&mut Canvas::new(&mut screen, area), area, md, 1);
    // Two columns of margin: column 8 is the "l" of "line"; row 2 is the second paragraph.
    p.mouse(MouseEventKind::Down(MouseButton::Left), 8, 0, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 7, 2, false);
    p.mouse(MouseEventKind::Up(MouseButton::Left), 7, 2, false);
    assert_eq!(p.selection(), "line here\n\nsecond");
    p.draw(&mut Canvas::new(&mut screen, area), area, md, 1);
    assert_eq!(screen[(8, 0)].bg, SEL);
    assert_eq!(screen[(7, 0)].bg, BG);

    p.mouse(MouseEventKind::Down(MouseButton::Left), 3, 0, false);
    p.mouse(MouseEventKind::Up(MouseButton::Left), 3, 0, false);
    assert_eq!(p.selection(), "");
}

#[test]
fn an_extending_click_after_a_scroll_stretches_the_selection() {
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let md: String = (0..20).map(|i| format!("para {i}\n\n")).collect();
    let area = Rect::new(0, 0, 40, 4);
    let mut screen = Buffer::empty(area);
    let mut p = Preview::new(0);
    p.draw(&mut Canvas::new(&mut screen, area), area, &md, 1);
    p.mouse(MouseEventKind::Down(MouseButton::Left), 2, 0, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 7, 0, false);
    p.mouse(MouseEventKind::Up(MouseButton::Left), 7, 0, false);
    p.scroll(6);
    p.mouse(MouseEventKind::Down(MouseButton::Left), 7, 2, true);
    p.mouse(MouseEventKind::Up(MouseButton::Left), 7, 2, true);
    assert_eq!(
        p.selection(),
        "para 0\n\npara 1\n\npara 2\n\npara 3\n\npara 4"
    );
}

#[test]
fn a_drag_on_the_top_row_scrolls_up_and_keeps_selecting() {
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let md: String = (0..20).map(|i| format!("para {i}\n\n")).collect();
    let area = Rect::new(0, 2, 40, 4);
    let mut screen = Buffer::empty(Rect::new(0, 0, 40, 6));
    // Opens with source line 4, "para 2", at the top.
    let mut p = Preview::new(4);
    p.draw(&mut Canvas::new(&mut screen, area), area, &md, 1);
    p.mouse(MouseEventKind::Down(MouseButton::Left), 7, 4, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 2, 2, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 2, 0, false);
    assert_eq!(p.top, 2);
    assert_eq!(p.selection(), "para 1\n\npara 2\n\npara 3");
}

#[test]
fn a_selection_tells_the_source_lines_of_the_wrapped_lines_it_covers() {
    use ratatui::buffer::Buffer;
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let md = "intro\n\nalpha beta\ngamma delta\nepsilon\n";
    // Ten columns of text: "alpha beta", "gamma", "delta epsilon" won't fit on one.
    let area = Rect::new(0, 0, 14, 8);
    let mut screen = Buffer::empty(area);
    let mut p = Preview::new(0);
    p.draw(&mut Canvas::new(&mut screen, area), area, md, 1);
    assert_eq!(p.selected_src(), None);
    // Row 4 is "delta", from source line 3; row 5 is "epsilon", from line 4.
    p.mouse(MouseEventKind::Down(MouseButton::Left), 3, 4, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 4, 4, false);
    assert_eq!(p.selection(), "el");
    assert_eq!(p.selected_src(), Some((3, 3)));
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 4, 5, false);
    assert_eq!(p.selected_src(), Some((3, 4)));
    // From the end of "intro" across the blank row: the blank row adds no line.
    p.mouse(MouseEventKind::Down(MouseButton::Left), 2, 0, false);
    p.mouse(MouseEventKind::Drag(MouseButton::Left), 20, 1, false);
    assert_eq!(p.selected_src(), Some((0, 0)));
}
