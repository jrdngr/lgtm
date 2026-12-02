//! Which server runs for which files, from the defaults and `~/.config/lgtm/lsp.toml`:
//!
//! ```toml
//! [python]
//! command = "pylsp"
//!
//! [go]
//! command = "gopls"
//! extensions = ["go"]
//! roots = ["go.mod"]
//! ```
//!
//! Commands run through the user's interactive shell, so aliases and their PATH work. An
//! empty command turns a language off.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

/// A language's server.
#[derive(Clone, Debug, PartialEq)]
pub struct Lang {
    /// The table's name, which is also the language id sent to the server.
    pub name: String,
    /// Shell command lines to try in turn: the first whose program exists runs.
    pub commands: Vec<String>,
    pub extensions: Vec<String>,
    /// Files that mark a project's folder. The server starts in the nearest folder holding
    /// one, or the outermost when `outermost` is set, else the repo's root.
    pub roots: Vec<String>,
    pub outermost: bool,
    /// Sent as `initializationOptions`.
    pub options: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    command: Option<String>,
    extensions: Option<Vec<String>>,
    roots: Option<Vec<String>>,
    options: Option<toml::Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub langs: Vec<Lang>,
}

fn lang(
    name: &str,
    commands: &[&str],
    extensions: &[&str],
    roots: &[&str],
    outermost: bool,
) -> Lang {
    let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    Lang {
        name: name.into(),
        commands: strings(commands),
        extensions: strings(extensions),
        roots: strings(roots),
        outermost,
        options: None,
    }
}

impl Config {
    /// The servers lgtm knows without a config file.
    pub fn defaults() -> Self {
        Self {
            langs: vec![
                lang("rust", &["rust-analyzer"], &["rs"], &["Cargo.toml"], true),
                lang(
                    "python",
                    &[
                        "basedpyright-langserver --stdio",
                        "pyright-langserver --stdio",
                        "pylsp",
                    ],
                    &["py", "pyi"],
                    &[
                        "pyproject.toml",
                        "setup.py",
                        "setup.cfg",
                        "pyrightconfig.json",
                    ],
                    false,
                ),
                lang(
                    "roc",
                    &["roc_language_server", "roc experimental-lsp"],
                    &["roc"],
                    &["main.roc"],
                    false,
                ),
            ],
        }
    }

    /// The defaults with the user's file over them. A file that doesn't read gives the
    /// defaults and why.
    pub fn load() -> (Self, Option<String>) {
        let Some(path) = path() else {
            return (Self::defaults(), None);
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => match Self::parse(&text) {
                Ok(c) => (c, None),
                Err(e) => (Self::defaults(), Some(format!("{}: {e}", path.display()))),
            },
            Err(_) => (Self::defaults(), None),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: BTreeMap<String, Raw> =
            toml::from_str(text).map_err(|e| e.message().to_string())?;
        let mut config = Self::defaults();
        for (name, raw) in raw {
            let at = match config.langs.iter().position(|l| l.name == name) {
                Some(i) => i,
                None => {
                    if raw.extensions.is_none() {
                        return Err(format!("[{name}] needs extensions"));
                    }
                    config.langs.push(lang(&name, &[], &[], &[], false));
                    config.langs.len() - 1
                }
            };
            let l = &mut config.langs[at];
            if let Some(c) = raw.command {
                l.commands = if c.trim().is_empty() { vec![] } else { vec![c] };
            }
            if let Some(e) = raw.extensions {
                l.extensions = e;
            }
            if let Some(r) = raw.roots {
                l.roots = r;
            }
            if let Some(o) = raw.options {
                l.options = serde_json::to_value(o).ok();
            }
        }
        Ok(config)
    }

    /// The language of the file at `path`, when it has a server.
    pub fn lang_of(&self, path: &Path) -> Option<&Lang> {
        let ext = path.extension()?.to_str()?;
        self.langs
            .iter()
            .find(|l| !l.commands.is_empty() && l.extensions.iter().any(|e| e == ext))
    }
}

/// `~/.config/lgtm/lsp.toml`.
pub fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join(".config/lgtm/lsp.toml"))
}

/// The folder a server for `lang` starts in for `file`: below `top`, the repo's root.
pub fn root_for(lang: &Lang, file: &Path, top: &Path) -> PathBuf {
    let mut found = None;
    for dir in file.ancestors().skip(1) {
        if !dir.starts_with(top) {
            break;
        }
        if lang.roots.iter().any(|m| dir.join(m).exists()) {
            found = Some(dir.to_path_buf());
            if !lang.outermost {
                break;
            }
        }
    }
    found.unwrap_or_else(|| top.to_path_buf())
}

/// The program and arguments that run the first of `commands` whose program exists, through
/// `shell`'s interactive mode so aliases and the user's PATH work.
pub fn argv(commands: &[String], shell: &str) -> Vec<String> {
    let line = match commands {
        [one] => one.trim().to_string(),
        many => {
            let programs: Vec<&str> = many
                .iter()
                .filter_map(|c| c.split_whitespace().next())
                .collect();
            let mut line = String::new();
            for (c, program) in many.iter().zip(&programs) {
                line.push_str(&format!(
                    "command -v {program} >/dev/null 2>&1 && exec {}; ",
                    c.trim()
                ));
            }
            line + &format!("echo 'none of {} found' >&2; exit 127", programs.join(", "))
        }
    };
    let shell = if shell.is_empty() { "/bin/zsh" } else { shell };
    vec![shell.into(), "-i".into(), "-c".into(), line]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_overrides_a_command_adds_a_language_and_can_turn_one_off() {
        let c = Config::parse(
            r#"
[python]
command = "pylsp"

[roc]
command = ""

[go]
command = "gopls"
extensions = ["go"]
options = { gofumpt = true }
"#,
        )
        .unwrap();
        let of = |f: &str| c.lang_of(Path::new(f)).map(|l| l.commands.clone());
        assert_eq!(of("a.py"), Some(vec!["pylsp".to_string()]));
        assert_eq!(of("a.roc"), None);
        assert_eq!(of("a.rs"), Some(vec!["rust-analyzer".to_string()]));
        let go = c.lang_of(Path::new("x/a.go")).unwrap();
        assert_eq!(go.options, Some(serde_json::json!({"gofumpt": true})));
        assert!(Config::parse("[zig]\ncommand = \"zls\"").is_err());
    }

    #[test]
    fn rust_starts_at_the_outermost_cargo_toml_and_python_at_the_nearest_marker() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        for f in [
            "Cargo.toml",
            "crates/a/Cargo.toml",
            "py/pyproject.toml",
            "py/pkg/pyproject.toml",
        ] {
            let p = top.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let d = Config::defaults();
        let rust = d.lang_of(Path::new("a.rs")).unwrap();
        let python = d.lang_of(Path::new("a.py")).unwrap();
        assert_eq!(root_for(rust, &top.join("crates/a/src/lib.rs"), top), top);
        assert_eq!(
            root_for(python, &top.join("py/pkg/m/x.py"), top),
            top.join("py/pkg")
        );
        assert_eq!(root_for(python, &top.join("other/x.py"), top), top);
    }

    #[test]
    fn several_commands_fall_through_to_the_first_that_exists() {
        let cmds = ["a --stdio".to_string(), "b".to_string()];
        assert_eq!(
            argv(&cmds, "/bin/bash"),
            [
                "/bin/bash",
                "-i",
                "-c",
                "command -v a >/dev/null 2>&1 && exec a --stdio; \
                 command -v b >/dev/null 2>&1 && exec b; \
                 echo 'none of a, b found' >&2; exit 127"
            ]
        );
        assert_eq!(argv(&cmds[1..], ""), ["/bin/zsh", "-i", "-c", "b"]);
    }
}
