use super::*;

/// Runs `f` on `text` with the cursor at `|`, and gives the result with `|` at the
/// cursor.
fn run(f: fn(&str, usize) -> Option<Edit>, text: &str) -> Option<String> {
    let at = text.chars().position(|c| c == '|').expect("a cursor");
    let text: String = text.chars().filter(|c| *c != '|').collect();
    let edit = f(&text, at)?;
    let mut out: Vec<char> = edit.apply(&text).chars().collect();
    out.insert(edit.cursor, '|');
    Some(out.into_iter().collect())
}

/// Like `run`, with `‸` as the cursor, for tables.
fn run_t(f: fn(&str, usize) -> Option<Edit>, text: &str) -> Option<String> {
    let at = text.chars().position(|c| c == '‸').expect("a cursor");
    let text: String = text.chars().filter(|c| *c != '‸').collect();
    let edit = f(&text, at)?;
    let mut out: Vec<char> = edit.apply(&text).chars().collect();
    out.insert(edit.cursor, '‸');
    Some(out.into_iter().collect())
}

#[test]
fn enter_goes_on_with_the_same_bullet_the_next_number_or_letter_and_an_empty_box() {
    let cases = [
        ("- a|", "- a\n- |"),
        ("  * a|", "  * a\n  * |"),
        ("+   a|", "+   a\n+   |"),
        ("9. a|", "9. a\n10. |"),
        ("1) a|", "1) a\n2) |"),
        ("a. x|", "a. x\nb. |"),
        ("C) x|", "C) x\nD) |"),
        ("- [x] done|", "- [x] done\n- [ ] |"),
        ("1. [ ] a|", "1. [ ] a\n2. [ ] |"),
        ("- ab|cd", "- ab\n- |cd"),
        ("> quote|", "> quote\n> |"),
        ("> > deep|", "> > deep\n> > |"),
    ];
    for (from, to) in cases {
        assert_eq!(run(enter, from).as_deref(), Some(to), "{from}");
    }
}

#[test]
fn enter_on_an_empty_item_or_quote_ends_it_and_elsewhere_does_nothing() {
    assert_eq!(run(enter, "- a\n- |").as_deref(), Some("- a\n|"));
    assert_eq!(run(enter, "- a\n- [ ] |").as_deref(), Some("- a\n|"));
    assert_eq!(run(enter, "> a\n> |").as_deref(), Some("> a\n|"));
    assert_eq!(run(enter, "plain|"), None);
    // Before the marker's text, Enter is plain.
    assert_eq!(run(enter, "|- a"), None);
    assert_eq!(run(enter, "---|"), None);
}

#[test]
fn enter_in_an_ordered_list_renumbers_the_items_after_it_but_not_nested_ones() {
    let from = "1. a|\n2. b\n   1. inner\n3. c\n\npara\n4. other";
    let to = "1. a\n2. |\n3. b\n   1. inner\n4. c\n\npara\n4. other";
    assert_eq!(run(enter, from).as_deref(), Some(to));
}

#[test]
fn renumber_fixes_a_list_from_its_first_item_whichever_line_the_cursor_is_on() {
    let text = "x\n\n3. a\n5. b\n   more\n|9. c\n- d";
    assert_eq!(
        run(renumber, text).as_deref(),
        Some("x\n\n3. a\n4. b\n   more\n|5. c\n- d")
    );
    assert_eq!(run(renumber, "1. a\n2. |b"), None);
    assert_eq!(run(renumber, "a\n- |b\n- c"), None);
}

#[test]
fn toggle_check_flips_a_box_and_gives_a_plain_item_one() {
    assert_eq!(run(toggle_check, "- [ ] a|").as_deref(), Some("- [x] a|"));
    assert_eq!(
        run(toggle_check, "  1. [X] |a").as_deref(),
        Some("  1. [ ] |a")
    );
    assert_eq!(run(toggle_check, "- a|").as_deref(), Some("- [ ] a|"));
    assert_eq!(run(toggle_check, "|- a").as_deref(), Some("|- [ ] a"));
    assert_eq!(run(toggle_check, "plain|"), None);
}

#[test]
fn smart_on_a_reference_writes_its_note_at_the_bottom_or_goes_to_the_one_there() {
    assert_eq!(
        run(smart, "Body[^a]| text.\n").as_deref(),
        Some("Body[^a] text.\n\n[^a]: |\n")
    );
    assert_eq!(
        run(smart, "B[^|a] c[^b].\n\n[^b]: one\n").as_deref(),
        Some("B[^a] c[^b].\n\n[^b]: one\n[^a]: |\n")
    );
    assert_eq!(
        run(smart, "B[^a]|.\n\n[^a]: note\n").as_deref(),
        Some("B[^a].\n\n[^a]: |note\n")
    );
    assert_eq!(run(smart, "B[^a].|"), None);
}

#[test]
fn smart_after_a_bare_caret_numbers_a_new_footnote() {
    assert_eq!(
        run(smart, "A[^1] b[^|\n\n[^1]: one\n").as_deref(),
        Some("A[^1] b[^2]\n\n[^1]: one\n[^2]: |\n")
    );
    assert_eq!(run(smart, "x[^|").as_deref(), Some("x[^1]\n\n[^1]: |"));
}

#[test]
fn smart_on_a_note_goes_back_to_its_reference() {
    assert_eq!(
        run(smart, "See[^n] and [^m].\n\n[^m]: em|\n").as_deref(),
        Some("See[^n] and [^m]|.\n\n[^m]: em\n")
    );
}

#[test]
fn smart_in_a_header_without_a_delimiter_starts_a_column() {
    assert_eq!(
        run_t(smart, "| Name      ‸").as_deref(),
        Some("| Name      | ‸")
    );
    assert_eq!(run_t(smart, "| Name‸").as_deref(), Some("| Name | ‸"));
}

#[test]
fn smart_in_a_row_pads_the_cell_to_its_column_and_moves_to_the_next() {
    let from = "| Name      | Age |\n| --- | :-: |\n| Bob‸";
    let to = "| Name      | Age |\n| --------- | :-: |\n| Bob       | ‸";
    assert_eq!(run_t(smart, from).as_deref(), Some(to));
    let from = "| Name      | Age |\n| --- | --- |\n| Bob       | 4‸";
    let to = "| Name      | Age |\n| --------- | --- |\n| Bob       | 4   |\n| ‸";
    assert_eq!(run_t(smart, from).as_deref(), Some(to));
}

#[test]
fn smart_widens_a_column_whose_cell_outgrows_the_header() {
    let from = "| A   | B |\n|---|--:|\n| longer‸";
    let to = "| A      | B   |\n| ------ | --: |\n| longer | ‸";
    assert_eq!(run_t(smart, from).as_deref(), Some(to));
}

#[test]
fn enter_at_a_header_adds_its_delimiter_and_at_a_row_starts_another() {
    assert_eq!(
        run_t(enter, "| Name      | Age |‸").as_deref(),
        Some("| Name      | Age |\n| --------- | --- |\n| ‸")
    );
    assert_eq!(
        run_t(enter, "| a |\n| --- |\n| b |‸").as_deref(),
        Some("| a |\n| --- |\n| b |\n| ‸")
    );
}
