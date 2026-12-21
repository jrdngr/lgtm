//! What servers answer, read into lgtm's own shapes.

use std::path::PathBuf;

use serde_json::Value;

use crate::pos::Range;
use crate::uri;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
    /// As the server sent it, to send back with a request for code actions.
    pub raw: Value,
}

pub fn diagnostics(v: &Value) -> Vec<Diagnostic> {
    let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .filter_map(|d| {
            Some(Diagnostic {
                range: Range::parse(d.get("range")?)?,
                severity: match d.get("severity").and_then(Value::as_u64) {
                    Some(2) => Severity::Warning,
                    Some(3) => Severity::Info,
                    Some(4) => Severity::Hint,
                    _ => Severity::Error,
                },
                message: d.get("message")?.as_str()?.to_string(),
                source: d.get("source").and_then(Value::as_str).map(str::to_string),
                raw: d.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub path: PathBuf,
    pub range: Range,
}

/// A `Location`, a `LocationLink`, or a list of either; `null` is none.
pub fn locations(v: &Value) -> Vec<Location> {
    let one = |l: &Value| -> Option<Location> {
        let uri = l.get("uri").or_else(|| l.get("targetUri"))?.as_str()?;
        let range = l
            .get("targetSelectionRange")
            .or_else(|| l.get("range"))
            .or_else(|| l.get("targetRange"))?;
        Some(Location {
            path: uri::to_path(uri)?,
            range: Range::parse(range)?,
        })
    };
    match v {
        Value::Array(list) => list.iter().filter_map(one).collect(),
        Value::Null => vec![],
        l => one(l).into_iter().collect(),
    }
}

/// A hover's text, as markdown.
pub fn hover(v: &Value) -> Option<String> {
    let contents = v.get("contents")?;
    let text = marked(contents);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(crate) fn marked(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(list) => list
            .iter()
            .map(marked)
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n---\n\n"),
        Value::Object(o) => {
            let value = o.get("value").and_then(Value::as_str).unwrap_or_default();
            match o.get("language").and_then(Value::as_str) {
                Some(lang) => format!("```{lang}\n{value}\n```"),
                None => value.to_string(),
            }
        }
        _ => String::new(),
    }
}

/// A completion offered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub label: String,
    /// What kind of thing it is, as a short word.
    pub kind: &'static str,
    pub detail: Option<String>,
    /// Its documentation, as markdown.
    pub docs: Option<String>,
    /// The text typing matches against.
    pub filter: String,
    pub sort: String,
    /// The range it replaces, as the server sent it, and the text.
    pub edit: Option<(Range, String)>,
    pub insert: String,
    /// Edits elsewhere, like an import it needs.
    pub more: Vec<(Range, String)>,
    /// As the server sent it, to send back to resolve it.
    pub raw: Value,
}

/// The items of a completion answer, and whether typing more should ask again.
pub fn completion(v: &Value) -> (Vec<Item>, bool) {
    let (list, incomplete) = match v {
        Value::Array(list) => (list.as_slice(), false),
        Value::Object(o) => (
            o.get("items")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default(),
            o.get("isIncomplete")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        ),
        _ => (&[][..], false),
    };
    (list.iter().filter_map(item).collect(), incomplete)
}

fn edit(v: &Value) -> Option<(Range, String)> {
    let range = v.get("range").or_else(|| v.get("insert"))?;
    Some((
        Range::parse(range)?,
        v.get("newText")?.as_str()?.to_string(),
    ))
}

pub(crate) fn item(v: &Value) -> Option<Item> {
    let label = v.get("label")?.as_str()?.to_string();
    let str_of = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let snippet = v.get("insertTextFormat").and_then(Value::as_u64) == Some(2);
    let plain = |s: String| if snippet { strip_snippet(&s) } else { s };
    let edit = v.get("textEdit").and_then(edit).map(|(r, t)| (r, plain(t)));
    Some(Item {
        kind: kind_name(v.get("kind").and_then(Value::as_u64).unwrap_or(0)),
        detail: str_of("detail").filter(|d| !d.is_empty()),
        docs: v
            .get("documentation")
            .map(marked)
            .filter(|d| !d.trim().is_empty()),
        filter: str_of("filterText").unwrap_or_else(|| label.clone()),
        sort: str_of("sortText").unwrap_or_else(|| label.clone()),
        insert: plain(str_of("insertText").unwrap_or_else(|| label.clone())),
        more: v
            .get("additionalTextEdits")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(edit_of).collect())
            .unwrap_or_default(),
        edit,
        label,
        raw: v.clone(),
    })
}

fn edit_of(v: &Value) -> Option<(Range, String)> {
    Some((
        Range::parse(v.get("range")?)?,
        v.get("newText")?.as_str()?.to_string(),
    ))
}

/// A snippet's text without its tab stops: `${1:x}` keeps `x`, `$0` and `$1` go.
pub fn strip_snippet(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            '$' if chars.peek().is_some_and(char::is_ascii_digit) => {
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
            }
            '$' if chars.peek() == Some(&'{') => {
                chars.next();
                while chars.peek().is_some_and(char::is_ascii_digit) {
                    chars.next();
                }
                if chars.peek() == Some(&':') {
                    chars.next();
                }
                let mut depth = 1;
                for c in chars.by_ref() {
                    match c {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn kind_name(kind: u64) -> &'static str {
    match kind {
        2 => "method",
        3 => "fn",
        4 => "new",
        5 => "field",
        6 => "var",
        7 => "class",
        8 => "trait",
        9 => "module",
        10 => "property",
        12 => "value",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        17 => "file",
        19 => "folder",
        20 => "variant",
        21 => "const",
        22 => "struct",
        23 => "event",
        24 => "operator",
        25 => "type",
        _ => "",
    }
}

/// The text edits a workspace edit makes to one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEdit {
    pub path: PathBuf,
    pub edits: Vec<(Range, String)>,
}

/// A fix or refactor a server offers at a spot.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub title: String,
    /// Edits it makes. `None` when it's to be resolved first.
    pub edit: Option<Vec<FileEdit>>,
    /// A command to run on the server once the edits are in.
    pub command: Option<Value>,
    /// The server's own copy, to send back to resolve it.
    pub raw: Value,
}

/// The code actions in an answer, the server's preferred ones first.
pub fn actions(v: &Value) -> Vec<Action> {
    let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out: Vec<(bool, Action)> = list
        .iter()
        .filter(|a| a.get("disabled").is_none())
        .filter_map(|a| {
            let title = a.get("title")?.as_str()?.to_string();
            // A bare command has the command's name where an action has a command.
            if a.get("command").is_some_and(Value::is_string) {
                return Some((
                    false,
                    Action {
                        title,
                        edit: Some(vec![]),
                        command: Some(a.clone()),
                        raw: a.clone(),
                    },
                ));
            }
            let preferred = a.get("isPreferred").and_then(Value::as_bool) == Some(true);
            Some((
                preferred,
                Action {
                    title,
                    edit: a.get("edit").map(workspace_edit),
                    command: a.get("command").cloned(),
                    raw: a.clone(),
                },
            ))
        })
        .collect();
    out.sort_by_key(|(preferred, _)| !preferred);
    out.into_iter().map(|(_, a)| a).collect()
}

/// A workspace edit's text edits, by file. Creating, renaming and deleting files is left out.
pub fn workspace_edit(v: &Value) -> Vec<FileEdit> {
    let mut out = vec![];
    if let Some(changes) = v.get("changes").and_then(Value::as_object) {
        for (uri, edits) in changes {
            if let Some(path) = uri::to_path(uri) {
                out.push(FileEdit {
                    path,
                    edits: text_edits(edits),
                });
            }
        }
    }
    for change in v
        .get("documentChanges")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let path = change["textDocument"]["uri"]
            .as_str()
            .and_then(uri::to_path);
        if let Some(path) = path {
            out.push(FileEdit {
                path,
                edits: text_edits(&change["edits"]),
            });
        }
    }
    out
}

pub fn text_edits(v: &Value) -> Vec<(Range, String)> {
    let list = v.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(edit_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pos::Pos;
    use serde_json::json;

    fn at(line: u32, col: u32) -> Pos {
        Pos { line, col }
    }

    #[test]
    fn hover_contents_of_every_shape_come_out_as_markdown() {
        let markup = json!({"contents": {"kind": "markdown", "value": "```rust\nfn f()\n```"}});
        assert_eq!(hover(&markup).as_deref(), Some("```rust\nfn f()\n```"));
        let old = json!({"contents": [{"language": "python", "value": "x: int"}, "doc", ""]});
        assert_eq!(
            hover(&old).as_deref(),
            Some("```python\nx: int\n```\n\n---\n\ndoc")
        );
        assert_eq!(hover(&json!({"contents": ""})), None);
    }

    #[test]
    fn locations_and_links_both_land_on_their_target() {
        let r = json!({"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}});
        let wide =
            json!({"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}});
        let v = json!([
            {"uri": "file:///a.rs", "range": r},
            {"targetUri": "file:///b.rs", "targetRange": wide, "targetSelectionRange": r},
        ]);
        let found = locations(&v);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].path, PathBuf::from("/b.rs"));
        assert_eq!(found[1].range.start, at(1, 2));
        assert!(locations(&Value::Null).is_empty());
    }

    #[test]
    fn completion_items_take_their_edit_and_lose_snippet_stops() {
        let v = json!({"isIncomplete": true, "items": [{
            "label": "push(…)", "kind": 2, "filterText": "push", "insertTextFormat": 2,
            "documentation": {"kind": "markdown", "value": "Appends."},
            "textEdit": {"range": {"start": {"line": 0, "character": 2},
                                   "end": {"line": 0, "character": 4}}, "newText": "push(${1:value})$0"},
            "additionalTextEdits": [{"range": {"start": {"line": 0, "character": 0},
                                     "end": {"line": 0, "character": 0}}, "newText": "use x;\n"}]
        }]});
        let (items, incomplete) = completion(&v);
        assert!(incomplete);
        let i = &items[0];
        assert_eq!((i.kind, i.filter.as_str()), ("method", "push"));
        assert_eq!(i.edit.as_ref().unwrap().1, "push(value)");
        assert_eq!(i.more[0].1, "use x;\n");
        assert_eq!(i.docs.as_deref(), Some("Appends."));
        assert_eq!(strip_snippet(r"a\$b ${2:{x}} $10"), "a$b {x} ");
    }

    #[test]
    fn actions_put_preferred_ones_first_and_read_both_edit_shapes() {
        let edit = |text: &str| {
            json!({"range": {"start": {"line": 0, "character": 0},
            "end": {"line": 0, "character": 0}}, "newText": text})
        };
        let got = actions(&json!([
            {"title": "Extract", "kind": "refactor", "data": {"id": 1}},
            {"title": "Import", "isPreferred": true,
             "edit": {"documentChanges": [{"textDocument": {"uri": "file:///r/a.rs", "version": 3},
                                           "edits": [edit("use x;\n")]}]}},
            {"title": "Run", "command": "x.run", "arguments": [1]},
            {"title": "Off", "disabled": {"reason": "no"}},
            {"title": "Fix", "edit": {"changes": {"file:///r/b.rs": [edit("y")]}}},
        ]));
        let titles: Vec<&str> = got.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["Import", "Extract", "Run", "Fix"]);
        let import = got[0].edit.as_ref().unwrap();
        assert_eq!(import[0].path, PathBuf::from("/r/a.rs"));
        assert_eq!(import[0].edits[0].1, "use x;\n");
        assert!(got[1].edit.is_none());
        assert_eq!(got[2].command.as_ref().unwrap()["command"], "x.run");
        assert_eq!(
            got[3].edit.as_ref().unwrap()[0].path,
            PathBuf::from("/r/b.rs")
        );
    }
}
