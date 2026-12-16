//! Syntax objects for the editors' `mi`, `ma`, `]` and `[`: functions, types, arguments,
//! comments, tests and entries, and the pairs of delimiters around a place. Ranges are
//! bytes, the end past the last.

use tree_sitter::Node;

use super::parse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    Function,
    /// Structs, classes, traits, interfaces and the like.
    Type,
    /// A parameter or an argument in a list of them.
    Argument,
    Comment,
    Test,
    /// An element of an array, list or tuple, or a key and value.
    Entry,
}

/// An object's whole extent and its inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spans {
    around: (usize, usize),
    inside: (usize, usize),
}

/// The smallest `obj` around `start..end`: all of it, or inside it.
pub fn select(
    path: &str,
    text: &str,
    start: usize,
    end: usize,
    obj: Object,
    around: bool,
) -> Option<(usize, usize)> {
    let parsed = parse(path, text)?;
    let mut node = parsed.root().descendant_for_byte_range(start, end)?;
    // Attributes belong to the item after them.
    if let Some(item) = attributed(node) {
        node = item;
    }
    loop {
        if let Some(s) = spans(node, text, obj, start) {
            return Some(if around { s.around } else { s.inside });
        }
        node = node.parent()?;
    }
}

/// The first `obj` that starts after `at`, or the last that ends by `at`.
pub fn next(
    path: &str,
    text: &str,
    at: usize,
    obj: Object,
    forward: bool,
) -> Option<(usize, usize)> {
    let found = all(path, text, obj)?;
    if forward {
        found
            .into_iter()
            .filter(|&(s, _)| s > at)
            .min_by_key(|&(s, e)| (s, std::cmp::Reverse(e)))
    } else {
        found
            .into_iter()
            .filter(|&(_, e)| e <= at)
            .max_by_key(|&(s, e)| (e, std::cmp::Reverse(s)))
    }
}

/// Every `obj` in `text`, in no order. None when `path` has no grammar.
fn all(path: &str, text: &str, obj: Object) -> Option<Vec<(usize, usize)>> {
    let parsed = parse(path, text)?;
    let mut found = Vec::new();
    let mut stack = vec![parsed.root()];
    while let Some(node) = stack.pop() {
        if let Some(s) = spans(node, text, obj, node.start_byte()) {
            found.push(match obj {
                Object::Argument | Object::Entry => (node.start_byte(), node.end_byte()),
                _ => s.around,
            });
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    Some(found)
}

/// The lines from 0 that each `obj` in `text` starts on, first to last, once each.
pub fn start_lines(path: &str, text: &str, obj: Object) -> Vec<u32> {
    let mut starts: Vec<usize> = all(path, text, obj)
        .unwrap_or_default()
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    starts.sort_unstable();
    let mut lines: Vec<u32> = Vec::new();
    let (mut line, mut at) = (0u32, 0usize);
    for s in starts {
        line += text.as_bytes()[at..s]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32;
        at = s;
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    lines
}

/// Delimiters that pair up: brackets, quotes, and the bars around a Rust closure's
/// parameters.
const PAIRS: &[(u8, u8)] = &[
    (b'(', b')'),
    (b'[', b']'),
    (b'{', b'}'),
    (b'<', b'>'),
    (b'"', b'"'),
    (b'\'', b'\''),
    (b'`', b'`'),
    (b'|', b'|'),
];

/// The pairs of delimiters around `start..end`, innermost first, as the bytes of their open
/// and close chars: nodes whose first and last children are a pair. None when `path` has no
/// grammar.
pub fn pairs(path: &str, text: &str, start: usize, end: usize) -> Option<Vec<(usize, usize)>> {
    let parsed = parse(path, text)?;
    let mut out = Vec::new();
    let mut node = parsed.root().descendant_for_byte_range(start, end);
    let bytes = text.as_bytes();
    while let Some(n) = node {
        let count = n.child_count();
        if count >= 2
            && let (Some(first), Some(last)) = (n.child(0), n.child(count - 1))
        {
            let one = |c: Node| c.end_byte() == c.start_byte() + 1;
            let (o, c) = (first.start_byte(), last.start_byte());
            if one(first) && one(last) && PAIRS.contains(&(bytes[o], bytes[c])) {
                out.push((o, c));
            }
        }
        node = n.parent();
    }
    Some(out)
}

/// The item an attribute is on, when `node` is in an attribute.
fn attributed(node: Node) -> Option<Node> {
    let mut attr = node;
    while attr.kind() != "attribute_item" {
        attr = attr.parent()?;
    }
    let mut next = attr.next_named_sibling();
    while let Some(n) = next.filter(|n| n.kind() == "attribute_item" || is_comment(n.kind())) {
        next = n.next_named_sibling();
    }
    next
}

/// What `node` spans as an `obj`, if it's one. `at` picks a key or a value for an entry's
/// inside.
fn spans(node: Node, text: &str, obj: Object, at: usize) -> Option<Spans> {
    let kind = node.kind();
    match obj {
        Object::Function if is_function(kind) => Some(item(node, text)),
        Object::Type if is_type(node) => Some(Spans {
            around: range(node),
            inside: inside(node, text)?,
        }),
        Object::Argument if is_argument(node) => Some(Spans {
            around: listed(node, text),
            inside: range(node),
        }),
        Object::Comment if is_whole_comment(node) => Some(Spans {
            around: comment_run(node),
            inside: range(node),
        }),
        Object::Test if is_test(node, text) => Some(item(node, text)),
        Object::Entry => entry(node, text, at),
        _ => None,
    }
}

fn range(node: Node) -> (usize, usize) {
    (node.start_byte(), node.end_byte())
}

/// A function or test: with the attributes before it, or inside its body.
fn item(node: Node, text: &str) -> Spans {
    let mut start = node;
    while let Some(prev) = start.prev_named_sibling().filter(|p| {
        p.kind() == "attribute_item" && p.end_position().row + 1 >= start.start_position().row
    }) {
        start = prev;
    }
    Spans {
        around: (start.start_byte(), node.end_byte()),
        inside: inside(node, text).unwrap_or(range(node)),
    }
}

fn is_function(kind: &str) -> bool {
    let named = (kind.contains("function") || kind.contains("method"))
        && !kind.contains("call")
        && !kind.ends_with("_type")
        && !kind.ends_with("signature");
    named
        || matches!(
            kind,
            "closure_expression"
                | "func_literal"
                | "lambda"
                | "lambda_literal"
                | "init_declaration"
                | "deinit_declaration"
                | "subscript_declaration"
                | "rule_set"
        )
}

fn is_type(node: Node) -> bool {
    matches!(
        node.kind(),
        "struct_item"
            | "enum_item"
            | "union_item"
            | "trait_item"
            | "impl_item"
            | "class_definition"
            | "class_declaration"
            | "class"
            | "abstract_class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "protocol_declaration"
            | "type_declaration"
            | "media_statement"
    )
}

/// Inside a body: between its braces when it has them.
fn inside(node: Node, text: &str) -> Option<(usize, usize)> {
    let (s, e) = match node.child_by_field_name("body") {
        Some(body) => range(body),
        None => {
            // Bodies with no field, like a Go struct's or a CSS rule's, go by their braces.
            let (s, e) = range(node);
            let open = s + text[s..e].find('{')?;
            (open, e)
        }
    };
    let bytes = text.as_bytes();
    let braced = bytes.get(s) == Some(&b'{') && e > s && bytes.get(e - 1) == Some(&b'}');
    Some(if braced && e > s + 2 {
        (s + 1, e - 1)
    } else {
        (s, e)
    })
}

/// Lists of parameters and arguments.
const ARGUMENT_LISTS: &[&str] = &[
    "parameters",
    "type_parameters",
    "type_arguments",
    "closure_parameters",
    "arguments",
    "field_initializer_list",
    "lambda_parameters",
    "argument_list",
    "formal_parameters",
    "type_parameter_list",
    "parameter_list",
    "value_arguments",
];

fn is_argument(node: Node) -> bool {
    if !node.is_named() || is_comment(node.kind()) {
        return false;
    }
    if matches!(node.kind(), "parameter" | "lambda_parameter") {
        return true;
    }
    match node.parent().map(|p| p.kind()) {
        Some(k) if ARGUMENT_LISTS.contains(&k) => true,
        // A shell command's words after its name.
        Some("command") => node.kind() != "command_name",
        _ => false,
    }
}

/// Containers whose named children are each an entry.
const ENTRY_LISTS: &[&str] = &[
    "array_expression",
    "tuple_expression",
    "tuple_pattern",
    "list",
    "tuple",
    "set",
    "array",
    "literal_value",
    "block_sequence",
    "flow_sequence",
];

/// Keys and values, each an entry, with its key or value inside.
const ENTRY_PAIRS: &[&str] = &[
    "pair",
    "pair_pattern",
    "block_mapping_pair",
    "flow_pair",
    "keyed_element",
    "declaration",
];

fn entry(node: Node, text: &str, at: usize) -> Option<Spans> {
    if !node.is_named() || is_comment(node.kind()) {
        return None;
    }
    if ENTRY_PAIRS.contains(&node.kind()) {
        let mut cursor = node.walk();
        let parts: Vec<Node> = node
            .named_children(&mut cursor)
            .filter(|c| !is_comment(c.kind()))
            .collect();
        let part = parts
            .iter()
            .find(|c| c.start_byte() <= at && at < c.end_byte())
            .or(parts.last())?;
        return Some(Spans {
            around: listed(node, text),
            inside: range(*part),
        });
    }
    let parent = node.parent()?;
    ENTRY_LISTS.contains(&parent.kind()).then(|| Spans {
        around: listed(node, text),
        inside: range(node),
    })
}

/// A node in a comma-separated list with its comma: the one after it and the space up to
/// the next item, else the one before it.
fn listed<'t>(node: Node<'t>, text: &str) -> (usize, usize) {
    let (s, e) = range(node);
    let comma = |n: Option<Node<'t>>| n.filter(|n| &text[n.start_byte()..n.end_byte()] == ",");
    if let Some(c) = comma(node.next_sibling()) {
        return match c.next_named_sibling() {
            Some(next) => (s, next.start_byte()),
            None => (s, c.end_byte()),
        };
    }
    if let Some(c) = comma(node.prev_sibling()) {
        return (c.start_byte(), e);
    }
    (s, e)
}

fn is_comment(kind: &str) -> bool {
    kind.contains("comment")
}

/// A comment, not a part of one like a doc comment's text.
fn is_whole_comment(node: Node) -> bool {
    let part = node.parent().is_some_and(|p| is_comment(p.kind()));
    node.is_named() && is_comment(node.kind()) && !part
}

/// The comment with those on the lines right before and after it.
fn comment_run(node: Node) -> (usize, usize) {
    let near = |a: Node, b: Node| b.start_position().row <= a.end_position().row + 1;
    let (mut first, mut last) = (node, node);
    while let Some(p) = first
        .prev_named_sibling()
        .filter(|p| is_comment(p.kind()) && near(*p, first))
    {
        first = p;
    }
    while let Some(n) = last
        .next_named_sibling()
        .filter(|n| is_comment(n.kind()) && near(last, *n))
    {
        last = n;
    }
    (first.start_byte(), last.end_byte())
}

/// Whether `node` is a test: a Rust function marked `#[test]`, a Python function or Swift
/// method named `test...`, a Go `Test...`, `Benchmark...`, `Example...` or `Fuzz...`
/// function, or a JavaScript `it(...)` or `test(...)` call.
fn is_test(node: Node, text: &str) -> bool {
    let name = || {
        node.child_by_field_name("name")
            .map(|n| &text[n.start_byte()..n.end_byte()])
            .unwrap_or_default()
    };
    match node.kind() {
        "function_item" => {
            let mut prev = node.prev_named_sibling();
            while let Some(p) =
                prev.filter(|p| p.kind() == "attribute_item" || is_comment(p.kind()))
            {
                let attr = text[p.start_byte()..p.end_byte()].trim_start_matches("#[");
                let path = attr.split(['(', ']']).next().unwrap_or_default();
                if path == "test" || path.ends_with("::test") {
                    return true;
                }
                prev = p.prev_named_sibling();
            }
            false
        }
        "function_definition" => name().starts_with("test"),
        "function_declaration" => match node.child_by_field_name("body") {
            // Go's functions have a block body; Swift's a function body.
            Some(b) if b.kind() == "block" => ["Test", "Benchmark", "Example", "Fuzz"]
                .iter()
                .any(|p| name().starts_with(p)),
            Some(_) => name().starts_with("test"),
            None => false,
        },
        "call_expression" => node
            .child_by_field_name("function")
            .map(|f| &text[f.start_byte()..f.end_byte()])
            .and_then(|f| f.split('.').next())
            .is_some_and(|f| f == "it" || f == "test"),
        _ => false,
    }
}
