//! The files the last review loaded, so loading it again works out only the ones that changed.

use std::collections::HashMap;
use std::sync::Arc;

use lgtm_core::anchor::MatchConfig;
use lgtm_core::jj::FileDiff;
use lgtm_core::review::file::{ReviewFile, Sides as Commits, Text};

use super::highlight::Sides;

/// A file as it was read: its diff and both sides' text, and how rows are matched in it.
#[derive(Clone, PartialEq)]
pub struct Input {
    pub diff: FileDiff,
    pub old: Option<String>,
    pub new: Option<String>,
    pub cfg: MatchConfig,
    pub skipped: bool,
}

/// What's worked out from an [`Input`].
pub struct Built {
    input: Input,
    pub sides: Option<Arc<Sides>>,
    file: ReviewFile,
}

impl Built {
    pub fn of(input: Input, commits: &Commits) -> Self {
        let d = &input.diff;
        let (old, new) = (input.old.as_deref(), input.new.as_deref());
        let text = |text| Text { text, parsed: None };
        Built {
            sides: (!d.binary && !d.hunks.is_empty())
                .then(|| Arc::new(Sides::of(&d.path, old, new))),
            file: ReviewFile::build(commits, d, text(old), text(new), input.cfg, input.skipped),
            input,
        }
    }

    /// The file's review state between `commits`, which may have moved since it was built.
    pub fn file(&self, commits: &Commits) -> ReviewFile {
        let mut file = self.file.clone();
        file.old.commit = commits.old.clone();
        file.new.commit = Some(commits.new.clone());
        file
    }
}

/// The last load's files, by path.
#[derive(Default)]
pub struct Seen(HashMap<String, Arc<Built>>);

impl Seen {
    /// The file built before from the same `input`.
    pub fn get(&self, input: &Input) -> Option<Arc<Built>> {
        self.0
            .get(&input.diff.path)
            .filter(|b| b.input == *input)
            .cloned()
    }

    /// Keeps `files` in place of what was kept.
    pub fn keep(&mut self, files: impl IntoIterator<Item = Arc<Built>>) {
        self.0 = files
            .into_iter()
            .map(|b| (b.input.diff.path.clone(), b))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lgtm_core::diff::{FileStatus, parse_git};

    fn input(new: &str) -> Input {
        let patch = format!(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,1 +1,1 @@\n-one\n+{new}\n"
        );
        Input {
            diff: FileDiff {
                path: "a.rs".into(),
                old_path: None,
                status: FileStatus::Modified,
                binary: false,
                conflict: false,
                old_exec: false,
                new_exec: false,
                blobs: None,
                hunks: parse_git(&patch).unwrap().remove(0).hunks,
            },
            old: Some("one\n".into()),
            new: Some(format!("{new}\n")),
            cfg: MatchConfig::default(),
            skipped: false,
        }
    }

    #[test]
    fn a_file_read_the_same_is_kept_and_names_the_commits_of_this_load() {
        let commits = |new: &str| Commits {
            old: Some("base".into()),
            new: new.into(),
        };
        let mut seen = Seen::default();
        seen.keep([Arc::new(Built::of(input("two"), &commits("c1")))]);
        let kept = seen.get(&input("two")).unwrap();
        assert_eq!(kept.file(&commits("c2")).new.commit.as_deref(), Some("c2"));
        assert!(seen.get(&input("three")).is_none());
    }
}
