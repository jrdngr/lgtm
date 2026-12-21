//! `lgterm <command>`: drives the running app from one of its terminals.

use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::ipc::{self, Place, Reply, Request};

mod flags;
use flags::Flags;

const USAGE: &str = "\
usage:
  lgterm ls [--json] [--tree]
  lgterm ps [T]
  lgterm split [--right|--down] [OPEN...]
  lgterm tab [OPEN...]
  lgterm space [--right|--down] [OPEN...]
  lgterm layout [OPEN...]
    OPEN: [--from T] [--cwd DIR] [--focus] [--name NAME]
          [--agent claude|codex|pi [--prompt-file FILE]] [-- CMD... | -- AGENT ARGS...]
  lgterm send T [--re ID] [--wait | --timeout SECONDS] MESSAGE...|-
  lgterm ask [--after ID] [FILE|-]
  lgterm ask --cancel ID
  lgterm questions
  lgterm status [TEXT...]
  lgterm type T TEXT... [--enter]
  lgterm wait T [SECONDS]
  lgterm read T [--lines N]
  lgterm focus T
  lgterm close T
  lgterm respawn T [--prompt-file FILE]
  lgterm guide
  lgterm hook [JSON]";

const COMMANDS: &[&str] = &[
    "ls",
    "ps",
    "split",
    "tab",
    "space",
    "layout",
    "send",
    "ask",
    "questions",
    "status",
    "type",
    "wait",
    "read",
    "focus",
    "close",
    "respawn",
    "guide",
    "hook",
    "help",
    "--help",
    "-h",
];

/// Whether these arguments launch the app: none, outside an lgterm terminal. Anything else is
/// a command, so a mistyped one fails instead of opening another app.
pub fn launches(args: &[String]) -> bool {
    args.is_empty() && std::env::var_os(lgterm_proto::SOCKET_ENV).is_none()
}

/// Runs a command and returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let Some(first) = args.first() else {
        eprintln!("lgterm: already running; this is one of its terminals\n{USAGE}");
        return 2;
    };
    if !COMMANDS.contains(&first.as_str()) {
        eprintln!("lgterm: unknown command {first}\n{USAGE}");
        return 2;
    }
    if args[0] == "guide" {
        print!("{}", crate::guide::GUIDE);
        return 0;
    }
    let hook = args[0] == "hook";
    match parse(args) {
        Ok(None) => {
            println!("{USAGE}");
            0
        }
        Ok(Some((request, timeout))) => send(&request, timeout, hook),
        Err(_) if hook => 0,
        Err(e) => {
            eprintln!("lgterm: {e}\n{USAGE}");
            2
        }
    }
}

fn send(request: &Request, timeout: Option<Duration>, quiet: bool) -> i32 {
    let Some(socket) = std::env::var_os(lgterm_proto::SOCKET_ENV) else {
        if quiet {
            return 0;
        }
        eprintln!("lgterm: not inside an lgterm terminal");
        return 1;
    };
    match ipc::call(&PathBuf::from(socket), request, timeout) {
        Ok(Reply::Ok(out)) => {
            if !out.is_empty() {
                println!("{out}");
            }
            0
        }
        Ok(Reply::Err(_)) if quiet => 0,
        Ok(Reply::Err(e)) => {
            eprintln!("lgterm: {e}");
            1
        }
        Err(_) if quiet => 0,
        Err(e) => {
            let timed_out = e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                )
            });
            if timed_out {
                eprintln!("lgterm: timed out");
                return 124;
            }
            eprintln!("lgterm: {e:#}");
            1
        }
    }
}

fn this_term() -> Option<String> {
    std::env::var(lgterm_proto::TERMINAL_ENV)
        .ok()
        .filter(|t| !t.is_empty())
}

type Parsed = Option<(Request, Option<Duration>)>;

fn parse(args: &[String]) -> Result<Parsed, String> {
    let cmd = args[0].as_str();
    let (flags, rest) = match args[1..].iter().position(|a| a == "--") {
        Some(i) => (&args[1..i + 1], args[i + 2..].to_vec()),
        None => (&args[1..], vec![]),
    };
    let mut f = Flags::new(flags);
    let request = match cmd {
        "help" | "--help" | "-h" => return Ok(None),
        "ls" => Request::Ls {
            json: f.switch("--json"),
            tree: f.switch("--tree"),
        },
        "ps" => Request::Ps {
            term: (!f.args.is_empty())
                .then(|| f.positional("terminal"))
                .transpose()?,
        },
        "split" | "tab" | "space" | "layout" => {
            let down = f.switch("--down");
            let right = f.switch("--right");
            if down && right {
                return Err("pick one of --right and --down".into());
            }
            let place = match (cmd, down) {
                ("split", false) => Place::Right,
                ("split", true) => Place::Down,
                ("space", false) => Place::SpaceRight,
                ("space", true) => Place::SpaceDown,
                ("tab", _) => Place::Tab,
                _ => Place::Layout,
            };
            let agent = f.value("--agent")?;
            let prompt = prompt_file(&mut f)?;
            if prompt.is_some() && agent.is_none() {
                return Err("--prompt-file needs --agent".into());
            }
            Request::Open {
                from: f.value("--from")?.or_else(this_term),
                place,
                cwd: f.value("--cwd")?.map(absolute),
                focus: f.switch("--focus"),
                argv: rest,
                by: this_term(),
                agent,
                name: f.value("--name")?,
                prompt,
            }
        }
        "send" => {
            let re = f.value("--re")?.map(|id| message_id(&id)).transpose()?;
            let timeout = timeout(&mut f)?;
            let wait = f.switch("--wait") || timeout.is_some();
            let to = f.positional("terminal")?;
            let text = match f.text("message", &rest)? {
                dash if dash == "-" => {
                    let mut s = String::new();
                    std::io::stdin()
                        .read_to_string(&mut s)
                        .map_err(|e| format!("reading the message: {e}"))?;
                    if s.trim().is_empty() {
                        return Err("missing message".into());
                    }
                    s
                }
                text => text,
            };
            let request = Request::Send {
                from: this_term(),
                to,
                text,
                re,
                wait,
            };
            f.done()?;
            let limit = match wait {
                true => timeout.unwrap_or(AGENT_WAIT),
                false => DEFAULT_WAIT,
            };
            return Ok(Some((request, Some(limit))));
        }
        "ask" => {
            let term = this_term().ok_or("not inside an lgterm terminal")?;
            if let Some(id) = f.value("--cancel")? {
                f.done()?;
                let id = message_id(&id)?;
                return Ok(Some((Request::Unask { term, id }, Some(DEFAULT_WAIT))));
            }
            let after = f.value("--after")?.map(|id| message_id(&id)).transpose()?;
            let text = match f.args.first().cloned() {
                Some(path) if path != "-" => {
                    f.args.remove(0);
                    std::fs::read_to_string(&path).map_err(|e| format!("reading {path}: {e}"))?
                }
                dash => {
                    if dash.is_some() {
                        f.args.remove(0);
                    }
                    let mut s = String::new();
                    std::io::stdin()
                        .read_to_string(&mut s)
                        .map_err(|e| format!("reading the question: {e}"))?;
                    s
                }
            };
            if text.trim().is_empty() {
                return Err("the question is empty".into());
            }
            Request::Ask {
                term,
                text,
                after,
                issue: None,
            }
        }
        "questions" => Request::Questions {
            term: this_term().ok_or("not inside an lgterm terminal")?,
        },
        "status" => Request::Status {
            term: this_term().ok_or("not inside an lgterm terminal")?,
            text: std::mem::take(&mut f.args).join(" "),
        },
        "type" => {
            let enter = f.switch("--enter");
            let to = f.positional("terminal")?;
            Request::Type {
                to,
                text: f.text("text", &rest)?,
                enter,
            }
        }
        "wait" => {
            let term = f.positional("terminal")?;
            let limit = match f.args.is_empty() {
                true => AGENT_WAIT,
                false => seconds(&f.positional("seconds")?)?,
            };
            f.done()?;
            return Ok(Some((Request::Wait { term }, Some(limit))));
        }
        "read" => {
            let lines = f
                .value("--lines")?
                .map(|n| n.parse().map_err(|_| format!("bad line count: {n}")))
                .transpose()?;
            Request::Read {
                term: f.positional("terminal")?,
                lines,
            }
        }
        "focus" => Request::Focus {
            term: f.positional("terminal")?,
        },
        "close" => Request::Close {
            term: f.positional("terminal")?,
            by: this_term(),
        },
        "respawn" => Request::Respawn {
            prompt: prompt_file(&mut f)?,
            term: f.positional("terminal")?,
            by: this_term(),
        },
        "hook" => {
            let raw = match f.args.first() {
                Some(arg) => arg.clone(),
                None => {
                    let mut s = String::new();
                    let _ = std::io::stdin().read_to_string(&mut s);
                    s
                }
            };
            f.args.clear();
            let event: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
            Request::Hook {
                term: this_term().ok_or("not inside an lgterm terminal")?,
                event,
                pid: Some(std::process::id()),
            }
        }
        _ => return Err(format!("unknown command: {cmd}")),
    };
    f.done()?;
    Ok(Some((request, Some(DEFAULT_WAIT))))
}

/// A message or question number, like `57` or `#57`.
fn message_id(id: &str) -> Result<u64, String> {
    id.trim_start_matches('#')
        .parse()
        .map_err(|_| format!("bad message id: {id}"))
}

/// How long a command waits for the app's answer, unless it asks to wait longer.
const DEFAULT_WAIT: Duration = Duration::from_secs(10);

/// How long a command waits for an agent, unless told how long.
const AGENT_WAIT: Duration = Duration::from_secs(600);

/// `--timeout SECONDS`, if given.
fn timeout(f: &mut Flags) -> Result<Option<Duration>, String> {
    f.value("--timeout")?.map(|t| seconds(&t)).transpose()
}

fn seconds(t: &str) -> Result<Duration, String> {
    t.parse::<f64>()
        .ok()
        .and_then(|s| Duration::try_from_secs_f64(s).ok())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| format!("bad timeout: {t}"))
}

/// The text of `--prompt-file FILE`, if given.
fn prompt_file(f: &mut Flags) -> Result<Option<String>, String> {
    let Some(path) = f.value("--prompt-file")? else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("reading {path}: {e}"))?;
    if text.trim().is_empty() {
        return Err(format!("{path} is empty"));
    }
    Ok(Some(text))
}

fn absolute(path: String) -> PathBuf {
    let p = PathBuf::from(path);
    match std::env::current_dir() {
        Ok(dir) if p.is_relative() => dir.join(p),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Request {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse(&args).unwrap().unwrap().0
    }

    #[test]
    fn splits_take_a_side_and_a_command() {
        let Request::Open {
            place, argv, focus, ..
        } = p(&["split", "--down", "--focus", "--", "cargo", "test", "--all"])
        else {
            panic!("not an open")
        };
        assert_eq!(place, Place::Down);
        assert!(focus);
        assert_eq!(argv, ["cargo", "test", "--all"]);
    }

    #[test]
    fn agents_start_with_a_name_and_a_prompt() {
        let Request::Open {
            agent, name, argv, ..
        } = p(&[
            "tab",
            "--agent",
            "claude",
            "--name",
            "api lead",
            "--",
            "Build the API",
        ])
        else {
            panic!("not an open")
        };
        assert_eq!(agent.as_deref(), Some("claude"));
        assert_eq!(name.as_deref(), Some("api lead"));
        assert_eq!(argv, ["Build the API"]);
    }

    #[test]
    fn messages_join_their_words() {
        let Request::Send { to, text, .. } = p(&["send", "t3", "tests", "pass"]) else {
            panic!("not a send")
        };
        assert_eq!((to.as_str(), text.as_str()), ("t3", "tests pass"));
        let Request::Type { enter, text, .. } = p(&["type", "--enter", "t3", "ls"]) else {
            panic!("not a type")
        };
        assert!(enter);
        assert_eq!(text, "ls");
    }

    #[test]
    fn text_after_a_double_dash_is_kept() {
        let Request::Send { text, .. } = p(&["send", "t2", "a", "--", "--b"]) else {
            panic!("not a send")
        };
        assert_eq!(text, "a --b");
        let Request::Type { text, enter, .. } = p(&["type", "t3", "--enter", "--", "--enter"])
        else {
            panic!("not a type")
        };
        assert!(enter);
        assert_eq!(text, "--enter");
        let Request::Type { text, .. } = p(&["type", "t3", "--", "-x"]) else {
            panic!("not a type")
        };
        assert_eq!(text, "-x");
    }

    #[test]
    fn bad_arguments_are_errors() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse(&args(&["split", "--right", "--down"])).is_err());
        assert!(parse(&args(&["read", "t1", "--lines"])).is_err());
        assert!(parse(&args(&["focus", "t1", "t2"])).is_err());
        assert!(parse(&args(&["send", "t1"])).is_err());
        for t in ["-1", "nan", "0", "1e-12", "inf"] {
            assert!(parse(&args(&["wait", "t1", t])).is_err());
        }
    }

    #[test]
    fn sends_can_answer_a_message_and_wait_for_it_to_go_in() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (request, limit) = parse(&args(&["send", "t2", "--re", "#41", "yes"]))
            .unwrap()
            .unwrap();
        let Request::Send { re, wait, text, .. } = request else {
            panic!("not a send")
        };
        assert_eq!((re, wait, text.as_str()), (Some(41), false, "yes"));
        assert_eq!(limit, Some(DEFAULT_WAIT));

        let (request, limit) = parse(&args(&["send", "--wait", "t2", "hi"]))
            .unwrap()
            .unwrap();
        assert!(matches!(request, Request::Send { wait: true, .. }));
        assert_eq!(limit, Some(AGENT_WAIT));
        let (request, limit) = parse(&args(&["send", "t2", "--timeout", "5", "hi"]))
            .unwrap()
            .unwrap();
        assert!(matches!(request, Request::Send { wait: true, .. }));
        assert_eq!(limit, Some(Duration::from_secs(5)));
        assert!(parse(&args(&["send", "t2", "--re", "x", "hi"])).is_err());
    }

    #[test]
    fn briefs_from_files_go_with_an_agent() {
        let path = std::env::temp_dir().join(format!("lgterm-brief-{}", std::process::id()));
        std::fs::write(&path, "Line one.\nLine 'two'.\n").unwrap();
        let file = path.to_str().unwrap();
        let Request::Open { prompt, .. } = p(&["tab", "--agent", "claude", "--prompt-file", file])
        else {
            panic!("not an open")
        };
        assert_eq!(prompt.as_deref(), Some("Line one.\nLine 'two'.\n"));
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse(&args(&["tab", "--prompt-file", file])).is_err());
        let Request::Respawn { prompt, term, .. } = p(&["respawn", "t4", "--prompt-file", file])
        else {
            panic!("not a respawn")
        };
        assert_eq!(term, "t4");
        assert!(prompt.is_some());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn wait_always_has_a_limit() {
        let limit = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            parse(&args).unwrap().unwrap().1
        };
        assert_eq!(limit(&["wait", "t2"]), Some(AGENT_WAIT));
        assert_eq!(limit(&["wait", "t2", "50"]), Some(Duration::from_secs(50)));
    }
}
