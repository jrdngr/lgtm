//! One running server: its process, and threads that write to it and read from it.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::rpc;

/// What a server's threads report, with the server's number.
pub enum Incoming {
    Message(Value),
    /// Its output closed: it exited or crashed.
    Closed,
}

/// How many of a server's last stderr lines are kept, to say why it stopped.
const STDERR_LINES: usize = 20;

/// How long a closed server's stderr is waited on.
const STDERR_WAIT: Duration = Duration::from_secs(1);

/// What an interactive shell with no terminal says before it runs anything.
const SHELL_NOISE: [&str; 2] = [
    "cannot set terminal process group",
    "no job control in this shell",
];

pub struct Client {
    child: Child,
    out: Sender<Value>,
    next_id: i64,
    /// The server's last lines on stderr.
    pub stderr: Arc<Mutex<VecDeque<String>>>,
}

impl Client {
    /// Starts `argv` in `cwd`, in a session of its own so an interactive shell can't take the
    /// terminal. What it sends comes to `events` as server `n`'s.
    pub fn spawn(
        argv: &[String],
        cwd: &Path,
        n: usize,
        events: Sender<(usize, Incoming)>,
    ) -> std::io::Result<Self> {
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: setsid is async-signal-safe and touches no memory of this process.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let (out, queue) = mpsc::channel::<Value>();
        std::thread::spawn(move || {
            for msg in queue {
                if rpc::write(&mut stdin, &msg).is_err() {
                    break;
                }
            }
        });

        let lines = Arc::new(Mutex::new(VecDeque::new()));
        let kept = lines.clone();
        let (stderr_done, stderr_closed) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut kept = kept.lock().unwrap();
                if kept.len() == STDERR_LINES {
                    kept.pop_front();
                }
                kept.push_back(line);
            }
            let _ = stderr_done.send(());
        });

        // Closed waits a moment for stderr's last lines, which say why. A child the server
        // left running can hold stderr open.
        std::thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            while let Ok(Some(msg)) = rpc::read(&mut input) {
                if events.send((n, Incoming::Message(msg))).is_err() {
                    return;
                }
            }
            let _ = stderr_closed.recv_timeout(STDERR_WAIT);
            let _ = events.send((n, Incoming::Closed));
        });

        Ok(Self {
            child,
            out,
            next_id: 1,
            stderr: lines,
        })
    }

    /// Sends a request, returning its id.
    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        let _ = self
            .out
            .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        let _ = self
            .out
            .send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Answers the server's request `id`.
    pub fn respond(&self, id: Value, result: Value) {
        let _ = self
            .out
            .send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    /// Answers the server's request `id` with an error.
    pub fn refuse(&self, id: Value, code: i64, message: &str) {
        let _ = self
            .out
            .send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    /// Why it stopped, from what it wrote to stderr: the first line that says error, else
    /// the last line.
    pub fn last_error(&self) -> Option<String> {
        let lines = self.stderr.lock().unwrap();
        let said = |l: &&String| !l.trim().is_empty() && !SHELL_NOISE.iter().any(|n| l.contains(n));
        lines
            .iter()
            .filter(said)
            .find(|l| l.to_lowercase().contains("error"))
            .or_else(|| lines.iter().rev().find(said))
            .map(|l| l.trim().to_string())
    }

    /// Stops the server and anything its shell started.
    pub fn kill(&mut self) {
        let pid = self.child.id() as i32;
        // SAFETY: plain syscalls on the process group the child leads.
        unsafe {
            libc::kill(-pid, libc::SIGTERM);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.kill();
    }
}
