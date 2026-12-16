//! What the editor had open in a folder, kept between runs in the data folder, one file per
//! folder.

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
    path: Option<PathBuf>,
    root: PathBuf,
    last: Option<Session>,
}

impl Keeper {
    pub fn new(root: &Path) -> Self {
        let path = lgtm_core::paths::data_dir().map(|d| file_in(&d, root));
        Self::at(path, root)
    }

    fn at(path: Option<PathBuf>, root: &Path) -> Self {
        Self {
            path,
            root: root.to_path_buf(),
            last: None,
        }
    }

    /// The session last saved for the folder, if any.
    pub fn load(&mut self) -> Option<Session> {
        let text = std::fs::read_to_string(self.path.as_ref()?).ok()?;
        let session: Session = serde_json::from_str(&text).ok()?;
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
        let Some(p) = self.path.as_ref() else { return };
        if let (Some(dir), Ok(text)) = (p.parent(), serde_json::to_string_pretty(&session)) {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(p, text);
        }
        self.last = Some(session);
    }
}

/// The session file for the folder at `root` in the data folder `data`.
fn file_in(data: &Path, root: &Path) -> PathBuf {
    data.join("sessions")
        .join(format!("{}.json", lgtm_core::paths::key(root)))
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
        let keeper = |root| Keeper::at(Some(file_in(data.path(), root)), root);
        keeper(a).keep(session("a.rs"));
        keeper(b).keep(session("b.rs"));
        let loaded = keeper(a).load().unwrap();
        assert_eq!(loaded.current.as_deref(), Some("a.rs"));
        assert_eq!(loaded.root, a);
        assert!(keeper(Path::new("/w/c")).load().is_none());
    }
}
