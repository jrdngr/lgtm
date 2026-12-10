//! Files changed on disk outside the editor, passed on to the servers, which don't watch the
//! disk themselves once a client says it will.

use std::path::Path;

use serde_json::{Value, json};

use crate::{Lsp, uri};

/// `workspace/didChangeWatchedFiles` change types.
const CREATED: u8 = 1;
const CHANGED: u8 = 2;
const DELETED: u8 = 3;

impl Lsp {
    /// Tells each server about the files at `paths`, relative to the repo's root, that were
    /// written, made or deleted.
    pub fn files_changed(&mut self, paths: &[String]) {
        let changes: Vec<(std::path::PathBuf, u8)> = paths
            .iter()
            .map(|p| self.top.join(p))
            .map(|path| {
                let kind = if !path.exists() {
                    self.on_disk.remove(&path);
                    DELETED
                } else if self.on_disk.insert(path.clone()) {
                    CREATED
                } else {
                    CHANGED
                };
                (path, kind)
            })
            .collect();
        for s in self.servers.iter_mut().flatten() {
            let mine: Vec<Value> = changes
                .iter()
                .filter(|(path, _)| path.starts_with(&s.root))
                .map(|(path, kind)| change(path, *kind))
                .collect();
            if !mine.is_empty() {
                s.notify("workspace/didChangeWatchedFiles", json!({"changes": mine}));
            }
        }
    }
}

fn change(path: &Path, kind: u8) -> Value {
    json!({"uri": uri::from_path(path), "type": kind})
}
