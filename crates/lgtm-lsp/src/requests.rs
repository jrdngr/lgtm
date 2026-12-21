//! Asking for what covers more than a spot: renames, formatting and symbols.

use std::path::Path;

use ropey::Rope;
use serde_json::json;

use crate::server::Ask;
use crate::{At, Lsp, uri};

impl Lsp {
    /// Asks for the edits that rename the symbol at a spot to `name`.
    pub fn rename(&mut self, at: At, name: &str) -> Option<u64> {
        let extra = json!({"newName": name});
        self.ask(at, "textDocument/rename", extra, Ask::Rename)
    }

    /// Asks for the edits that format the file, indented by `tab` columns, or by tabs that
    /// wide without `spaces`.
    pub fn format(
        &mut self,
        path: &Path,
        (text, version): (&Rope, u64),
        (tab, spaces): (usize, bool),
    ) -> Option<u64> {
        self.sync(path, text, version);
        let params = json!({
            "textDocument": {"uri": uri::from_path(path)},
            "options": {"tabSize": tab, "insertSpaces": spaces},
        });
        self.send(path, "textDocument/formatting", params, |t| {
            Ask::Format(t, path.to_path_buf())
        })
    }

    /// Asks for the symbols in the file.
    pub fn symbols(&mut self, path: &Path, text: &Rope, version: u64) -> Option<u64> {
        self.sync(path, text, version);
        let params = json!({"textDocument": {"uri": uri::from_path(path)}});
        self.send(path, "textDocument/documentSymbol", params, |t| {
            Ask::Symbols(t, Some(path.to_path_buf()))
        })
    }

    /// Asks for the symbols matching `query` in the project of the file at `path`.
    pub fn find_symbols(&mut self, path: &Path, query: &str) -> Option<u64> {
        let params = json!({"query": query});
        self.send(path, "workspace/symbol", params, |t| Ask::Symbols(t, None))
    }

    /// Sends a request to the server of the file at `path`.
    fn send(
        &mut self,
        path: &Path,
        method: &str,
        params: serde_json::Value,
        ask: impl FnOnce(u64) -> Ask,
    ) -> Option<u64> {
        let ticket = self.take_ticket();
        self.ready_server(path)?
            .request(method, params, ask(ticket));
        Some(ticket)
    }
}
