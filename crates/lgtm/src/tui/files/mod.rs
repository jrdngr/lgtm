//! The repo's files as a tree with folders that open and close, narrowed by a fuzzy search.
//! The editor shows it beside the text. Files git ignores show dimmed, and an ignored folder
//! is read when it's opened.

mod draw;
mod keys;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};

use lgtm_core::fuzzy;
use ratatui::layout::Rect;
use rows::{Node, Shape, add, add_dir, emit, name_of, path_match};

use super::decor::Decorations;
use super::flagged::Flagged;
use super::heat::Heat;
use super::walk::{self, Listing};

/// The most files a search shows.
const MAX_SHOWN: usize = 200;

/// A line of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A folder, or a chain of folders that each hold only the next, with the path of the
    /// last.
    Dir {
        name: String,
        path: String,
        depth: usize,
        open: bool,
        ignored: bool,
    },
    /// A file, and which chars of its name the search matched.
    File {
        name: String,
        path: String,
        depth: usize,
        hits: Vec<usize>,
        ignored: bool,
    },
}

impl Row {
    pub fn path(&self) -> &str {
        match self {
            Row::Dir { path, .. } | Row::File { path, .. } => path,
        }
    }
}

/// Whether `path` is `under` or in it.
pub fn is_in(path: &str, under: &str) -> bool {
    path.strip_prefix(under)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub enum Outcome {
    None,
    Open(String),
}

#[derive(Default)]
pub struct FileTree {
    /// Where the paths are from.
    root: Option<std::path::PathBuf>,
    /// The folder in the root the tree shows, empty for all of it.
    scope: String,
    /// Every file known, ignored or not.
    paths: Vec<String>,
    /// Folders that hold no file known: ignored ones.
    dirs: BTreeSet<String>,
    /// Files and folders git ignores.
    ignored: HashSet<String>,
    /// Ignored folders not read yet.
    unread: BTreeSet<String>,
    /// Whether the files were listed.
    pub loaded: bool,
    /// The walk the files are from, so an older one finishing late is dropped.
    seq: u64,
    /// How the working copy changes files, coloring their names.
    pub decor: Decorations,
    /// Files with errors or warnings, coloring their names over `decor`.
    pub flagged: Flagged,
    /// Recent writes, glowing on their rows while `heat_on`.
    pub heat: Heat,
    pub heat_on: bool,
    /// Folders opened, by path, while there's no search.
    open: BTreeSet<String>,
    pub query: String,
    rows: Vec<Row>,
    /// How many files the search matched.
    matched: usize,
    sel: usize,
    /// The path `select` asked for before the files were listed, for the cursor once they are.
    wanted: Option<String>,
    top: usize,
    /// The cursor's row when last drawn: the view follows the cursor only when it moved, so
    /// the wheel can scroll away from it.
    drawn_sel: Option<usize>,
    /// Where the rows were last drawn, for clicks.
    area: Rect,
}

impl FileTree {
    /// Takes a new listing. Ignored folders that were open are read again.
    pub fn set_listing(&mut self, listing: Listing) {
        if listing.seq < self.seq {
            return;
        }
        self.seq = listing.seq;
        self.loaded = true;
        let mut paths = listing.files;
        paths.extend(listing.ignored.iter().cloned());
        paths.sort();
        let unread: BTreeSet<String> = listing.ignored_dirs.iter().cloned().collect();
        let mut dirs = unread.clone();
        dirs.extend(listing.empty_dirs);
        if paths == self.paths && dirs == self.dirs {
            return;
        }
        let at = self
            .wanted
            .take()
            .or_else(|| self.selected().map(str::to_string));
        self.root = Some(listing.root);
        self.paths = paths;
        self.ignored = listing.ignored.into_iter().collect();
        self.ignored.extend(unread.iter().cloned());
        self.unread = unread;
        self.dirs = dirs;
        let open: Vec<String> = self.open.iter().cloned().collect();
        for dir in open {
            self.read(&dir);
        }
        self.rebuild();
        if let Some(path) = at {
            self.select(&path);
        }
    }

    /// Reads the ignored folder `dir` when it wasn't read.
    fn read(&mut self, dir: &str) {
        let Some(root) = self.root.as_ref().filter(|_| self.unread.remove(dir)) else {
            return;
        };
        let (files, dirs) = walk::read_dir(root, dir);
        self.ignored.extend(files.iter().cloned());
        self.ignored.extend(dirs.iter().cloned());
        self.unread.extend(dirs.iter().cloned());
        self.dirs.extend(dirs);
        self.paths.extend(files);
        self.paths.sort();
    }

    /// Shows only the folder `scope` in the root, a path in it; empty shows all of it.
    pub fn set_scope(&mut self, scope: &str) {
        self.scope = scope.trim_matches('/').to_string();
        self.rebuild();
    }

    /// Whether `path` is in the folder the tree shows.
    fn in_scope(&self, path: &str) -> bool {
        self.scope.is_empty()
            || path
                .strip_prefix(&self.scope)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// `path` from the folder the tree shows.
    fn scoped<'a>(&self, path: &'a str) -> &'a str {
        match self.scope.is_empty() {
            true => path,
            false => &path[self.scope.len() + 1..],
        }
    }

    /// The files in the folder the tree shows that git doesn't ignore.
    pub fn files(&self) -> impl Iterator<Item = &String> {
        self.paths
            .iter()
            .filter(|p| !self.ignored.contains(*p) && self.in_scope(p))
    }

    /// Whether there's anything to show.
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.dirs.is_empty()
    }

    /// Whether git ignores `path`, or a folder it's in.
    pub fn is_ignored(&self, path: &str) -> bool {
        let mut at = path;
        loop {
            if self.ignored.contains(at) {
                return true;
            }
            match at.rsplit_once('/') {
                Some((dir, _)) => at = dir,
                None => return false,
            }
        }
    }

    /// Whether writes to `paths` made or took away files or folders the listing doesn't know
    /// of, so it needs reading again. Paths in ignored folders not read don't count.
    pub fn stale(&self, paths: &[String]) -> bool {
        let Some(root) = self.root.as_ref().filter(|_| self.loaded) else {
            return false;
        };
        paths.iter().filter(|p| !self.in_unread(p)).any(|path| {
            let known = self.paths.binary_search(path).is_ok() || self.dirs.contains(path);
            let on_disk = root.join(path);
            if on_disk.is_dir() {
                !known
                    && !self
                        .paths
                        .iter()
                        .any(|p| p.starts_with(&format!("{path}/")))
            } else {
                known != on_disk.exists()
            }
        })
    }

    /// Whether `path` is in an ignored folder not read.
    fn in_unread(&self, path: &str) -> bool {
        path.match_indices('/')
            .any(|(i, _)| self.unread.contains(&path[..i]))
    }

    /// Adds the file `path` when it isn't listed, as one just saved.
    pub fn add(&mut self, path: &str) {
        if std::path::Path::new(path).is_absolute() || self.paths.iter().any(|p| p == path) {
            return;
        }
        self.paths.push(path.to_string());
        self.paths.sort();
        self.rebuild();
    }

    /// Takes the file or folder `path` out, as one just removed.
    pub fn remove(&mut self, path: &str) {
        self.paths.retain(|p| !is_in(p, path));
        self.dirs.retain(|p| !is_in(p, path));
        self.rebuild();
    }

    /// How many files are in the folder `path`, or 1 for a file.
    pub fn count_in(&self, path: &str) -> usize {
        self.paths.iter().filter(|p| is_in(p, path)).count()
    }

    /// Takes that the file or folder `from` moved to `to`, with what's in it.
    pub fn moved(&mut self, from: &str, to: &str) {
        let now = |p: &String| match is_in(p, from) {
            true => format!("{to}{}", &p[from.len()..]),
            false => p.clone(),
        };
        self.paths = self.paths.iter().map(now).collect();
        self.paths.sort();
        self.dirs = self.dirs.iter().map(now).collect();
        self.open = self.open.iter().map(now).collect();
        self.ignored = self.ignored.iter().map(now).collect();
        self.unread = self.unread.iter().map(now).collect();
        self.rebuild();
    }

    pub fn selected(&self) -> Option<&str> {
        self.rows.get(self.sel).map(Row::path)
    }

    /// The folder at the cursor, or the one its file is in. None is the root.
    pub fn selected_dir(&self) -> Option<&str> {
        match self.rows.get(self.sel)? {
            Row::Dir { path, .. } => Some(path),
            Row::File { path, .. } => path.rsplit_once('/').map(|(dir, _)| dir),
        }
    }

    /// Opens the folders down to `path` and puts the cursor on it.
    pub fn reveal(&mut self, path: &str) {
        let mut dir = String::new();
        let mut changed = false;
        for part in path
            .split('/')
            .collect::<Vec<_>>()
            .iter()
            .rev()
            .skip(1)
            .rev()
        {
            if !dir.is_empty() {
                dir.push('/');
            }
            dir.push_str(part);
            changed |= self.open.insert(dir.clone());
            self.read(&dir);
        }
        if changed || self.rows.is_empty() {
            self.rebuild();
        }
        self.select(path);
    }

    /// The folders open, by path.
    pub fn open_folders(&self) -> Vec<String> {
        self.open.iter().cloned().collect()
    }

    /// Opens just the folders `dirs`, keeping the cursor on its path.
    pub fn set_open_folders(&mut self, dirs: &[String]) {
        let at = self.selected().map(str::to_string);
        self.open = dirs.iter().cloned().collect();
        for dir in dirs {
            self.read(dir);
        }
        self.rebuild();
        if let Some(path) = at {
            self.select(&path);
        }
    }

    /// Puts the cursor on `path` when it shows, or once the files are listed.
    pub fn select(&mut self, path: &str) {
        if !self.loaded {
            self.wanted = Some(path.to_string());
        }
        if let Some(i) = self.rows.iter().position(|r| r.path() == path) {
            self.sel = i;
        }
    }

    /// Lays out the rows again from the paths, the open folders and the search.
    fn rebuild(&mut self) {
        let mut root = Node::default();
        let mut best: Option<(i64, String)> = None;
        let paths: Vec<&String> = self.paths.iter().filter(|p| self.in_scope(p)).collect();
        if self.query.trim().is_empty() {
            self.matched = paths.len();
            for p in &paths {
                add(&mut root, self.scoped(p), vec![]);
            }
            for d in self.dirs.iter().filter(|d| self.in_scope(d)) {
                add_dir(&mut root, self.scoped(d));
            }
        } else if self.query.contains('/') {
            // A path: every file in the folders it names, or the files it names.
            self.matched = 0;
            for p in &paths {
                if let Some(hits) = path_match(self.query.trim(), self.scoped(p)) {
                    if best.is_none() {
                        best = Some((0, p.to_string()));
                    }
                    self.matched += 1;
                    add(&mut root, self.scoped(p), hits);
                }
            }
        } else {
            let ranked = fuzzy::rank(&self.query, paths, |p| name_of(p));
            self.matched = 0;
            // Matches much weaker than the best are noise in a tree.
            let floor = ranked.first().map_or(0, |(_, m)| m.score * 2 / 3);
            for (p, m) in ranked.into_iter().take(MAX_SHOWN) {
                if m.score < floor {
                    break;
                }
                if best.is_none() {
                    best = Some((m.score, p.to_string()));
                }
                self.matched += 1;
                add(&mut root, self.scoped(p), m.positions);
            }
        }
        let searching = !self.query.trim().is_empty();
        let mut rows = Vec::new();
        let shape = Shape {
            is_open: &|p| searching || self.open.contains(p),
            is_ignored: &|p| self.is_ignored(p),
        };
        emit(&root, &self.scope, 0, &shape, &mut rows);
        self.rows = rows;
        self.sel = match best {
            Some((_, path)) => self.rows.iter().position(|r| r.path() == path).unwrap_or(0),
            None => self.sel.min(self.rows.len().saturating_sub(1)),
        };
    }

    fn set_open(&mut self, path: &str, open: bool) {
        if open {
            self.read(path);
            self.open.insert(path.to_string());
        } else {
            self.open.remove(path);
        }
        self.rebuild();
        self.select(path);
    }

    /// Forgets where the rows were drawn, when they're not on screen.
    pub fn hide(&mut self) {
        self.area = Rect::default();
    }

    pub fn set_query(&mut self, query: String) {
        if query == self.query {
            return;
        }
        let at = self.selected().map(str::to_string);
        self.query = query;
        self.rebuild();
        if self.query.trim().is_empty()
            && let Some(path) = at
        {
            self.reveal(&path);
        }
    }
}
