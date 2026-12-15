//! Handing a file link to an `lgtm` already open beside the terminal it was clicked in.

use std::path::Path;
use std::time::Duration;

use lgterm_proto::{OpenFile, Reply};

use super::Workspace;
use crate::model::{Tab, TermId};

/// How long an `lgtm` has to take a file before a new one opens it.
const TIMEOUT: Duration = Duration::from_millis(500);

impl Workspace {
    /// Opens `path` at `line` in an `lgtm` running in `cwd`, looking first in the space of
    /// `from`, the terminal the link was clicked in. Returns the terminal that took it.
    pub(super) fn lgtm_beside(
        &self,
        from: TermId,
        cwd: &Path,
        path: &Path,
        line: u32,
    ) -> Option<TermId> {
        let socket = self.spawn_env.socket.as_deref()?;
        let near: Vec<TermId> = self
            .model
            .space_of(Tab::Term(from))
            .map(|s| s.terms().collect())
            .unwrap_or_default();
        let rest = self.model.terms().into_iter().filter(|t| !near.contains(t));
        let open = OpenFile {
            path: path.to_path_buf(),
            line,
        };
        near.iter()
            .copied()
            .chain(rest)
            .filter(|&t| t != from && self.cwd_of(Tab::Term(t)) == cwd)
            .find(|&t| {
                let at = lgterm_proto::editor_socket(socket, t);
                at.exists()
                    && matches!(
                        lgterm_proto::call(&at, &open, Some(TIMEOUT)),
                        Ok(Reply::Ok(_))
                    )
            })
    }
}
