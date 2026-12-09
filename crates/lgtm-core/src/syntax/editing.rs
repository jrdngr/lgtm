//! What the editors need to know about a language while typing: how it comments, and where
//! a line break should indent. Offsets are bytes.

use super::langs::lang_of;
use super::parse;

/// How a language writes a comment: a token that starts a line comment, else a pair that
/// wraps one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comment {
    Line(&'static str),
    Block(&'static str, &'static str),
}

/// How `path`'s language comments, or none for plain text.
pub fn comment(path: &str, source: &str) -> Option<Comment> {
    Some(match lang_of(path, source)? {
        "rs" | "ts" | "tsx" | "js" | "go" | "swift" | "scss" | "gorp" => Comment::Line("//"),
        "py" | "yaml" | "toml" | "sh" | "make" | "hcl" | "dockerfile" | "roc" | "just" | "ini" => {
            Comment::Line("#")
        }
        "sql" => Comment::Line("--"),
        "css" => Comment::Block("/*", "*/"),
        "html" | "md" => Comment::Block("<!--", "-->"),
        _ => return None,
    })
}

/// The line comment the line starting at byte `line_start` begins with, for a new line to
/// carry on: the longest of the language's tokens that starts its text and starts a comment
/// there, so not one inside a string. A script's `#!` line has none.
pub fn line_comment(path: &str, source: &str, line_start: usize) -> Option<&'static str> {
    let Comment::Line(token) = comment(path, source)? else {
        return None;
    };
    let line = source[line_start..].split('\n').next().unwrap_or("");
    let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
    let text = &line[lead..];
    if line_start == 0 && text.starts_with("#!") {
        return None;
    }
    let tokens: &[&'static str] = match lang_of(path, source) {
        Some("rs") => &["//", "///", "//!"],
        _ => &[token],
    };
    let token = tokens
        .iter()
        .filter(|t| text.starts_with(**t))
        .max_by_key(|t| t.len())?;
    let at = line_start + lead;
    let in_comment = parse(path, source).is_none_or(|parsed| {
        let mut node = parsed.root().descendant_for_byte_range(at, at + 1);
        while let Some(n) = node {
            if n.kind().contains("comment") {
                return true;
            }
            node = n.parent();
        }
        false
    });
    in_comment.then_some(*token)
}

/// Whether a line break at `at` goes inside a bracket opened earlier on its line, or after
/// a colon that starts a block in Python or YAML: the new line takes one more indent.
pub fn opens(path: &str, source: &str, at: usize) -> bool {
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let colon = matches!(lang_of(path, source), Some("py" | "yaml"));
    if colon && source[line_start..at].trim_end().ends_with(':') {
        return true;
    }
    let Some(parsed) = parse(path, source) else {
        return false;
    };
    let mut node = parsed.root().descendant_for_byte_range(at, at);
    while let Some(n) = node {
        if n.start_byte() < line_start {
            return false;
        }
        let bracket = n
            .child(0)
            .is_some_and(|c| !c.is_named() && matches!(c.kind(), "{" | "[" | "("));
        // A TOML table's node runs past its `[name]`, which closes before the break.
        let closed = (0..n.child_count())
            .filter_map(|i| n.child(i))
            .any(|c| !c.is_named() && matches!(c.kind(), "}" | "]" | ")") && c.end_byte() <= at);
        if bracket && !closed && n.start_byte() < at && n.end_byte() > at {
            return true;
        }
        node = n.parent();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opens_at_bar(path: &str, marked: &str) -> bool {
        let at = marked.find('|').expect("a bar");
        opens(path, &marked.replace('|', ""), at)
    }

    #[test]
    fn a_break_inside_a_bracket_opened_on_the_line_indents() {
        assert!(opens_at_bar("a.rs", "fn a() {|}\n"));
        assert!(opens_at_bar("a.rs", "fn a() {\n    f(|x);\n}\n"));
        assert!(opens_at_bar("a.ts", "const a = [|];\n"));
    }

    #[test]
    fn a_break_after_a_toml_table_header_does_not_indent() {
        assert!(!opens_at_bar("a.toml", "[dependencies]|\na = \"1\"\n"));
        assert!(opens_at_bar("a.toml", "a = [|]\n"));
    }

    #[test]
    fn a_break_after_a_closed_statement_or_in_a_string_does_not() {
        assert!(!opens_at_bar("a.rs", "fn a() {\n    f(x);|\n}\n"));
        assert!(!opens_at_bar("a.rs", "fn a() {\n    let s = \"{|\";\n}\n"));
        assert!(!opens_at_bar("a.rs", "fn a(\n    x: u8,|\n) {}\n"));
    }

    #[test]
    fn python_and_yaml_indent_after_a_colon() {
        assert!(opens_at_bar("a.py", "def a():|\n"));
        assert!(opens_at_bar("a.yaml", "key:|\n"));
        assert!(!opens_at_bar("a.rs", "a:|\n"));
    }

    #[test]
    fn a_line_comment_carries_on_with_its_longest_token_only_in_a_comment() {
        let src = "fn a() {\n    /// doc\n    // note\n    let s = \"// no\";\n}\n";
        let start = |n: usize| src.split_inclusive('\n').take(n).map(str::len).sum();
        assert_eq!(line_comment("a.rs", src, start(1)), Some("///"));
        assert_eq!(line_comment("a.rs", src, start(2)), Some("//"));
        assert_eq!(line_comment("a.rs", src, start(3)), None);
        assert_eq!(line_comment("a.py", "  # x\n", 0), Some("#"));
        assert_eq!(line_comment("a.sh", "#!/bin/sh\n", 0), None);
        assert_eq!(line_comment("a.css", "/* x */\n", 0), None);
    }

    #[test]
    fn comment_tokens_follow_the_language() {
        assert_eq!(comment("a.rs", ""), Some(Comment::Line("//")));
        assert_eq!(comment("Makefile", ""), Some(Comment::Line("#")));
        assert_eq!(comment("x", "#!/bin/sh\n"), Some(Comment::Line("#")));
        assert_eq!(comment("a.css", ""), Some(Comment::Block("/*", "*/")));
        assert_eq!(comment("a.txt", ""), None);
    }
}
