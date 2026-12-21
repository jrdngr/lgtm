use super::fold;
use super::keys::{Keys, View};
use super::motion;
use super::spec::{buffer_named, check, keys, marked};

/// Key cases for the modal editor, by group: start, keys, expected.
const KEY_CASES: &str = include_str!("key_cases.json");

#[test]
fn key_cases() {
    let groups: std::collections::BTreeMap<String, Vec<(String, String, String)>> =
        serde_json::from_str(KEY_CASES).expect("key cases parse");
    for cases in groups.values() {
        let cases: Vec<(&str, &str, &str)> = cases
            .iter()
            .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
            .collect();
        check(&cases);
    }
}

fn run_rs(start: &str, spec: &str) -> String {
    super::spec::run_in(buffer_named(start, "t.rs"), spec)
}

#[test]
fn mif_and_maf_select_the_function_around_the_cursor() {
    let src = "fn a() {\n    let [x] = 1;\n}\n";
    assert_eq!(run_rs(src, "mif"), "fn a() {[\n    let x = 1;\n]}\n");
    assert_eq!(run_rs(src, "maf"), "[fn a() {\n    let x = 1;\n}]\n");
}

#[test]
fn alt_o_grows_to_syntax_nodes_and_alt_i_steps_back() {
    let src = "fn a() { f([x] + 1); }";
    assert_eq!(run_rs(src, "<A-o>"), "fn a() { f([x + 1]); }");
    assert_eq!(run_rs(src, "<A-o><A-o>"), "fn a() { f[(x + 1)]; }");
    assert_eq!(run_rs(src, "<A-o><A-o><A-i>"), "fn a() { f([x + 1]); }");
    assert_eq!(run_rs(src, "<A-o><A-o><A-i><A-i>"), src);
}

fn spans(name: &str, text: &str) -> Vec<(usize, usize)> {
    fold::ranges(name, text)
        .iter()
        .map(|r| (r.start, r.end))
        .collect()
}

#[test]
fn rust_folds_cover_items_bodies_and_use_runs() {
    let src = "use a;\nuse b;\n\nfn f() {\n    if x {\n        y();\n    }\n}\n";
    assert_eq!(spans("t.rs", src), vec![(0, 1), (3, 7), (4, 6)]);
}

#[test]
fn typescript_and_markdown_fold_by_syntax() {
    let ts = "import a from \"a\";\nimport b from \"b\";\nfunction f() {\n  return 1;\n}\n";
    assert_eq!(spans("t.ts", ts), vec![(0, 1), (2, 4)]);
    let md = "# A\ntext\n\n## B\nmore\n";
    let md_spans = spans("t.md", md);
    assert!(md_spans.contains(&(0, 4)), "{md_spans:?}");
    assert!(md_spans.contains(&(3, 4)), "{md_spans:?}");
}

#[test]
fn files_without_a_grammar_fold_by_indent() {
    let txt = "a\n  b\n\n  c\n    d\ne\n";
    assert_eq!(spans("t.txt", txt), vec![(0, 4), (3, 4)]);
}

#[test]
fn a_folds_depth_counts_the_ranges_around_it() {
    let txt = "a\n  b\n    c\n  d\n    e\nf\n  g\n";
    let depths: Vec<(usize, usize)> = fold::ranges("t.txt", txt)
        .iter()
        .map(|r| (r.start, r.depth))
        .collect();
    assert_eq!(depths, [(0, 0), (1, 1), (3, 1), (5, 0)]);
}

#[test]
fn folds_toggle_hide_lines_and_reveal_the_cursor() {
    let b = buffer_named("a\n  b\n  c\n    d\ne\n", "t.txt");
    let mut f = fold::Folds::default();
    f.set(fold::ranges("t.txt", &b.text.to_string()));
    f.apply(fold::Fold::Toggle, 0);
    assert_eq!(f.visible(b.last_line()), vec![0, 4]);
    f.apply(fold::Fold::Toggle, 0);
    assert_eq!(f.visible(b.last_line()), vec![0, 1, 2, 3, 4]);
    f.apply(fold::Fold::CloseAll, 0);
    assert_eq!(f.hidden(), vec![(0, 3)]);
    f.reveal(3);
    assert_eq!(f.visible(b.last_line()), vec![0, 1, 2, 3, 4]);
}

#[test]
fn j_steps_over_a_closed_fold() {
    let mut b = buffer_named("[a]\n  b\n  c\nd", "t.txt");
    let mut k = Keys::default();
    for key in keys("j") {
        k.press(
            &mut b,
            key,
            View {
                height: 10,
                hidden: &[(0, 2)],
                wrap: None,
            },
        );
    }
    assert_eq!(marked(&b, k.mode), "a\n  b\n  c\n[d]");
}

#[test]
fn j_and_k_move_by_screen_rows_when_lines_wrap() {
    // At 8 columns, "the cat sat on" wraps after "the cat " into "sat on".
    let mut b = buffer_named("the [c]at sat on\nx", "t.txt");
    let mut k = Keys::default();
    let view = View {
        height: 10,
        hidden: &[],
        wrap: Some(8),
    };
    let mut press = |b: &mut super::buffer::Buffer, spec: &str| {
        for key in keys(spec) {
            k.press(b, key, view);
        }
        marked(b, k.mode)
    };
    assert_eq!(press(&mut b, "j"), "the cat sat [o]n\nx");
    assert_eq!(press(&mut b, "j"), "the cat sat on\n[x]");
    assert_eq!(press(&mut b, "k"), "the cat sat [o]n\nx");
    assert_eq!(press(&mut b, "k"), "the [c]at sat on\nx");
}

/// Presses `spec` on a buffer named `name` holding `text` with the cursor at `at`, and gives
/// its text and cursor.
fn md(name: &str, text: &str, at: usize, spec: &str) -> (String, usize) {
    use super::buffer::{Buffer, Sel};
    use super::keys::{Keys, View};
    let mut b = Buffer::with_text(std::path::Path::new(name), name, text);
    b.sel = Sel::point(at);
    let mut k = Keys::default();
    let view = View {
        height: 10,
        hidden: &[],
        wrap: None,
    };
    for key in keys(spec) {
        k.press(&mut b, key, view);
    }
    (b.text.to_string(), b.sel.head)
}

#[test]
fn markdown_enter_continues_lists_only_in_markdown_files() {
    assert_eq!(md("a.md", "1. a\n", 0, "Ab<ret>c<esc>").0, "1. ab\n2. c\n");
    assert_eq!(md("a.txt", "1. a\n", 0, "Ab<ret>c<esc>").0, "1. ab\nc\n");
}

#[test]
fn markdown_space_x_toggles_a_checkbox_and_undo_takes_it_back() {
    assert_eq!(md("a.md", "- [ ] a\n", 6, "<space>x").0, "- [x] a\n");
    assert_eq!(md("a.md", "- [ ] a\n", 6, "<space>x<C-z>").0, "- [ ] a\n");
    assert_eq!(md("a.txt", "- [ ] a\n", 6, "<space>x").0, "- [ ] a\n");
}

#[test]
fn markdown_shift_tab_writes_a_footnote_and_goes_back_to_its_reference() {
    let (text, at) = md("a.md", "See[^1].\n", 4, "<S-tab>");
    assert_eq!(text, "See[^1].\n\n[^1]: \n");
    assert_eq!(at, 16);
    let (text, at) = md("a.md", "See[^1].\n", 4, "<S-tab>inote<esc><S-tab>");
    assert_eq!(text, "See[^1].\n\n[^1]: note\n");
    assert_eq!(at, 7);
}

#[test]
fn markdown_deleting_an_item_renumbers_the_list() {
    assert_eq!(md("a.md", "1. a\n2. b\n3. c\n", 5, "xd").0, "1. a\n2. c\n");
}

fn run_py(start: &str, spec: &str) -> String {
    super::spec::run_in(buffer_named(start, "t.py"), spec)
}

#[test]
fn space_c_comments_lines_at_their_least_indent_and_back() {
    let src = "fn a() {\n    [if x {\n        y();\n    }]\n}\n";
    let on = "fn a() {\n    [// if x {\n    //     y();\n    // }]\n}\n";
    assert_eq!(run_rs(src, "<space>c"), on);
    assert_eq!(run_rs(on, "<space>c"), src);
    assert_eq!(run_py("[x] = 1\n", "<space>c"), "# [x] = 1\n");
}

#[test]
fn enter_o_and_capital_o_carry_a_line_comment_on() {
    let src = "fn a() {\n    // one [t]wo\n}\n";
    assert_eq!(
        run_rs(src, "i<ret>x<esc>"),
        "fn a() {\n    // one \n    // x[t]wo\n}\n"
    );
    assert_eq!(
        run_rs(src, "ox<esc>"),
        "fn a() {\n    // one two\n    // x[\n]}\n"
    );
    assert_eq!(
        run_rs(src, "Ox<esc>"),
        "fn a() {\n    // x[\n]    // one two\n}\n"
    );
    assert_eq!(run_rs("/// doc[.]\n", "ox<esc>"), "/// doc.\n/// x[\n]");
    assert_eq!(run_py("  # [a]\n", "ox<esc>"), "  # a\n  # x[\n]");
}

#[test]
fn a_comment_carries_on_only_from_a_comment_line_after_its_token() {
    assert_eq!(run_rs("    [/]/ a\n", "i<ret><esc>"), "    \n    [/]/ a\n");
    assert_eq!(
        run_rs("let s = \"// [a]\";\n", "ox<esc>"),
        "let s = \"// a\";\nx[\n]"
    );
    assert_eq!(run_rs("[a]\n", "ox<esc>"), "a\nx[\n]");
}

#[test]
fn capital_i_and_a_on_an_empty_line_take_the_indent_a_new_line_would() {
    let src = "fn a() {\n[\n]}\n";
    assert_eq!(run_rs(src, "Ax<esc>"), "fn a() {\n    x[\n]}\n");
    assert_eq!(run_rs(src, "I<esc>"), src);
}

#[test]
fn space_c_skips_blank_lines_and_mixed_lines_comment_all() {
    let src = "[// a\n\nb]\n";
    assert_eq!(run_rs(src, "<space>c"), "[// // a\n\n// b]\n");
}

#[test]
fn enter_inside_a_pair_puts_the_closer_on_its_own_line() {
    let src = "fn a() [{]}\n";
    assert_eq!(run_rs(src, "a<ret>x<esc>;"), "fn a() {\n    [x]\n}\n");
    assert_eq!(
        run_rs("    f([x])\n", "i<ret>y<esc>"),
        "    f(\n        y[x])\n"
    );
}

#[test]
fn a_typed_bracket_and_enter_indent_the_next_line() {
    let src = "fn a() [{]\n";
    assert_eq!(run_rs(src, "ox<esc>"), "fn a() {\n    x[\n]");
    assert_eq!(
        run_py("def a()[:]\n", "a<ret>x<esc>;"),
        "def a():\n    [x]\n"
    );
    assert_eq!(
        run_rs("    f([x]);\n", "a<ret>y<esc>;"),
        "    f(x\n        [y]\n    );\n"
    );
}

#[test]
fn a_new_line_from_a_blank_line_takes_the_indent_of_the_code_above() {
    let src = "fn a() {\n    if x {\n        y();\n    }\n[\n]}\n";
    let want = "fn a() {\n    if x {\n        y();\n    }\n\n    z[\n]}\n";
    assert_eq!(run_rs(src, "oz<esc>"), want);
    assert_eq!(run_rs(src, "i<ret>z<esc>"), want);
    assert_eq!(
        run_rs(src, "Oz<esc>"),
        "fn a() {\n    if x {\n        y();\n    }\n    z[\n]\n}\n"
    );
    assert_eq!(
        run_rs("fn a() {\n\n[\n]}\n", "oz<esc>"),
        "fn a() {\n\n\n    z[\n]}\n"
    );
}

#[test]
fn enter_after_a_closed_line_keeps_its_indent() {
    assert_eq!(
        run_rs("    f(x)[;]\n", "a<ret>y<esc>;"),
        "    f(x);\n    [y]\n"
    );
}

#[test]
fn the_indent_unit_follows_the_file_else_its_language() {
    let ts = |text: &str| motion::indent_unit(&buffer_named(text, "t.ts"));
    assert_eq!(ts("a {\n  b {\n    c\n  }\n}\n"), "  ");
    assert_eq!(ts("a\n"), "  ");
    assert_eq!(ts("a {\n    b\n}\n"), "    ");
    assert_eq!(motion::indent_unit(&buffer_named("a\n", "t.rs")), "    ");
    assert_eq!(motion::indent_unit(&buffer_named("a\n\tb\n", "t.go")), "\t");
}

#[test]
fn aligned_lines_dont_outvote_the_blocks_for_the_indent_unit() {
    let text = "impl A {\n    fn f() {\n        g(\"\n           x\n              y\n                 z\n\");\n    }\n}\n";
    assert_eq!(motion::indent_unit(&buffer_named(text, "t.rs")), "    ");
}

#[test]
fn a_multi_line_paste_takes_the_indent_at_the_cursor() {
    let paste = |start: &str, text: &str| {
        let mut b = super::spec::buffer(start);
        let mut k = Keys::default();
        k.mode = super::keys::Mode::Insert;
        k.put_text(&mut b, text);
        b.text.to_string()
    };
    // Lines with no indent of their own.
    assert_eq!(
        paste("fn a() {\n    [x]\n}", "if b {\n    c();\n}\n"),
        "fn a() {\n    if b {\n        c();\n    }\n    x\n}"
    );
    // Copied from a first line's first non-blank, the rest keeping their indent.
    assert_eq!(
        paste("    [x]", "if b {\n            c();\n        }"),
        "    if b {\n        c();\n    }x"
    );
    // Whole lines with their indent, pasted at the start of an indented line.
    assert_eq!(
        paste("  [x]", "        a\n            b\n\n        c"),
        "  a\n      b\n\n  cx"
    );
    // After code on the line, the first line goes in as it is.
    assert_eq!(paste("  let y = [x]", "f(\n  1)"), "  let y = f(\n    1)x");
}

fn matches(start: &str, pattern: &str, split: bool) -> String {
    let mut b = buffer_named(start, "t.txt");
    let mut k = Keys::default();
    k.select_matches(&mut b, pattern, split);
    marked(&b, k.mode)
}

#[test]
fn s_selects_each_match_inside_each_selection() {
    assert_eq!(matches("[foo bar foo]", "fo+", false), "[foo] bar «foo»");
    assert_eq!(matches("«é x» [é x]", "é", false), "«é» x [é] x");
    assert_eq!(matches("[abc]", "z", false), "[abc]");
}

#[test]
fn capital_s_splits_each_selection_on_matches() {
    assert_eq!(matches("[a, b,c]", ", *", true), "[a], «b»,«c»");
}
