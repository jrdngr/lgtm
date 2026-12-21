//! What lgterm and the programs in its terminals say to each other: the variables each
//! terminal gets, and the control socket's requests and replies, one JSON line each way per
//! connection.

pub mod qq;

use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The app's control socket.
pub const SOCKET_ENV: &str = "LGTERM_SOCKET";
/// The terminal a program runs in, as `t5`.
pub const TERMINAL_ENV: &str = "LGTERM_TERMINAL_ID";
/// The `lgterm` binary.
pub const BIN_ENV: &str = "LGTERM_BIN";

/// A terminal, written `t5`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TermId(pub u64);

impl TermId {
    /// `t5` or `5`.
    pub fn parse(s: &str) -> Option<TermId> {
        s.strip_prefix('t').unwrap_or(s).parse().ok().map(TermId)
    }
}

impl fmt::Display for TermId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "t{}", self.0)
    }
}

/// Where a new terminal goes, relative to the one it's opened from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Tab,
    Right,
    Down,
    SpaceRight,
    SpaceDown,
    Layout,
}

/// A question kept in an issue's file, which holds its answer too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueQuestion {
    /// The issues folder.
    pub folder: PathBuf,
    pub issue: u32,
    /// Its id in the issue, like `Q3`.
    pub qid: String,
    /// The question of the same issue it's held for.
    #[serde(default)]
    pub after: Option<String>,
}

/// Terminals travel as the text the user typed, so the app can say which one doesn't exist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    /// A hook payload from an agent in `term`.
    Hook {
        term: String,
        event: Value,
        /// The process that sent it, to tell which agent in the terminal it speaks for.
        #[serde(default)]
        pid: Option<u32>,
    },
    Ls {
        json: bool,
        /// Terminals under the ones that opened them.
        #[serde(default)]
        tree: bool,
    },
    Open {
        from: Option<String>,
        place: Place,
        cwd: Option<PathBuf>,
        argv: Vec<String>,
        focus: bool,
        /// The terminal asking, which becomes the new one's opener.
        #[serde(default)]
        by: Option<String>,
        /// An agent to start, like `claude`, with `argv` as its arguments.
        #[serde(default)]
        agent: Option<String>,
        /// The tab's name.
        #[serde(default)]
        name: Option<String>,
        /// The agent's first message, read from a file, after its other arguments.
        #[serde(default)]
        prompt: Option<String>,
    },
    /// A message for the agent in `to`, queued until it's ready.
    Send {
        from: Option<String>,
        to: String,
        text: String,
        /// The message this one answers.
        #[serde(default)]
        re: Option<u64>,
        /// Reply once the message goes in rather than when it's queued.
        #[serde(default)]
        wait: bool,
    },
    /// A question for the user from the agent in `term`, in the qq shape, held until question
    /// `after` is answered if given. Replies with its number.
    Ask {
        term: String,
        text: String,
        #[serde(default)]
        after: Option<u64>,
        /// Where the question is kept, when an issue holds it.
        #[serde(default)]
        issue: Option<IssueQuestion>,
    },
    /// Withdraws question `id`, which the agent in `term` asked.
    Unask {
        term: String,
        id: u64,
    },
    /// The questions the agent in `term` has open.
    Questions {
        term: String,
    },
    /// Sets, or with empty text clears, the status line of the agent in `term`.
    Status {
        term: String,
        text: String,
    },
    /// CPU and memory per terminal, or for `term` its heaviest processes.
    Ps {
        term: Option<String>,
    },
    /// Restarts `term` in place as it was opened, with `prompt` for a new first message.
    /// Asked from terminal `by`, `term` has to be one `by` opened, as for `Close`.
    Respawn {
        term: String,
        #[serde(default)]
        by: Option<String>,
        #[serde(default)]
        prompt: Option<String>,
    },
    /// Raw input for `to`.
    Type {
        to: String,
        text: String,
        enter: bool,
    },
    /// Replies once the agent in `term` is done, blocked or gone.
    Wait {
        term: String,
    },
    Read {
        term: String,
        lines: Option<usize>,
    },
    Focus {
        term: String,
    },
    /// The other agents in `term`'s space, as a JSON list of `{id, label}`.
    Agents {
        term: String,
    },
    /// Pastes `text` into `to` as the terminal's paste would, without pressing Enter.
    Paste {
        to: String,
        text: String,
        focus: bool,
    },
    /// Closes `term`. Asked from terminal `by`, `term` has to be `by` or one `by` opened,
    /// directly or through the terminals it opened.
    Close {
        term: String,
        #[serde(default)]
        by: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(String),
    Err(String),
}

/// The terminal and socket of the lgterm this process runs in.
pub fn here() -> Option<(TermId, PathBuf)> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let term = TermId::parse(var(TERMINAL_ENV)?.to_str()?)?;
    Some((term, PathBuf::from(var(SOCKET_ENV)?)))
}

/// A file and line for the `lgtm` in a terminal to show, sent to its [`editor_socket`] as one
/// JSON line, answered with a [`Reply`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenFile {
    pub path: PathBuf,
    pub line: u32,
}

/// Where the `lgtm` in terminal `term` takes files to open, beside the app's `socket`.
pub fn editor_socket(socket: &Path, term: TermId) -> PathBuf {
    let stem = socket.file_stem().unwrap_or_default().to_string_lossy();
    socket.with_file_name(format!("{stem}-{term}-lgtm.sock"))
}

/// Sends a request to the app at `path` and waits up to `timeout` for the reply.
pub fn call(path: &Path, request: &impl Serialize, timeout: Option<Duration>) -> Result<Reply> {
    let mut stream = UnixStream::connect(path).context("lgterm isn't running")?;
    stream.set_read_timeout(timeout)?;
    let mut out = serde_json::to_vec(request)?;
    out.push(b'\n');
    stream.write_all(&out)?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_parse_with_or_without_the_t() {
        assert_eq!(TermId::parse("t12"), Some(TermId(12)));
        assert_eq!(TermId::parse("7"), Some(TermId(7)));
        assert_eq!(TermId::parse("x"), None);
        assert_eq!(TermId(3).to_string(), "t3");
    }

    #[test]
    fn editor_sockets_sit_beside_the_app_socket() {
        let at = editor_socket(Path::new("/tmp/lgterm-42.sock"), TermId(7));
        assert_eq!(at, Path::new("/tmp/lgterm-42-t7-lgtm.sock"));
    }

    #[test]
    fn requests_are_tagged_by_command() {
        let hook = Request::Hook {
            term: "t1".into(),
            event: serde_json::json!({"hook_event_name": "Stop"}),
            pid: Some(7),
        };
        let json = serde_json::to_value(&hook).unwrap();
        assert_eq!(json["cmd"], "hook");
        assert_eq!(serde_json::from_value::<Request>(json).unwrap(), hook);
    }
}
