//! Registers this binary's `lgtm agent hook` in Claude Code's user settings, asking first on start,
//! and removes the MCP server lgtm used to register. A cargo build never registers, so trying
//! one out leaves the installed command in place.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use serde_json::{Value, json};

/// The hook events lgtm listens to.
const EVENTS: [&str; 11] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
    "SubagentStart",
    "SubagentStop",
];

/// Offers to register this binary when it isn't yet, before the TUI starts.
pub fn on_start() {
    let Some(exe) = exe() else {
        return;
    };
    let mcp = claude_json()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|c| old_mcp_in(&c));
    if mcp {
        std::thread::spawn(unregister_mcp);
    }
    let declined = declined();
    if !std::io::stdin().is_terminal()
        || !std::io::stdout().is_terminal()
        || declined.as_ref().is_some_and(|d| d.exists())
    {
        return;
    }
    let Some(path) = settings_json().map(real) else {
        return;
    };
    // A file lgtm can't read or make sense of is the user's to fix.
    let Ok(config) = read(&path) else {
        return;
    };
    if hooks_in(&config, &exe) || with_hooks(&config, &exe).is_err() {
        return;
    }
    print!("Add lgtm's hooks to {}? [y/n] ", path.display());
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => {
            if let Err(e) = write_hooks(&path, &exe) {
                eprintln!("lgtm: {e:#}");
            }
        }
        "n" | "no" => {
            if let Some(d) = declined {
                let _ = d.parent().map(std::fs::create_dir_all);
                let _ = std::fs::write(d, "");
            }
        }
        _ => {}
    }
}

/// `lgtm hooks`: adds the hooks, though the user said no before.
pub fn run() -> i32 {
    let Some(exe) = exe() else {
        eprintln!("lgtm: a cargo build doesn't add hooks");
        return 1;
    };
    let Some(path) = settings_json().map(real) else {
        eprintln!("lgtm: there's no home folder for Claude Code's settings");
        return 1;
    };
    if let Err(e) = write_hooks(&path, &exe) {
        eprintln!("lgtm: {e:#}");
        return 1;
    }
    if let Some(d) = declined() {
        let _ = std::fs::remove_file(d);
    }
    println!("{}", path.display());
    0
}

/// The file whose being there says the user doesn't want the hooks.
fn declined() -> Option<PathBuf> {
    Some(lgtm_core::paths::data_dir()?.join("no-hooks"))
}

/// The file `path` is, through symlinks, so writing it by renaming leaves the links be.
fn real(path: PathBuf) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    match std::fs::read_link(&path) {
        Ok(to) => path.parent().map_or(to.clone(), |dir| dir.join(&to)),
        Err(_) => path,
    }
}

/// The text at `path`, empty when there's no file yet.
fn read(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        read => read,
    }
}

/// This binary, unless it's a cargo build's.
fn exe() -> Option<String> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let exe = exe.to_str()?.to_string();
    (!dev_build(&exe)).then_some(exe)
}

fn dev_build(command: &str) -> bool {
    command.contains("/target/debug/") || command.contains("/target/release/")
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)
}

/// Claude Code's user config, which holds user-scope MCP servers.
fn claude_json() -> Option<PathBuf> {
    match config_dir() {
        Some(dir) => Some(dir.join(".claude.json")),
        None => std::env::home_dir().map(|h| h.join(".claude.json")),
    }
}

/// Claude Code's user settings, which hold user hooks.
fn settings_json() -> Option<PathBuf> {
    match config_dir() {
        Some(dir) => Some(dir.join("settings.json")),
        None => std::env::home_dir().map(|h| h.join(".claude/settings.json")),
    }
}

/// Whether a `.claude.json` registers some lgtm binary's `mcp` as the `lgtm` server.
fn old_mcp_in(config: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(config) else {
        return false;
    };
    let server = &v["mcpServers"]["lgtm"];
    let lgtm = server["command"]
        .as_str()
        .is_some_and(|c| c.ends_with("/lgtm") || c.ends_with("/lgtm-app"));
    lgtm && server["args"] == json!(["mcp"])
}

/// Removes the `lgtm` MCP server through the `claude` command.
fn unregister_mcp() -> anyhow::Result<()> {
    let out = Command::new("claude")
        .args(["mcp", "remove", "-s", "user", "lgtm"])
        .stdin(std::process::Stdio::null())
        .output()
        .context("couldn't run Claude Code")?;
    anyhow::ensure!(out.status.success(), "`claude mcp remove` failed");
    Ok(())
}

/// The hook command for this binary.
fn hook_command(exe: &str) -> String {
    format!("'{}' agent hook", exe.replace('\'', "'\\''"))
}

/// Whether a hook command runs some lgtm binary's hook, by its name now or before.
fn is_lgtm_hook(command: &str) -> bool {
    ["/lgtm' agent hook", "/lgtm' hook", "/lgtm-app' hook"]
        .iter()
        .any(|end| command.ends_with(end))
}

/// Whether settings JSON has this binary's hook on every event lgtm listens to.
fn hooks_in(config: &str, exe: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(config) else {
        return false;
    };
    let command = hook_command(exe);
    EVENTS.iter().all(|event| {
        v["hooks"][event].as_array().is_some_and(|groups| {
            groups.iter().any(|g| {
                g["hooks"]
                    .as_array()
                    .is_some_and(|hs| hs.iter().any(|h| h["command"] == command.as_str()))
            })
        })
    })
}

/// Settings JSON with this binary's hook on every event lgtm listens to, replacing any other
/// lgtm binary's and keeping everything else.
fn with_hooks(config: &str, exe: &str) -> anyhow::Result<String> {
    let mut v: Value = if config.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(config).context("Claude Code's settings.json isn't valid JSON")?
    };
    let root = v
        .as_object_mut()
        .context("Claude Code's settings.json isn't an object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks
        .as_object_mut()
        .context("`hooks` in settings.json isn't an object")?;
    for event in EVENTS {
        let groups = hooks.entry(event).or_insert_with(|| json!([]));
        let groups = groups
            .as_array_mut()
            .with_context(|| format!("`hooks.{event}` in settings.json isn't a list"))?;
        for g in groups.iter_mut() {
            if let Some(hs) = g["hooks"].as_array_mut() {
                hs.retain(|h| !h["command"].as_str().is_some_and(is_lgtm_hook));
            }
        }
        groups.retain(|g| g["hooks"].as_array().is_none_or(|hs| !hs.is_empty()));
        groups.push(json!({
            "hooks": [{ "type": "command", "command": hook_command(exe), "timeout": 5 }]
        }));
    }
    Ok(serde_json::to_string_pretty(&v)? + "\n")
}

/// Adds this binary's hooks to the settings at `path`.
fn write_hooks(path: &Path, exe: &str) -> anyhow::Result<()> {
    let config = read(path).context("couldn't read Claude Code's settings.json")?;
    let updated = with_hooks(&config, exe)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.lgtm-tmp");
    std::fs::write(&tmp, updated)?;
    std::fs::rename(&tmp, path).context("couldn't save Claude Code's settings.json")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_old_mcp_registration_of_any_lgtm_build() {
        let config = |cmd: &str, args: &str| {
            format!(
                r#"{{"mcpServers":{{"lgtm":{{"type":"stdio","command":"{cmd}","args":{args}}}}}}}"#
            )
        };
        assert!(old_mcp_in(&config("/a/lgtm", r#"["mcp"]"#)));
        assert!(old_mcp_in(&config("/old/lgtm-app", r#"["mcp"]"#)));
        assert!(!old_mcp_in(&config("/a/other", r#"["mcp"]"#)));
        assert!(!old_mcp_in(&config("/a/lgtm", r#"["hook"]"#)));
        assert!(!old_mcp_in("{}"));
        assert!(!old_mcp_in(""));
    }

    #[test]
    fn adds_hooks_replacing_other_lgtm_builds_and_keeping_the_users() {
        let mine = r#"{"type":"command","command":"say hi"}"#;
        let config = format!(
            r#"{{"model":"opus","hooks":{{"Stop":[{{"hooks":[{mine},{{"type":"command","command":"'/old/lgtm-app' hook"}}]}}],
            "Notification":[{{"hooks":[{{"type":"command","command":"'/old/lgtm' hook"}}]}}],
            "SessionEnd":[{{"hooks":[{{"type":"command","command":"'/old/lgtm' agent hook"}}]}}]}}}}"#
        );
        assert!(!hooks_in(&config, "/a/lgtm"));
        let out = with_hooks(&config, "/a/lgtm").unwrap();
        assert!(hooks_in(&out, "/a/lgtm"));
        assert!(!out.contains("/old/lgtm"));
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "say hi");
        assert_eq!(v["hooks"]["Notification"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["SessionEnd"].as_array().unwrap().len(), 1);
        assert_eq!(with_hooks(&out, "/a/lgtm").unwrap(), out);
        assert!(with_hooks("[1]", "/a/lgtm").is_err());
    }

    #[test]
    fn writes_hooks_into_a_settings_file_that_doesnt_exist_yet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude/settings.json");
        write_hooks(&path, "/a/lgtm").unwrap();
        assert!(hooks_in(
            &std::fs::read_to_string(&path).unwrap(),
            "/a/lgtm"
        ));
    }

    #[test]
    fn a_symlinked_settings_file_stays_a_link_and_the_file_it_points_to_gets_the_hooks() {
        let dir = tempfile::tempdir().unwrap();
        let (dotfile, link) = (
            dir.path().join("dot.json"),
            dir.path().join("settings.json"),
        );
        std::fs::write(&dotfile, "{\"model\":\"opus\"}").unwrap();
        std::os::unix::fs::symlink("dot.json", &link).unwrap();
        write_hooks(&real(link.clone()), "/a/lgtm").unwrap();
        assert!(link.is_symlink());
        let text = std::fs::read_to_string(&dotfile).unwrap();
        assert!(hooks_in(&text, "/a/lgtm") && text.contains("opus"));
    }
}
