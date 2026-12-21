//! What the `:` line completes to: command names, fuzzily, and after a command that opens or
//! saves a file, paths.

use std::path::Path;

use lgtm_core::fuzzy;

/// The commands, each with its other names, and what they do, for the menu over the line.
pub const COMMANDS: &[(&[&str], &str)] = &[
    (&["e", "edit", "open", "o"], "open a file"),
    (&["w"], "save, or save as a path"),
    (&["w!"], "save over changes on disk"),
    (&["wa"], "save all"),
    (&["heat"], "heat on the files"),
    (&["side"], "files on the other side"),
    (&["q", "qa"], "quit"),
    (&["q!", "qa!"], "quit, dropping unsaved edits"),
    (&["wq", "x"], "save and quit"),
    (&["wqa", "xa"], "save all and quit"),
    (&["close", "c"], "close the file in view"),
    (&["wc", "wclose"], "save and close the file in view"),
    (&["close!", "c!"], "close, dropping unsaved edits"),
    (&["reload"], "read the file again, over edits"),
    (&["fmt", "format"], "format the file"),
    (&["lsp-restart"], "start the language server again"),
    (&["raw"], "edit conflict markers as text"),
    (&["resolve"], "resolve the file's conflicts"),
    (&["vsplit", "vs"], "open in a pane to the right"),
    (&["split", "sp"], "open in a pane below"),
];

/// The commands whose argument is a path.
const TAKE_PATHS: &[&str] = &["e", "edit", "open", "o", "w"];

/// The most paths offered.
const MAX_PATHS: usize = 200;

/// A completion: the line it makes, and how the menu shows it.
pub struct Offer {
    line: String,
    key: String,
    what: &'static str,
}

/// What Tab steps through, and the one it filled in.
pub struct Completing {
    offers: Vec<Offer>,
    pub at: Option<usize>,
}

impl Completing {
    pub fn new(offers: Vec<Offer>) -> Self {
        Self { offers, at: None }
    }

    pub fn count(&self) -> usize {
        self.offers.len()
    }

    /// The line of the next offer, or the one before, around the ends.
    pub fn step(&mut self, forward: bool) -> Option<String> {
        let n = self.offers.len();
        if n == 0 {
            return None;
        }
        let at = match (self.at, forward) {
            (Some(i), true) => (i + 1) % n,
            (None, true) => 0,
            (Some(i), false) => (i + n - 1) % n,
            (None, false) => n - 1,
        };
        self.at = Some(at);
        Some(self.offers[at].line.clone())
    }

    pub fn menu(&self) -> Vec<(String, &'static str)> {
        self.offers
            .iter()
            .map(|o| (o.key.clone(), o.what))
            .collect()
    }
}

/// The menu for `text` typed: with nothing typed, every command and going to a line.
pub fn menu(text: &str) -> Vec<(String, &'static str)> {
    let mut out = Completing::new(fills(text)).menu();
    if text.is_empty() {
        out.push(("N".into(), "go to line N"));
    }
    out
}

/// What `text` typed completes to.
pub fn fills(text: &str) -> Vec<Offer> {
    match text.split_once(' ') {
        None => commands(text),
        Some((name, arg)) if TAKE_PATHS.contains(&name) => {
            let cwd = std::env::current_dir().unwrap_or_default();
            paths(&cwd, name, arg.trim_start())
        }
        Some(_) => vec![],
    }
}

/// The commands with a name `typed` matches, best first, each filling in that name.
fn commands(typed: &str) -> Vec<Offer> {
    let mut found: Vec<(i64, Offer)> = COMMANDS
        .iter()
        .filter_map(|&(names, what)| {
            // Ties go to the name listed first.
            let (score, name) = names
                .iter()
                .rev()
                .filter_map(|n| fuzzy::score(typed, n).map(|m| (m.score, *n)))
                .max_by_key(|(s, _)| *s)?;
            let offer = Offer {
                line: name.to_string(),
                key: names.join(", "),
                what,
            };
            Some((score, offer))
        })
        .collect();
    found.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    found.into_iter().map(|(_, o)| o).collect()
}

/// The files and folders `arg`'s last part matches in the folder before it, from `cwd`.
/// Folders end in `/`. Hidden ones show once a `.` is typed.
fn paths(cwd: &Path, name: &str, arg: &str) -> Vec<Offer> {
    let (dir, part) = arg.split_at(arg.rfind('/').map_or(0, |i| i + 1));
    let Ok(read) = std::fs::read_dir(cwd.join(dir)) else {
        return vec![];
    };
    let mut entries: Vec<String> = read
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let folder = e.path().is_dir();
            (part.starts_with('.') || !n.starts_with('.'))
                .then(|| if folder { format!("{n}/") } else { n })
        })
        .collect();
    entries.sort();
    let ranked: Vec<String> = if part.is_empty() {
        entries
    } else {
        fuzzy::rank(part, entries, |e| e.as_str())
            .into_iter()
            .map(|(e, _)| e)
            .collect()
    };
    ranked
        .into_iter()
        .take(MAX_PATHS)
        .map(|e| Offer {
            line: format!("{name} {dir}{e}"),
            key: e,
            what: "",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(offers: &[Offer]) -> Vec<&str> {
        offers.iter().map(|o| o.line.as_str()).collect()
    }

    #[test]
    fn command_names_match_fuzzily_by_any_name_and_fill_in_the_one_matched() {
        let found = commands("opn");
        assert_eq!(lines(&found)[0], "open");
        assert_eq!(found[0].key, "e, edit, open, o");
        assert_eq!(lines(&commands("vs"))[0], "vs");
        assert!(commands("zzz").is_empty());
        // Nothing typed lists every command in order.
        assert_eq!(commands("").len(), COMMANDS.len());
        assert_eq!(lines(&commands(""))[0], "e");
    }

    #[test]
    fn paths_complete_in_the_folder_typed_with_folders_ending_in_a_slash() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/edit")).unwrap();
        for f in ["src/main.rs", "src/menu.rs", ".hidden", "README"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        assert_eq!(lines(&paths(dir.path(), "e", "")), ["e README", "e src/"]);
        assert_eq!(lines(&paths(dir.path(), "e", ".")), ["e .hidden"]);
        assert_eq!(
            lines(&paths(dir.path(), "o", "src/")),
            ["o src/edit/", "o src/main.rs", "o src/menu.rs"]
        );
        assert_eq!(lines(&paths(dir.path(), "w", "src/ma")), ["w src/main.rs"]);
        assert!(paths(dir.path(), "e", "nope/").is_empty());
    }

    #[test]
    fn tab_steps_through_the_offers_and_around_both_ways() {
        let mut c = Completing::new(commands("q"));
        let first = c.step(true);
        assert_eq!(first.as_deref(), Some("q"));
        let back = c.step(false);
        assert_eq!(back, c.offers.last().map(|o| o.line.clone()));
        assert_eq!(c.step(true), first);
    }
}
