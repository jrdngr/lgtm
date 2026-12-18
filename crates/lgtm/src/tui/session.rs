//! What the editor had open in a folder, kept between runs in the data folder, one file per
//! folder, plus one per folder and lgterm terminal so each terminal reopens what it had.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// The folder it's for.
    pub root: PathBuf,
    pub files: Vec<File>,
    /// The file in view, by name.
    pub current: Option<String>,
    /// Folders open in the file tree, by path in the root.
    pub folders: Vec<String>,
}

/// An open file and where it was left.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    /// The path in the root, or the whole path for a file outside it.
    pub name: String,
    /// The selection's ends, in chars.
    pub anchor: usize,
    pub head: usize,
    /// The first line in view, from 0.
    pub top: usize,
}

/// Loads and saves the session of the folder at `root`, writing only when it changed.
pub struct Keeper {
    /// Where it's kept, the first found loaded: the terminal's own file, then the folder's.
    paths: Vec<PathBuf>,
    root: PathBuf,
    last: Option<Session>,
}

impl Keeper {
    pub fn new(root: &Path) -> Self {
        let term = lgterm_proto::here().map(|(term, _)| term.to_string());
        let paths = match lgtm_core::paths::data_dir() {
            Some(d) => files_in(&d, root, term.as_deref()),
            None => Vec::new(),
        };
        Self::at(paths, root)
    }

    fn at(paths: Vec<PathBuf>, root: &Path) -> Self {
        Self {
            paths,
            root: root.to_path_buf(),
            last: None,
        }
    }

    /// The session last saved for the folder, if any.
    pub fn load(&mut self) -> Option<Session> {
        let session = self.paths.iter().find_map(|p| {
            let text = std::fs::read_to_string(p).ok()?;
            serde_json::from_str::<Session>(&text).ok()
        })?;
        (session.root == self.root).then(|| {
            self.last = Some(session.clone());
            session
        })
    }

    /// Saves `session` when it differs from the one last saved or loaded.
    pub fn keep(&mut self, mut session: Session) {
        session.root = self.root.clone();
        if self.last.as_ref() == Some(&session) {
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(&session) else {
            return;
        };
        for p in &self.paths {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(p, &text);
            }
        }
        self.last = Some(session);
    }
}

/// The session files for the folder at `root` in the data folder `data`: lgterm terminal
/// `term`'s own, then the folder's.
fn files_in(data: &Path, root: &Path, term: Option<&str>) -> Vec<PathBuf> {
    let dir = data.join("sessions");
    let key = lgtm_core::paths::key(root);
    let own = term.map(|t| dir.join(format!("{key}-{t}.json")));
    own.into_iter()
        .chain([dir.join(format!("{key}.json"))])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(name: &str) -> Session {
        Session {
            files: vec![File {
                name: name.into(),
                ..File::default()
            }],
            current: Some(name.into()),
            ..Session::default()
        }
    }

    #[test]
    fn each_folder_loads_only_its_own_session() {
        let data = tempfile::tempdir().unwrap();
        let (a, b) = (Path::new("/w/a"), Path::new("/w/b"));
        let keeper = |root| Keeper::at(files_in(data.path(), root, None), root);
        keeper(a).keep(session("a.rs"));
        keeper(b).keep(session("b.rs"));
        let loaded = keeper(a).load().unwrap();
        assert_eq!(loaded.current.as_deref(), Some("a.rs"));
        assert_eq!(loaded.root, a);
        assert!(keeper(Path::new("/w/c")).load().is_none());
    }

    #[test]
    fn each_terminal_loads_its_own_session_and_new_ones_the_folders_latest() {
        let data = tempfile::tempdir().unwrap();
        let root = Path::new("/w/a");
        let keeper = |term| Keeper::at(files_in(data.path(), root, term), root);
        keeper(Some("t1")).keep(session("one.rs"));
        keeper(Some("t2")).keep(session("two.rs"));
        let current = |term| keeper(term).load().unwrap().current.unwrap();
        assert_eq!(current(Some("t1")), "one.rs");
        assert_eq!(current(Some("t2")), "two.rs");
        assert_eq!(current(Some("t3")), "two.rs");
        assert_eq!(current(None), "two.rs");
    }
}
