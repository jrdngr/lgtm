//! Language servers for the editor: started per language and project folder on the first
//! file opened, kept in step with the buffers, and asked about positions in them. Answers
//! come back from [`Lsp::poll`] as [`Event`]s.

mod client;
pub mod config;
mod parse;
pub mod pos;
mod rpc;
mod server;
pub mod uri;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use ropey::Rope;
use serde_json::{Value, json};

pub use config::Config;
pub use parse::{Diagnostic, Item, Location, Severity};
pub use pos::{Encoding, Pos, Range};

use client::{Client, Incoming};
use server::{Ask, Server};

/// Where to go from a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    Definition,
    TypeDefinition,
    Implementation,
    References,
}

impl Goto {
    fn method(self) -> &'static str {
        match self {
            Goto::Definition => "textDocument/definition",
            Goto::TypeDefinition => "textDocument/typeDefinition",
            Goto::Implementation => "textDocument/implementation",
            Goto::References => "textDocument/references",
        }
    }

    /// What it finds, for saying it found none.
    pub fn noun(self) -> &'static str {
        match self {
            Goto::Definition => "definition",
            Goto::TypeDefinition => "type definition",
            Goto::Implementation => "implementation",
            Goto::References => "references",
        }
    }
}

/// An answer, or news from a server.
#[derive(Debug)]
pub enum Event {
    Hover {
        ticket: u64,
        text: Option<String>,
    },
    Goto {
        ticket: u64,
        kind: Goto,
        found: Vec<Location>,
        enc: Encoding,
    },
    Completion {
        ticket: u64,
        items: Vec<Item>,
        incomplete: bool,
        enc: Encoding,
    },
    /// A file's diagnostics changed.
    Diagnostics(PathBuf),
    /// Something to tell the user: a server that failed, or its own message.
    Notice(String),
}

/// A spot in an open file, to ask about.
#[derive(Clone, Copy)]
pub struct At<'a> {
    pub path: &'a Path,
    pub text: &'a Rope,
    /// The buffer's version, which bumps on every change.
    pub version: u64,
    /// A char offset.
    pub at: usize,
}

struct Doc {
    server: usize,
    version: u64,
}

pub struct Lsp {
    config: Config,
    top: PathBuf,
    shell: String,
    servers: Vec<Option<Server>>,
    docs: HashMap<PathBuf, Doc>,
    diagnostics: HashMap<PathBuf, Vec<Diagnostic>>,
    /// Languages and folders whose server failed, not started again.
    failed: HashSet<(String, PathBuf)>,
    tx: Sender<(usize, Incoming)>,
    rx: Receiver<(usize, Incoming)>,
    events: Vec<Event>,
    next_ticket: u64,
}

impl Lsp {
    /// Servers for files below `top`, the repo's root, started through `shell`.
    pub fn new(config: Config, top: &Path, shell: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            config,
            top: top.to_path_buf(),
            shell: shell.to_string(),
            servers: vec![],
            docs: HashMap::new(),
            diagnostics: HashMap::new(),
            failed: HashSet::new(),
            tx,
            rx,
            events: vec![],
            next_ticket: 1,
        }
    }

    /// Tells the file's server it's open, starting the server if it's the language's first.
    /// Files no server is for are left alone.
    pub fn open(&mut self, path: &Path, text: &Rope, version: u64) {
        if self.docs.contains_key(path) {
            return;
        }
        let Some(n) = self.server_for(path) else {
            return;
        };
        let Some(s) = self.servers[n].as_mut() else {
            return;
        };
        s.notify(
            "textDocument/didOpen",
            json!({"textDocument": {
                "uri": uri::from_path(path),
                "languageId": s.lang,
                "version": version as i64,
                "text": text.to_string(),
            }}),
        );
        self.docs
            .insert(path.to_path_buf(), Doc { server: n, version });
    }

    /// Sends the file's text when it changed since last sent.
    pub fn sync(&mut self, path: &Path, text: &Rope, version: u64) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        if doc.version == version {
            return;
        }
        doc.version = version;
        if let Some(s) = self.servers[doc.server].as_mut() {
            s.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri::from_path(path), "version": version as i64},
                    "contentChanges": [{"text": text.to_string()}],
                }),
            );
        }
    }

    pub fn saved(&mut self, path: &Path) {
        if let Some(s) = self.doc_server(path) {
            s.notify(
                "textDocument/didSave",
                json!({"textDocument": {"uri": uri::from_path(path)}}),
            );
        }
    }

    pub fn close(&mut self, path: &Path) {
        if let Some(s) = self.doc_server(path) {
            s.notify(
                "textDocument/didClose",
                json!({"textDocument": {"uri": uri::from_path(path)}}),
            );
        }
        self.docs.remove(path);
    }

    /// The files servers are keeping.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.docs.keys().cloned().collect()
    }

    /// Whether a server is keeping the file.
    pub fn has(&self, path: &Path) -> bool {
        self.docs.contains_key(path)
    }

    pub fn diagnostics(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// How the file's server counts columns.
    pub fn encoding(&self, path: &Path) -> Encoding {
        self.docs
            .get(path)
            .and_then(|d| self.servers[d.server].as_ref())
            .map_or(Encoding::default(), |s| s.enc)
    }

    /// The file's server, and what it's busy with: starting, or its progress.
    pub fn status(&self, path: &Path) -> Option<(String, Option<String>)> {
        let s = self.servers[self.docs.get(path)?.server].as_ref()?;
        Some((s.name.clone(), s.busy()))
    }

    pub fn hover(&mut self, at: At) -> Option<u64> {
        self.ask(at, "textDocument/hover", json!({}), Ask::Hover)
    }

    pub fn goto(&mut self, at: At, kind: Goto) -> Option<u64> {
        let extra = match kind {
            Goto::References => json!({"context": {"includeDeclaration": true}}),
            _ => json!({}),
        };
        self.ask(at, kind.method(), extra, |t| Ask::Goto(t, kind))
    }

    /// Asks for completions at the cursor. `trigger` is the char typed that asked, when the
    /// server named it as one that should.
    pub fn complete(&mut self, at: At, trigger: Option<char>) -> Option<u64> {
        let context = match trigger {
            Some(c) => json!({"context": {"triggerKind": 2, "triggerCharacter": c.to_string()}}),
            None => json!({"context": {"triggerKind": 1}}),
        };
        self.ask(at, "textDocument/completion", context, |t| {
            Ask::Completion(t)
        })
    }

    /// Whether typing `c` in the file should ask for completions.
    pub fn triggers(&self, path: &Path, c: char) -> bool {
        self.docs
            .get(path)
            .and_then(|d| self.servers[d.server].as_ref())
            .is_some_and(|s| s.triggers.contains(&c))
    }

    /// Answers and news since the last call. Also answers what servers asked.
    pub fn poll(&mut self) -> Vec<Event> {
        while let Ok((n, incoming)) = self.rx.try_recv() {
            match incoming {
                Incoming::Message(msg) => self.message(n, msg),
                Incoming::Closed => self.closed(n),
            }
        }
        std::mem::take(&mut self.events)
    }

    fn ask(
        &mut self,
        at: At,
        method: &str,
        extra: Value,
        ask: impl FnOnce(u64) -> Ask,
    ) -> Option<u64> {
        self.sync(at.path, at.text, at.version);
        let ticket = self.next_ticket;
        let n = self.docs.get(at.path)?.server;
        let s = self.servers[n].as_mut()?;
        if !s.ready {
            self.events
                .push(Event::Notice(format!("{} is starting", s.name)));
            return None;
        }
        let mut params = json!({
            "textDocument": {"uri": uri::from_path(at.path)},
            "position": pos::to_pos(at.text, at.at, s.enc).json(),
        });
        if let (Some(p), Value::Object(extra)) = (params.as_object_mut(), extra) {
            p.extend(extra);
        }
        s.request(method, params, ask(ticket));
        self.next_ticket += 1;
        Some(ticket)
    }

    fn doc_server(&mut self, path: &Path) -> Option<&mut Server> {
        let n = self.docs.get(path)?.server;
        self.servers[n].as_mut()
    }

    /// The running server for the file, started if need be.
    fn server_for(&mut self, path: &Path) -> Option<usize> {
        let lang = self.config.lang_of(path)?.clone();
        let root = config::root_for(&lang, path, &self.top);
        let found = self.servers.iter().position(|s| {
            s.as_ref()
                .is_some_and(|s| s.lang == lang.name && s.root == root)
        });
        if found.is_some() {
            return found;
        }
        let key = (lang.name.clone(), root.clone());
        if self.failed.contains(&key) {
            return None;
        }
        let n = self.servers.len();
        let argv = config::argv(&lang.commands, &self.shell);
        match Client::spawn(&argv, &root, n, self.tx.clone()) {
            Ok(client) => {
                self.servers.push(Some(Server::start(&lang, &root, client)));
                Some(n)
            }
            Err(e) => {
                self.failed.insert(key);
                self.events
                    .push(Event::Notice(format!("couldn't start {}: {e}", lang.name)));
                None
            }
        }
    }

    fn message(&mut self, n: usize, msg: Value) {
        let Some(s) = self.servers.get_mut(n).and_then(Option::as_mut) else {
            return;
        };
        let method = msg.get("method").and_then(Value::as_str);
        match (method, msg.get("id")) {
            (Some(method), Some(id)) => s.answer(method, id.clone(), &msg["params"]),
            (Some(method), None) => {
                let params = &msg["params"];
                if method == "textDocument/publishDiagnostics" {
                    self.published(params);
                } else if let Some(e) = s.notified(method, params) {
                    self.events.push(e);
                }
            }
            (None, Some(id)) => {
                let Some(id) = id.as_i64() else { return };
                if let Some(e) = s.answered(id, &msg) {
                    self.events.push(e);
                }
            }
            (None, None) => {}
        }
    }

    fn published(&mut self, params: &Value) {
        let Some(path) = params
            .get("uri")
            .and_then(Value::as_str)
            .and_then(uri::to_path)
        else {
            return;
        };
        let list = parse::diagnostics(&params["diagnostics"]);
        self.diagnostics.insert(path.clone(), list);
        self.events.push(Event::Diagnostics(path));
    }

    /// A server's output closed: it's not started again, and its files lose their
    /// diagnostics.
    fn closed(&mut self, n: usize) {
        let Some(s) = self.servers.get_mut(n).and_then(Option::take) else {
            return;
        };
        self.failed.insert((s.lang.clone(), s.root.clone()));
        let why = s.client.last_error().unwrap_or_else(|| "exited".into());
        self.events
            .push(Event::Notice(format!("{} stopped: {why}", s.name)));
        let gone: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|(_, d)| d.server == n)
            .map(|(p, _)| p.clone())
            .collect();
        for p in gone {
            self.docs.remove(&p);
            if self.diagnostics.remove(&p).is_some() {
                self.events.push(Event::Diagnostics(p));
            }
        }
    }
}
