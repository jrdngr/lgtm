//! The symbols a server names in a file, or finds in the project.

use std::path::Path;

use serde_json::Value;

use crate::parse::Location;
use crate::pos::Range;
use crate::uri;

#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub name: String,
    /// What kind of thing it is, as a short word.
    pub kind: &'static str,
    /// How many symbols it's inside, in a file's.
    pub depth: usize,
    /// Its name's place.
    pub at: Location,
}

/// A server's answer about the file at `path`, as symbols in one another, or a flat list
/// with a place each, as for the project. Each comes after what it's in.
pub fn parse(v: &Value, path: Option<&Path>) -> Vec<Symbol> {
    let mut out = vec![];
    add(v, path, 0, &mut out);
    out
}

fn add(v: &Value, path: Option<&Path>, depth: usize, out: &mut Vec<Symbol>) {
    for s in v.as_array().map(Vec::as_slice).unwrap_or_default() {
        let place = match s.get("location") {
            Some(l) => l
                .get("uri")
                .and_then(Value::as_str)
                .and_then(uri::to_path)
                .zip(l.get("range").and_then(Range::parse)),
            None => path.map(Path::to_path_buf).zip(
                s.get("selectionRange")
                    .or_else(|| s.get("range"))
                    .and_then(Range::parse),
            ),
        };
        if let (Some(name), Some((path, range))) = (s["name"].as_str(), place) {
            out.push(Symbol {
                name: name.to_string(),
                kind: kind_name(s["kind"].as_u64().unwrap_or_default()),
                depth,
                at: Location { path, range },
            });
        }
        add(&s["children"], path, depth + 1, out);
    }
}

fn kind_name(kind: u64) -> &'static str {
    match kind {
        1 => "file",
        2..=4 => "mod",
        5 => "class",
        6 => "method",
        7 => "prop",
        8 => "field",
        9 | 12 => "fn",
        10 => "enum",
        11 => "trait",
        13 => "var",
        14 => "const",
        19 => "impl",
        22 => "variant",
        23 => "struct",
        26 => "type",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn range(line: u32) -> Value {
        json!({"start": {"line": line, "character": 4}, "end": {"line": line, "character": 7}})
    }

    #[test]
    fn a_files_symbols_come_after_what_they_are_in_at_their_names() {
        let v = json!([{
            "name": "Point", "kind": 23, "range": range(0), "selectionRange": range(1),
            "children": [{"name": "x", "kind": 8, "range": range(2), "selectionRange": range(2)}],
        }]);
        let found = parse(&v, Some(Path::new("/a.rs")));
        let shown: Vec<_> = found
            .iter()
            .map(|s| (s.name.as_str(), s.kind, s.depth, s.at.range.start.line))
            .collect();
        assert_eq!(shown, [("Point", "struct", 0, 1), ("x", "field", 1, 2)]);
    }

    #[test]
    fn a_projects_symbols_have_their_own_files() {
        let v = json!([
            {"name": "main", "kind": 12, "location": {"uri": "file:///b.rs", "range": range(3)}},
            {"name": "no range", "kind": 12, "location": {"uri": "file:///b.rs"}},
        ]);
        let found = parse(&v, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].at.path, Path::new("/b.rs"));
    }
}
