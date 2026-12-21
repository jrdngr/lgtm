//! A server's state: its handshake, what's been asked of it, and its progress.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::client::Client;
use crate::config::Lang;
use crate::pos::Encoding;
use crate::{Event, FileEdit, Goto, parse, signature, symbols, uri};

/// What a request was, to read its answer.
pub enum Ask {
    Init,
    Hover(u64),
    Goto(u64, Goto),
    Completion(u64),
    Actions(u64),
    Resolve(u64),
    ResolveItem(u64),
    Signatures(u64),
    Rename(u64),
    /// Formatting this file.
    Format(u64, PathBuf),
    /// The symbols in this file, or the project's.
    Symbols(u64, Option<PathBuf>),
    /// A command run; its edits come as `workspace/applyEdit`.
    Execute,
}

pub struct Server {
    pub lang: String,
    pub root: PathBuf,
    pub client: Client,
    /// What it's called: its own name once it says, else its language's.
    pub name: String,
    /// Whether the handshake is done. Notifications wait for it.
    pub ready: bool,
    waiting: Vec<(String, Value)>,
    pub enc: Encoding,
    /// Chars that ask for completions as they're typed.
    pub triggers: Vec<char>,
    /// Whether it fills in completions' docs when asked.
    pub resolves: bool,
    /// Chars that ask for signature help as they're typed, when it gives any.
    pub sig_triggers: Option<Vec<char>>,
    /// Chars that ask again while signature help shows.
    pub sig_retriggers: Vec<char>,
    pending: HashMap<i64, Ask>,
    /// Work it reported as going, by token: its title and what it says now.
    progress: BTreeMap<String, (String, String)>,
}

impl Server {
    /// Sends the handshake's first half.
    pub fn start(lang: &Lang, root: &Path, mut client: Client) -> Self {
        let id = client.request("initialize", initialize(lang, root));
        Self {
            lang: lang.name.clone(),
            root: root.to_path_buf(),
            client,
            name: lang.name.clone(),
            ready: false,
            waiting: vec![],
            enc: Encoding::default(),
            triggers: vec![],
            resolves: false,
            sig_triggers: None,
            sig_retriggers: vec![],
            pending: HashMap::from([(id, Ask::Init)]),
            progress: BTreeMap::new(),
        }
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        if self.ready {
            self.client.notify(method, params);
        } else {
            self.waiting.push((method.to_string(), params));
        }
    }

    pub fn request(&mut self, method: &str, params: Value, ask: Ask) {
        let id = self.client.request(method, params);
        self.pending.insert(id, ask);
    }

    /// What it's busy with: starting, or the work it reported.
    pub fn busy(&self) -> Option<String> {
        if !self.ready {
            return Some("starting".into());
        }
        self.progress.values().next().map(|(_, text)| text.clone())
    }

    /// Answers a request from the server. Edits it asks to make come back as an event.
    pub fn answer(&mut self, method: &str, id: Value, params: &Value) -> Option<Event> {
        if method == "workspace/applyEdit" {
            self.client.respond(id, json!({"applied": true}));
            return Some(Event::ApplyEdit {
                edits: parse::workspace_edit(&params["edit"]),
                enc: self.enc,
            });
        }
        match method {
            "workspace/configuration" => {
                let n = params["items"].as_array().map_or(0, Vec::len);
                self.client.respond(id, Value::Array(vec![Value::Null; n]));
            }
            "workspace/workspaceFolders" => {
                self.client.respond(id, folders(&self.root));
            }
            "window/workDoneProgress/create"
            | "client/registerCapability"
            | "client/unregisterCapability"
            | "window/showMessageRequest" => self.client.respond(id, Value::Null),
            _ => self.client.refuse(id, -32601, "not supported"),
        }
        None
    }

    /// Takes a notification other than diagnostics.
    pub fn notified(&mut self, method: &str, params: &Value) -> Option<Event> {
        match method {
            "$/progress" => {
                let token = match &params["token"] {
                    Value::String(s) => s.clone(),
                    t => t.to_string(),
                };
                let v = &params["value"];
                match v["kind"].as_str() {
                    Some("end") => {
                        self.progress.remove(&token);
                    }
                    Some(kind) => {
                        let title = match kind {
                            "begin" => v["title"].as_str().map(str::to_string),
                            _ => self.progress.get(&token).map(|(t, _)| t.clone()),
                        }
                        .unwrap_or_default();
                        let mut text = title.clone();
                        if let Some(m) = v["message"].as_str() {
                            text = format!("{text} {m}");
                        }
                        if let Some(p) = v["percentage"].as_u64() {
                            text = format!("{text} {p}%");
                        }
                        self.progress
                            .insert(token, (title, text.trim().to_string()));
                    }
                    None => {}
                }
                None
            }
            "window/showMessage" if params["type"].as_u64() == Some(1) => {
                let m = params["message"].as_str().unwrap_or_default();
                Some(Event::Notice(format!("{}: {m}", self.name)))
            }
            _ => None,
        }
    }

    /// Takes the answer to request `id`.
    pub fn answered(&mut self, id: i64, msg: &Value) -> Option<Event> {
        let ask = self.pending.remove(&id)?;
        if let Some(e) = msg.get("error") {
            let m = e["message"].as_str().unwrap_or("failed");
            return match ask {
                Ask::Init => Some(Event::Notice(format!("{}: {m}", self.name))),
                // A request the server dropped for a newer edit isn't news.
                _ if e["code"].as_i64() == Some(-32801) || e["code"].as_i64() == Some(-32800) => {
                    None
                }
                _ => Some(Event::Notice(format!("{}: {m}", self.name))),
            };
        }
        let result = &msg["result"];
        match ask {
            Ask::Init => {
                self.initialized(result);
                None
            }
            Ask::Hover(ticket) => Some(Event::Hover {
                ticket,
                text: parse::hover(result),
            }),
            Ask::Goto(ticket, kind) => Some(Event::Goto {
                ticket,
                kind,
                found: parse::locations(result),
                enc: self.enc,
            }),
            Ask::Completion(ticket) => {
                let (items, incomplete) = parse::completion(result);
                Some(Event::Completion {
                    ticket,
                    items,
                    incomplete,
                    enc: self.enc,
                })
            }
            Ask::Actions(ticket) => Some(Event::Actions {
                ticket,
                actions: parse::actions(result),
                enc: self.enc,
            }),
            Ask::Resolve(ticket) => {
                let action = parse::actions(&Value::Array(vec![result.clone()])).pop();
                Some(Event::Resolved {
                    ticket,
                    action,
                    enc: self.enc,
                })
            }
            Ask::ResolveItem(ticket) => Some(Event::ItemResolved {
                ticket,
                item: parse::item(result),
            }),
            Ask::Signatures(ticket) => Some(Event::Signatures {
                ticket,
                found: signature::parse(result, self.enc),
            }),
            Ask::Rename(ticket) => Some(Event::Edits {
                ticket,
                edits: parse::workspace_edit(result),
                enc: self.enc,
            }),
            Ask::Format(ticket, path) => Some(Event::Edits {
                ticket,
                edits: vec![FileEdit {
                    path,
                    edits: parse::text_edits(result),
                }],
                enc: self.enc,
            }),
            Ask::Symbols(ticket, path) => Some(Event::Symbols {
                ticket,
                found: symbols::parse(result, path.as_deref()),
                enc: self.enc,
            }),
            Ask::Execute => None,
        }
    }

    /// Finishes the handshake and sends what waited for it.
    fn initialized(&mut self, result: &Value) {
        let caps = &result["capabilities"];
        if let Some(e) = caps["positionEncoding"].as_str() {
            self.enc = Encoding::from_name(e);
        }
        if let Some(name) = result["serverInfo"]["name"].as_str() {
            self.name = name.to_string();
        }
        self.triggers = chars(&caps["completionProvider"]["triggerCharacters"]);
        self.resolves = caps["completionProvider"]["resolveProvider"].as_bool() == Some(true);
        let sig = &caps["signatureHelpProvider"];
        if sig.is_object() {
            self.sig_triggers = Some(chars(&sig["triggerCharacters"]));
            self.sig_retriggers = chars(&sig["retriggerCharacters"]);
        }
        self.ready = true;
        self.client.notify("initialized", json!({}));
        for (method, params) in std::mem::take(&mut self.waiting) {
            self.client.notify(&method, params);
        }
    }
}

/// The first chars of a list of strings.
fn chars(v: &Value) -> Vec<char> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|c| c.as_str()?.chars().next())
                .collect()
        })
        .unwrap_or_default()
}

fn folders(root: &Path) -> Value {
    let name = root.file_name().map(|n| n.to_string_lossy().to_string());
    json!([{"uri": uri::from_path(root), "name": name.unwrap_or_default()}])
}

fn initialize(lang: &Lang, root: &Path) -> Value {
    let goto = json!({"linkSupport": true});
    let mut params = json!({
        "processId": std::process::id(),
        "clientInfo": {"name": "lgtm"},
        "rootUri": uri::from_path(root),
        "rootPath": root.to_string_lossy(),
        "workspaceFolders": folders(root),
        "capabilities": {
            "general": {"positionEncodings": ["utf-8", "utf-16"]},
            "window": {"workDoneProgress": true},
            "workspace": {
                "configuration": true,
                "workspaceFolders": true,
                "applyEdit": true,
                "workspaceEdit": {"documentChanges": true},
                "didChangeWatchedFiles": {"dynamicRegistration": true},
            },
            "textDocument": {
                "synchronization": {"didSave": true},
                "publishDiagnostics": {"versionSupport": false},
                "hover": {"contentFormat": ["markdown", "plaintext"]},
                "completion": {
                    "contextSupport": true,
                    "completionItem": {
                        "snippetSupport": false,
                        "documentationFormat": ["markdown", "plaintext"],
                        "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]},
                    },
                },
                "signatureHelp": {
                    "signatureInformation": {
                        "documentationFormat": ["markdown", "plaintext"],
                        "parameterInformation": {"labelOffsetSupport": true},
                        "activeParameterSupport": true,
                    },
                },
                "definition": goto,
                "typeDefinition": goto,
                "implementation": goto,
                "references": {},
                "rename": {},
                "formatting": {},
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                "codeAction": {
                    "codeActionLiteralSupport": {"codeActionKind": {"valueSet": [
                        "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
                        "refactor.rewrite", "source", "source.organizeImports",
                    ]}},
                    "isPreferredSupport": true,
                    "dataSupport": true,
                    "resolveSupport": {"properties": ["edit"]},
                },
            },
        },
    });
    if let Some(o) = &lang.options {
        params["initializationOptions"] = o.clone();
    }
    params
}
