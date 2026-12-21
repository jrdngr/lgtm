//! Language servers for the editor: started per language and project folder on the first
//! file opened, kept in step with the buffers, and asked about positions in them. Answers
//! come back from [`Lsp::poll`] as [`Event`]s.

mod client;
pub mod config;
mod parse;
pub mod pos;
mod requests;
mod rpc;
mod server;
pub mod signature;
mod symbols;
pub mod uri;
mod watched;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use ropey::Rope;
use serde_json::{Value, json};

pub use config::Config;
pub use parse::{Action, Diagnostic, FileEdit, Item, Location, Severity};
pub use pos::{Encoding, Pos, Range};
pub use signature::{Signature, Signatures};
pub use symbols::Symbol;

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
    Actions {
        ticket: u64,
        actions: Vec<Action>,
        enc: Encoding,
    },
    /// An action filled in with its edits. `None` when the server sent nothing usable.
    Resolved {
        ticket: u64,
        action: Option<Action>,
        enc: Encoding,
    },
    /// A completion filled in with its docs. `None` when the server sent nothing usable.
    ItemResolved {
        ticket: u64,
        item: Option<Item>,
    },
    /// Signature help at a spot. `None` when there's none.
    Signatures {
        ticket: u64,
        found: Option<Signatures>,
    },
    /// The edits a rename or formatting makes.
    Edits {
        ticket: u64,
        edits: Vec<FileEdit>,
        enc: Encoding,
    },
    Symbols {
        ticket: u64,
        found: Vec<Symbol>,
        enc: Encoding,
    },
    /// Edits a server asked to make, after running a command.
    ApplyEdit {
        edits: Vec<FileEdit>,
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

/// The language and project folder a server is for.
type Key = (String, PathBuf);

/// A server that isn't running and won't be started until asked.
struct Failed {
    name: String,
    why: String,
}

/// A working server that stops is started again, unless it did so this recently.
const CRASH_LOOP: Duration = Duration::from_secs(60);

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
    /// Languages and folders whose server failed, not started again, and why.
    failed: HashMap<Key, Failed>,
    /// When a working server last stopped by itself.
    crashed: HashMap<Key, Instant>,
    tx: Sender<(usize, Incoming)>,
    rx: Receiver<(usize, Incoming)>,
    events: Vec<Event>,
    next_ticket: u64,
    /// Files told to the servers as on disk, so the next change to one isn't a new file.
    on_disk: HashSet<PathBuf>,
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
            failed: HashMap::new(),
            crashed: HashMap::new(),
            tx,
            rx,
            events: vec![],
            next_ticket: 1,
            on_disk: HashSet::new(),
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

    /// Why no server keeps the file: its server failed, or none is for its language.
    pub fn why_none(&self, path: &Path) -> String {
        let Some(lang) = self.config.lang_of(path) else {
            return "no language server".into();
        };
        self.failed_for(path).map_or_else(
            || format!("no {} language server", lang.name),
            |f| f.why.clone(),
        )
    }

    /// The file's server, when it failed and isn't running.
    pub fn stopped(&self, path: &Path) -> Option<&str> {
        self.failed_for(path).map(|f| f.name.as_str())
    }

    fn failed_for(&self, path: &Path) -> Option<&Failed> {
        if self.failed.is_empty() {
            return None;
        }
        self.failed.get(&self.key(path)?)
    }

    fn key(&self, path: &Path) -> Option<Key> {
        let lang = self.config.lang_of(path)?;
        Some((lang.name.clone(), config::root_for(lang, path, &self.top)))
    }

    /// Stops the file's server if it runs, and lets it start again when its files next open.
    /// False when no server is for the file.
    pub fn restart(&mut self, path: &Path) -> bool {
        let Some(key) = self.key(path) else {
            return false;
        };
        self.failed.remove(&key);
        self.crashed.remove(&key);
        let running = self.servers.iter().position(|s| {
            s.as_ref()
                .is_some_and(|s| s.lang == key.0 && s.root == key.1)
        });
        if let Some(n) = running {
            self.servers[n] = None;
            self.drop_docs(n);
        }
        true
    }

    pub fn diagnostics(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// Each file with problems, and its worst one's severity.
    pub fn worst(&self) -> impl Iterator<Item = (&Path, Severity)> {
        self.diagnostics.iter().filter_map(|(path, list)| {
            let worst = list.iter().map(|d| d.severity).min()?;
            Some((path.as_path(), worst))
        })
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

    /// Asks the file's server to fill in a completion's docs, when it does that.
    pub fn resolve_item(&mut self, path: &Path, item: &Item) -> Option<u64> {
        let ticket = self.take_ticket();
        let s = self.ready_server(path)?;
        if !s.resolves {
            return None;
        }
        s.request(
            "completionItem/resolve",
            item.raw.clone(),
            Ask::ResolveItem(ticket),
        );
        Some(ticket)
    }

    /// Asks for the signatures of the call at the cursor, when the file's server is ready and
    /// gives them.
    pub fn signature_help(&mut self, at: At) -> Option<u64> {
        self.server_of(at.path)?.sig_triggers.as_ref()?;
        self.ask(at, "textDocument/signatureHelp", json!({}), Ask::Signatures)
    }

    /// Whether typing `c` in the file should ask for signature help: one of its server's
    /// trigger chars, or, while it shows, one of its retrigger chars.
    pub fn sig_triggers(&self, path: &Path, c: char, showing: bool) -> bool {
        self.server_of(path).is_some_and(|s| {
            s.sig_triggers.as_ref().is_some_and(|t| t.contains(&c))
                || showing && s.sig_retriggers.contains(&c)
        })
    }

    /// The file's server, once its handshake is done.
    fn server_of(&self, path: &Path) -> Option<&Server> {
        let s = self.servers[self.docs.get(path)?.server].as_ref()?;
        s.ready.then_some(s)
    }

    /// Asks for the fixes and refactors over chars `at.at..to`, with the diagnostics there.
    pub fn code_actions(&mut self, at: At, to: usize) -> Option<u64> {
        self.sync(at.path, at.text, at.version);
        let s = self.ready_server(at.path)?;
        let enc = s.enc;
        let range = Range {
            start: pos::to_pos(at.text, at.at, enc),
            end: pos::to_pos(at.text, to, enc),
        };
        let (first, last) = (range.start.line, range.end.line);
        let here: Vec<Value> = self
            .diagnostics(at.path)
            .iter()
            .filter(|d| d.range.start.line <= last && d.range.end.line >= first)
            .map(|d| d.raw.clone())
            .collect();
        let params = json!({
            "textDocument": {"uri": uri::from_path(at.path)},
            "range": {"start": range.start.json(), "end": range.end.json()},
            "context": {"diagnostics": here, "triggerKind": 1},
        });
        let ticket = self.take_ticket();
        self.ready_server(at.path)?.request(
            "textDocument/codeAction",
            params,
            Ask::Actions(ticket),
        );
        Some(ticket)
    }

    /// Asks the file's server to fill in `action`'s edits.
    pub fn resolve(&mut self, path: &Path, action: &Action) -> Option<u64> {
        let ticket = self.take_ticket();
        self.ready_server(path)?.request(
            "codeAction/resolve",
            action.raw.clone(),
            Ask::Resolve(ticket),
        );
        Some(ticket)
    }

    /// Runs a command, as a code action names it, on the file's server.
    pub fn execute(&mut self, path: &Path, command: &Value) {
        let params = json!({
            "command": command["command"],
            "arguments": command.get("arguments").cloned().unwrap_or(json!([])),
        });
        if let Some(s) = self.ready_server(path) {
            s.request("workspace/executeCommand", params, Ask::Execute);
        }
    }

    fn take_ticket(&mut self) -> u64 {
        self.next_ticket += 1;
        self.next_ticket - 1
    }

    /// The file's server, once its handshake is done.
    fn ready_server(&mut self, path: &Path) -> Option<&mut Server> {
        let n = self.docs.get(path)?.server;
        let s = self.servers[n].as_mut()?;
        if !s.ready {
            let name = s.name.clone();
            self.events
                .push(Event::Notice(format!("{name} is starting")));
            return None;
        }
        self.servers[n].as_mut()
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
        let key: Key = (lang.name.clone(), root.clone());
        if self.failed.contains_key(&key) {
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
                let why = format!("couldn't start {}: {e}", lang.name);
                let failed = Failed {
                    name: lang.name.clone(),
                    why: why.clone(),
                };
                self.failed.insert(key, failed);
                self.events.push(Event::Notice(why));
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
            (Some(method), Some(id)) => {
                if let Some(e) = s.answer(method, id.clone(), &msg["params"]) {
                    self.events.push(e);
                }
            }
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

    /// A server's output closed. One that worked starts again, unless it just did; any other
    /// stays down until asked for.
    fn closed(&mut self, n: usize) {
        let Some(s) = self.servers.get_mut(n).and_then(Option::take) else {
            return;
        };
        let why = s.client.last_error().unwrap_or_else(|| "exited".into());
        let why = format!("{} stopped: {why}", s.name);
        let key = (s.lang.clone(), s.root.clone());
        let looping = s.ready
            && self
                .crashed
                .insert(key.clone(), Instant::now())
                .is_some_and(|t| t.elapsed() < CRASH_LOOP);
        if s.ready && !looping {
            self.events
                .push(Event::Notice(format!("{why}. Starting it again")));
        } else {
            let name = s.name.clone();
            self.events.push(Event::Notice(why.clone()));
            self.failed.insert(key, Failed { name, why });
        }
        self.drop_docs(n);
    }

    /// Forgets the files server `n` kept, and their diagnostics.
    fn drop_docs(&mut self, n: usize) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_dies_at_start_is_why_its_files_have_none() {
        let config =
            Config::parse("[rust]\ncommand = \"echo 'error: no rust-analyzer' >&2; exit 1\"")
                .unwrap();
        let top = std::env::temp_dir();
        let file = top.join("lsp-dies.rs");
        let mut lsp = Lsp::new(config, &top, "/bin/sh");
        assert_eq!(lsp.why_none(&file), "no rust language server");

        lsp.open(&file, &Rope::from_str("fn main() {}"), 1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lsp.has(&file) && std::time::Instant::now() < deadline {
            lsp.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!lsp.has(&file));
        assert_eq!(lsp.why_none(&file), "rust stopped: error: no rust-analyzer");
        assert_eq!(lsp.stopped(&file), Some("rust"));
        assert_eq!(lsp.why_none(&top.join("a.txt")), "no language server");
    }

    /// Polls until `done`, opening the file again as the editor does.
    fn run(lsp: &mut Lsp, file: &Path, mut done: impl FnMut(&Lsp, &[Event]) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            lsp.open(file, &Rope::from_str("fn main() {}"), 1);
            let events = lsp.poll();
            if done(lsp, &events) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_crashed_server_starts_again_once_then_waits_to_be_asked() {
        // Answers the handshake, then dies.
        let script = r#"echo run >> "$0.runs"
body='{"jsonrpc":"2.0","id":1,"result":{"capabilities":{}}}'
printf 'Content-Length: %d\r\n\r\n%s' ${#body} "$body"
sleep 0.2
echo 'error: boom' >&2
"#;
        let top = std::env::temp_dir().join(format!("lsp-crash-{}", std::process::id()));
        std::fs::create_dir_all(&top).unwrap();
        let top = std::fs::canonicalize(top).unwrap();
        std::fs::write(top.join("server"), script).unwrap();
        let command = format!("sh {}", top.join("server").display());
        let config = Config::parse(&format!("[rust]\ncommand = \"{command}\"")).unwrap();
        let file = top.join("a.rs");
        let runs = || {
            let ran = std::fs::read_to_string(top.join("server.runs")).unwrap_or_default();
            ran.lines().count()
        };
        let mut lsp = Lsp::new(config, &top, "/bin/sh");

        assert!(run(&mut lsp, &file, |lsp, _| lsp.stopped(&file).is_some()));
        assert_eq!(runs(), 2);
        assert_eq!(lsp.why_none(&file), "rust stopped: error: boom");

        assert!(lsp.restart(&file));
        assert_eq!(lsp.stopped(&file), None);
        assert!(run(&mut lsp, &file, |lsp, _| lsp.status(&file).is_some()));
        std::fs::remove_dir_all(&top).unwrap();
    }
}
