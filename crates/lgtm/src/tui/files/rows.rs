//! The tree's rows, built from the listed paths and what the search matches.

use std::collections::BTreeMap;

use super::Row;

#[derive(Default)]
pub(super) struct Node {
    pub dirs: BTreeMap<String, Node>,
    pub files: Vec<(String, Vec<usize>)>,
}

pub(super) fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `path` is in the folders `query` names, `/` between them, each part found in a
/// folder's name and the folders one inside the next. The last part can find a file's name
/// instead, and a `/` at the start ties the first part to the top folder. Returns which chars
/// of the file's name matched.
pub(super) fn path_match(query: &str, path: &str) -> Option<Vec<usize>> {
    let anchored = query.starts_with('/');
    let parts: Vec<&str> = query
        .trim_start_matches('/')
        .trim_end_matches('/')
        .split('/')
        .collect();
    let exact = query.chars().any(char::is_uppercase);
    let fold = |s: &str| {
        if exact {
            s.to_string()
        } else {
            s.to_lowercase()
        }
    };
    let comps: Vec<&str> = path.split('/').collect();
    let last_comp = comps.len() - 1;
    let starts = if anchored { 0..1 } else { 0..comps.len() };
    for start in starts {
        let fits = parts.iter().enumerate().all(|(i, part)| {
            let at = start + i;
            let last_part = i == parts.len() - 1;
            at <= last_comp
                && (at < last_comp || last_part)
                && fold(comps[at]).contains(&fold(part))
        });
        if !fits {
            continue;
        }
        let end = start + parts.len() - 1;
        if end < last_comp {
            return Some(vec![]);
        }
        // The last part found the file's name.
        let part = fold(parts[parts.len() - 1]);
        let name = fold(comps[last_comp]);
        let at = name.find(&part).map_or(0, |b| name[..b].chars().count());
        return Some((at..at + part.chars().count()).collect());
    }
    None
}

pub(super) fn add(root: &mut Node, path: &str, hits: Vec<usize>) {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    let mut node = root;
    for dir in parts {
        node = node.dirs.entry(dir.to_string()).or_default();
    }
    node.files.push((name.to_string(), hits));
}

/// Adds the folder `path`, which may hold nothing known.
pub(super) fn add_dir(root: &mut Node, path: &str) {
    let mut node = root;
    for dir in path.split('/') {
        node = node.dirs.entry(dir.to_string()).or_default();
    }
}

/// Which folders are open, and what git ignores.
pub(super) struct Shape<'a> {
    pub is_open: &'a dyn Fn(&str) -> bool,
    pub is_ignored: &'a dyn Fn(&str) -> bool,
}

/// Folders first, then files, each by name ignoring case.
pub(super) fn emit(node: &Node, parent: &str, depth: usize, shape: &Shape, out: &mut Vec<Row>) {
    let join = |a: &str, b: &str| {
        if a.is_empty() {
            b.to_string()
        } else {
            format!("{a}/{b}")
        }
    };
    let mut dirs: Vec<(&String, &Node)> = node.dirs.iter().collect();
    dirs.sort_by_key(|(name, _)| name.to_lowercase());
    for (name, mut dir) in dirs {
        let mut label = name.clone();
        let mut path = join(parent, name);
        // A folder holding only one folder shares its line, unless it's ignored and may hold
        // more than was read.
        while dir.files.is_empty() && dir.dirs.len() == 1 && !(shape.is_ignored)(&path) {
            let (next, inner) = dir.dirs.iter().next().expect("one folder");
            label = format!("{label}/{next}");
            path = join(&path, next);
            dir = inner;
        }
        let open = (shape.is_open)(&path);
        out.push(Row::Dir {
            name: label,
            ignored: (shape.is_ignored)(&path),
            path: path.clone(),
            depth,
            open,
        });
        if open {
            emit(dir, &path, depth + 1, shape, out);
        }
    }
    let mut files: Vec<&(String, Vec<usize>)> = node.files.iter().collect();
    files.sort_by_key(|(name, _)| name.to_lowercase());
    for (name, hits) in files {
        let path = join(parent, name);
        out.push(Row::File {
            name: name.clone(),
            ignored: (shape.is_ignored)(&path),
            path,
            depth,
            hits: hits.clone(),
        });
    }
}
