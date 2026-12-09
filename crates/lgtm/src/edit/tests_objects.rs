//! Key cases for syntax objects, pairs by syntax, and changes since the base.

use super::buffer::{Buffer, Sel};
use super::keys::{Keys, View};
use super::spec::{buffer_named, keys, run_in};

fn run(name: &str, start: &str, spec: &str) -> String {
    run_in(buffer_named(start, name), spec)
}

/// Presses `spec` with the cursor at the first `at` in `text`, which may hold brackets the
/// marked form can't, and gives the selected text.
fn chosen(name: &str, text: &str, at: &str, spec: &str) -> String {
    let mut b = Buffer::with_text(std::path::Path::new(name), name, text);
    b.sel = Sel::point(text[..text.find(at).expect("at")].chars().count());
    let mut k = Keys::default();
    let view = View {
        height: 10,
        hidden: &[],
        wrap: None,
    };
    for key in keys(spec) {
        k.press(&mut b, key, view);
    }
    b.slice(b.sel.from(), b.sel.to() + 1)
}

fn rs(start: &str, spec: &str) -> String {
    run("t.rs", start, spec)
}

#[test]
fn maf_takes_the_attributes_and_mat_mit_a_type() {
    let src = "#[inline]\nfn a() {\n    x;\n}\n";
    assert_eq!(chosen("t.rs", src, "x", "maf"), src.trim_end());
    assert_eq!(chosen("t.rs", src, "inline", "maf"), src.trim_end());
    let ty = "struct S {\n    [a]: u8,\n}\n";
    assert_eq!(rs(ty, "mat"), "[struct S {\n    a: u8,\n}]\n");
    assert_eq!(rs(ty, "mit"), "struct S {[\n    a: u8,\n]}\n");
}

#[test]
fn mia_is_the_argument_and_maa_takes_its_comma() {
    assert_eq!(rs("f(a, [b], c);", "mia"), "f(a, [b], c);");
    assert_eq!(rs("f(a, [b]b, c);", "maa"), "f(a, [bb, ]c);");
    assert_eq!(rs("f(a, [b]);", "maa"), "f(a[, b]);");
    assert_eq!(rs("fn f([a]: u8) {}", "maa"), "fn f([a: u8]) {}");
    assert_eq!(rs("f(a, [b]b, c);", "maad"), "f(a, [c]);");
}

#[test]
fn mic_is_a_comment_and_mac_the_run_it_is_in() {
    let src = "// a\n// [b]\n\n// c\nfn f() {}\n";
    assert_eq!(rs(src, "mic"), "// a\n[// b]\n\n// c\nfn f() {}\n");
    assert_eq!(rs(src, "mac"), "[// a\n// b]\n\n// c\nfn f() {}\n");
    let docs = "/// a\n/// b\nfn f() {}\n";
    assert_eq!(chosen("t.rs", docs, "b", "mac").trim_end(), "/// a\n/// b");
}

#[test]
fn mat_and_mit_find_tests_by_language() {
    let src = "fn a() {}\n#[test]\nfn b() {\n    x;\n}\n";
    assert_eq!(
        chosen("t.rs", src, "x", "maT"),
        "#[test]\nfn b() {\n    x;\n}"
    );
    assert_eq!(chosen("t.rs", src, "x", "miT"), "\n    x;\n");
    assert_eq!(
        rs("fn a() {\n    [x];\n}\n", "maT"),
        "fn a() {\n    [x];\n}\n"
    );
    let py = "def test_a():\n    [x]\n";
    assert_eq!(run("t.py", py, "miT"), "def test_a():\n    [x]\n");
    assert_eq!(run("t.py", py, "maT"), "[def test_a():\n    x]\n");
    let ts = "it(\"a\", () => {\n  x();\n});\n";
    assert_eq!(
        chosen("t.ts", ts, "x", "maT"),
        ts.trim_end().trim_end_matches(';')
    );
    let go = "package a\nfunc TestA(t *T) {\n\t[x]()\n}\n";
    assert_eq!(
        run("a_test.go", go, "maT"),
        "package a\n[func TestA(t *T) {\n\tx()\n}]\n"
    );
}

#[test]
fn mie_is_an_element_or_a_key_or_value() {
    assert_eq!(chosen("t.rs", "let v = [1, 2, 3];", "2", "mae"), "2, ");
    assert_eq!(chosen("t.rs", "let v = [1, 2, 3];", "3", "mae"), ", 3");
    let json = "{\"a\": 1, \"b\": [2, 3]}";
    assert_eq!(chosen("t.json", json, "1", "mie"), "1");
    assert_eq!(chosen("t.json", json, "1", "mae"), "\"a\": 1, ");
    assert_eq!(chosen("t.json", json, "3", "mae"), ", 3");
    let py = "d = {'a': [1], 'b': 2}\n";
    assert_eq!(run("t.py", py, "mie"), "d = {'a': [1], 'b': 2}\n");
    assert_eq!(run("t.py", py, "mae"), "d = {['a': 1, ]'b': 2}\n");
}

#[test]
fn objects_do_nothing_without_a_grammar() {
    assert_eq!(run("t.txt", "f(a, [b])", "maa"), "f(a, [b])");
}

#[test]
fn brackets_go_to_the_next_and_previous_object() {
    let src = "fn a() {\n    [x];\n}\nfn b() {}\nfn c() {}\n";
    assert_eq!(
        rs(src, "]f"),
        "fn a() {\n    x;\n}\n[fn b() {}]\nfn c() {}\n"
    );
    assert_eq!(
        rs(src, "2]f"),
        "fn a() {\n    x;\n}\nfn b() {}\n[fn c() {}]\n"
    );
    assert_eq!(
        rs(src, "]f]f[f"),
        "fn a() {\n    x;\n}\n[<fn b() {}]\nfn c() {}\n"
    );
    assert_eq!(
        rs(src, "v]f"),
        "fn a() {\n    [x;\n}\nfn b() {}]\nfn c() {}\n"
    );
    assert_eq!(rs("[f](a, b);", "]a]a"), "f(a, [b]);");
    assert_eq!(rs("[x];\n// c\n", "]c"), "x;\n[// c]\n");
    assert_eq!(run("t.txt", "[a]\nb", "]f"), "[a]\nb");
}

#[test]
fn pairs_by_syntax_know_strings_and_mm_finds_the_close_around() {
    assert_eq!(rs("let s = \"a[b]\";", "mdm"), "let s = a[b];");
    assert_eq!(rs("f(\"a\", [\"]b\");", "mi\""), "f(\"a\", \"[b]\");");
    assert_eq!(rs("f(a[b]c);", "mm"), "f(abc[)];");
    assert_eq!(rs("f(\"(\", [(]a));", "mm"), "f(\"(\", (a[)]);");
    assert_eq!(rs("f(x, [\"]y\");", "mm"), "f(x, \"y[\"]);");
}

#[test]
fn mm_on_a_quote_or_bar_the_syntax_doesnt_pair_goes_to_the_close_around() {
    let lifetime = "fn f<'a>(x: &[']a u8) {}";
    assert_eq!(rs(lifetime, "mm"), "fn f<'a>(x: &'a u8[)] {}");
    assert_eq!(chosen("t.rs", "fn a() { a || b; }", "|", "mm"), "}");
}

fn based(base: &str, start: &str, spec: &str) -> String {
    let mut b = buffer_named(start, "t.txt");
    b.base = Some(base.into());
    run_in(b, spec)
}

#[test]
fn g_keys_go_to_changes_since_the_base() {
    let base = "a\nb\nc\nd\ne\nf\n";
    let text = "[a]\nB\nc\nd\nE\nF\n";
    assert_eq!(based(base, text, "]g"), "a\n[B\n]c\nd\nE\nF\n");
    assert_eq!(based(base, text, "]g]g"), "a\nB\nc\nd\n[E\nF\n]");
    assert_eq!(based(base, text, "]g]g[g"), "a\n[<B\n]c\nd\nE\nF\n");
    assert_eq!(based(base, text, "]G"), "a\nB\nc\nd\n[E\nF\n]");
    assert_eq!(
        based(base, "a\nB\nc\nd\nE\n[F]\n", "[G"),
        "a\n[B\n]c\nd\nE\nF\n"
    );
    assert_eq!(
        based(base, "a\nB\nc\nd\nE\n[F]\n", "mig"),
        "a\nB\nc\nd\n[E\nF\n]"
    );
    assert_eq!(
        based(base, "a\nB\n[c]\nd\nE\nF\n", "mag"),
        "a\nB\n[c]\nd\nE\nF\n"
    );
    assert_eq!(run("t.txt", "[a]\nb", "]g"), "[a]\nb");
}
