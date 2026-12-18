//! `lgterm ls`: every terminal, as lines or JSON, in space order or as a tree of who opened
//! what.

use gpui::App;
use serde_json::{Value, json};

use super::Workspace;
use crate::model::{Tab, TermId};

impl Workspace {
    pub(super) fn list(&self, as_json: bool, tree: bool, cx: &App) -> String {
        let focused = self.model.term();
        let mut rows = Vec::new();
        for space in &self.model.spaces {
            let space_label = self.space_label(space);
            for term in space.terms() {
                let extra: Vec<Value> = self
                    .extra_agents(term, cx)
                    .into_iter()
                    .map(|(pid, kind)| json!({ "pid": pid, "agent": kind.name() }))
                    .collect();
                rows.push(json!({
                    "id": term.to_string(),
                    "label": self.term_label(Tab::Term(term)),
                    "status": self.agents.status(term).map(|s| s.name()),
                    "line": self.agents.line(term),
                    "space": space_label,
                    "cwd": self.cwd_of(Tab::Term(term)),
                    "focused": Some(term) == focused,
                    "opener": self.model.opener(term).map(|t| t.to_string()),
                    "other_agents": extra,
                }));
            }
        }
        if tree {
            rows = as_tree(rows);
        }
        if as_json {
            for r in &mut rows {
                if let Some(r) = r.as_object_mut() {
                    r.remove("depth");
                }
            }
            return serde_json::to_string_pretty(&rows).unwrap_or_default();
        }
        rows.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

/// One terminal as a line: id, status, space and name, then what its agent says it's doing
/// and any other agents running in it.
fn line(r: &Value) -> String {
    let depth = r["depth"].as_u64().unwrap_or(0) as usize;
    let mut out = format!(
        "{}{}{:<5} {:<8} {} · {}",
        if r["focused"] == true { "*" } else { " " },
        "  ".repeat(depth),
        r["id"].as_str().unwrap_or_default(),
        r["status"].as_str().unwrap_or("-"),
        r["space"].as_str().unwrap_or_default(),
        r["label"].as_str().unwrap_or_default(),
    );
    if let Some(line) = r["line"].as_str() {
        out.push_str(&format!(" · {line}"));
    }
    let others: Vec<String> = r["other_agents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| format!("{} {}", a["agent"].as_str().unwrap_or("?"), a["pid"]))
        .collect();
    if !others.is_empty() {
        out.push_str(&format!(" · also running: {}", others.join(", ")));
    }
    out
}

/// Rows put under their openers, each with its `depth`. Terminals whose opener is gone, or
/// that no terminal opened, are roots, in the order they came.
fn as_tree(rows: Vec<Value>) -> Vec<Value> {
    let id = |r: &Value| r["id"].as_str().and_then(TermId::parse);
    let ids: Vec<Option<TermId>> = rows.iter().map(id).collect();
    let parent = |r: &Value| {
        r["opener"]
            .as_str()
            .and_then(TermId::parse)
            .filter(|o| ids.contains(&Some(*o)))
    };
    let mut out = Vec::with_capacity(rows.len());
    let mut stack: Vec<(Option<TermId>, usize)> = rows
        .iter()
        .rev()
        .filter(|r| parent(r).is_none())
        .map(|r| (id(r), 0))
        .collect();
    let mut seen = Vec::new();
    while let Some((at, depth)) = stack.pop() {
        if seen.contains(&at) {
            continue;
        }
        seen.push(at);
        let Some(row) = rows.iter().find(|r| id(r) == at) else {
            continue;
        };
        let mut row = row.clone();
        row["depth"] = json!(depth);
        out.push(row);
        stack.extend(
            rows.iter()
                .rev()
                .filter(|r| at.is_some() && parent(r) == at)
                .map(|r| (id(r), depth + 1)),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, opener: Option<&str>) -> Value {
        json!({ "id": id, "opener": opener, "label": id, "space": "s" })
    }

    #[test]
    fn trees_put_terminals_under_their_openers_in_order() {
        let rows = vec![
            row("t1", None),
            row("t4", Some("t2")),
            row("t2", Some("t1")),
            row("t3", Some("t1")),
            row("t5", Some("t9")),
        ];
        let tree = as_tree(rows);
        let got: Vec<(&str, u64)> = tree
            .iter()
            .map(|r| (r["id"].as_str().unwrap(), r["depth"].as_u64().unwrap()))
            .collect();
        assert_eq!(got, [("t1", 0), ("t2", 1), ("t4", 2), ("t3", 1), ("t5", 0)]);
        assert_eq!(line(&tree[2]), "     t4    -        s · t4");
    }
}
