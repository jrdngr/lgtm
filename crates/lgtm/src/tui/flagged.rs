//! Files with errors or warnings from the language servers, coloring their names and their
//! folders' names in the file tree over how the change touches them.

use std::collections::HashMap;

use lgtm_lsp::Severity;
use ratatui::style::Color;

use super::theme::{AMBER, RED};

/// The worst problem of each file and of each folder that holds one, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flagged {
    files: HashMap<String, Severity>,
    dirs: HashMap<String, Severity>,
}

impl Flagged {
    /// Takes each file's problems' severities. Only errors and warnings count.
    pub fn new(files: impl IntoIterator<Item = (String, Severity)>) -> Self {
        let mut f = Self::default();
        for (path, s) in files {
            if s > Severity::Warning {
                continue;
            }
            let mut dir = path.as_str();
            while let Some(i) = dir.rfind('/') {
                dir = &dir[..i];
                let at = f.dirs.entry(dir.to_string()).or_insert(s);
                *at = (*at).min(s);
            }
            let at = f.files.entry(path).or_insert(s);
            *at = (*at).min(s);
        }
        f
    }

    pub fn file(&self, path: &str) -> Option<Color> {
        self.files.get(path).copied().map(color)
    }

    pub fn dir(&self, path: &str) -> Option<Color> {
        self.dirs.get(path).copied().map(color)
    }
}

fn color(s: Severity) -> Color {
    match s {
        Severity::Error => RED,
        _ => AMBER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_outrank_warnings_on_files_and_their_folders() {
        let f = Flagged::new([
            ("src/a/x.rs".to_string(), Severity::Warning),
            ("src/a/x.rs".to_string(), Severity::Error),
            ("src/b.rs".to_string(), Severity::Warning),
            ("src/c.rs".to_string(), Severity::Hint),
            ("lib/d.rs".to_string(), Severity::Info),
        ]);
        assert_eq!(f.file("src/a/x.rs"), Some(RED));
        assert_eq!(f.dir("src/a"), Some(RED));
        assert_eq!(f.dir("src"), Some(RED));
        assert_eq!(f.file("src/b.rs"), Some(AMBER));
        assert_eq!(f.file("src/c.rs"), None);
        assert_eq!(f.dir("lib"), None);
    }
}
