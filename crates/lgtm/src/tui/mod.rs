//! The terminal UI: the editor, the review with its revisions drawer, and the issues.

mod app;
mod decor;
mod drawer;
mod edit;
mod files;
mod flagged;
mod frame;
mod github;
mod heat;
mod help;
mod inbox;
mod issues;
pub mod load;
mod mention;
mod modes;
mod motions;
mod notes;
mod picker;
mod plain;
mod plain_issues;
mod resolve;
pub mod review;
mod session;
mod settings;
mod side;
mod term;
mod versions;
mod walk;
mod watch;
mod wheel;
mod width;
mod workspaces;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lgtm_core::paths;
use lgtm_core::repo::Repo;
use lgtm_core::store::Store;
use lgtm_tui_kit::{flow, highlight, keybar, paint, theme};

use app::App;
use load::{Loader, Target};
use term::Term;

/// The frames of the spinner a running jj action shows.
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The spinner's frame for work that started at `since`.
pub fn spinner(since: Instant) -> &'static str {
    SPINNER[(since.elapsed().as_millis() / 100) as usize % SPINNER.len()]
}

/// The store of the repo the workspace at `root` belongs to.
pub fn store(root: &Path) -> Option<Store> {
    paths::data_dir()
        .zip(paths::find_root(root))
        .and_then(|(data, main)| Store::open(&paths::repo_dir(&data, &main).join("lgtm.db")).ok())
}

/// What the UI opens on.
pub enum Start {
    Editor,
    Revset(String),
    /// A file, as given relative to the current directory, at a line from 1. A folder opens
    /// the list of files.
    File(PathBuf, u32),
    /// Every file with conflicts in the working copy.
    Conflicts,
    /// The issues screen.
    Issues,
}

/// Which screen is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Review,
    Editor,
    Issues,
}

pub use edit::SPLIT_FLAG;

/// Runs the UI in the jj workspace or git working tree around the file or folder it opens,
/// else around the current directory, opening `start`. Outside both only the editor runs.
pub fn run(start: Start, pr: Option<String>) -> i32 {
    crate::register::on_start();
    if let Some(home) = std::env::var_os("HOME") {
        lgtm_issues::skill::install(Path::new(&home));
        crate::review_cmd::skill::install(Path::new(&home));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let target = match &start {
        Start::File(path, line) => Some((normalize(&cwd.join(path)), *line)),
        _ => None,
    };
    let folder = target.as_ref().filter(|(t, _)| t.is_dir()).map(|(t, _)| t);
    let near = match &target {
        Some((t, _)) if !t.is_dir() => t.parent().map(Path::to_path_buf),
        Some((t, _)) => Some(t.clone()),
        None => Some(cwd.clone()),
    }
    .unwrap_or_else(|| cwd.clone());
    let file = target.as_ref().filter(|(t, _)| !t.is_dir());
    let Some(root) = lgtm_core::repo::root_of(&near) else {
        if matches!(start, Start::Revset(_) | Start::Conflicts) {
            eprintln!("lgtm: not in a jj or git repo");
            return 1;
        }
        let root = folder.cloned().unwrap_or(cwd);
        let file = file.map(|(f, line)| (workspace_name(&root, f), *line));
        return plain::run(root, file, matches!(start, Start::Issues));
    };
    let (tx, rx) = mpsc::channel();
    let inbox = inbox::listen(&root, tx.clone());
    let loader = match Loader::new(Repo::open(&root), tx) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("lgtm: {e:#}");
            return 1;
        }
    };
    let mut app = App::new(&root, loader, inbox, pr);
    // Started in a folder inside the repo, the tree shows that folder.
    if let Ok(scope) = folder.unwrap_or(&cwd).strip_prefix(&root) {
        app.buffers.set_scope(&scope.to_string_lossy());
    }
    match start {
        Start::Editor if app.buffers.current().is_none() => app.buffers.browse(),
        Start::Editor => {}
        Start::Issues => app.show_issues(Some(&cwd)),
        Start::Conflicts => {
            let names = match app.loader.conflicted() {
                Ok(names) => names,
                Err(e) => {
                    eprintln!("lgtm: {e:#}");
                    return 1;
                }
            };
            let Some(first) = names.first() else {
                eprintln!("lgtm: no conflicts in the working copy");
                return 0;
            };
            for name in names.iter().chain([first]) {
                if let Err(e) = app.buffers.open(name, 1) {
                    eprintln!("lgtm: couldn't open {name}: {e}");
                    return 1;
                }
            }
            app.screen = Screen::Editor;
        }
        Start::Revset(revset) => app.open(Target::Revset(revset)),
        Start::File(..) => {
            match file {
                Some((path, line)) => {
                    let name = workspace_name(&app.root, path);
                    if let Err(e) = app.buffers.open(&name, *line) {
                        eprintln!("lgtm: couldn't open {name}: {e}");
                        return 1;
                    }
                }
                None if app.buffers.current().is_none() => app.buffers.browse(),
                None => {}
            }
            app.screen = Screen::Editor;
        }
    }
    let mut term = Term::start();
    let result = app.run(&mut term, &rx);
    term.stop();
    app.session.keep(app.buffers.session());
    if let Some(to) = app.switch_to.take() {
        let from = std::mem::take(&mut app.root);
        drop(app);
        if let Err(e) = enter_workspace(&from, &to) {
            eprintln!("lgtm: {e}");
            return 1;
        }
        return run(Start::Revset("@".into()), None);
    }
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("lgtm: {e:#}");
            1
        }
    }
}

pub use workspaces::pick as pick_workspace;

/// Moves into the workspace at `to` from the one at `from`: into the same folder there when
/// it has it.
pub fn enter_workspace(from: &Path, to: &Path) -> std::io::Result<()> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let same = cwd.strip_prefix(from).map(|rel| to.join(rel));
    let dir = same.ok().filter(|d| d.is_dir());
    std::env::set_current_dir(dir.as_deref().unwrap_or(to))
}

/// How often to look for another app's writes to the store.
const POLL: Duration = Duration::from_millis(250);
/// How often the editor snapshots the working copy, so edits by others show up.
pub(super) const REFRESH: Duration = Duration::from_secs(5);

/// `file`'s path in the workspace at `root`, or the whole path when it's outside it.
fn workspace_name(root: &Path, file: &Path) -> String {
    let file = normalize(file);
    let root = normalize(root);
    match file.strip_prefix(&root) {
        Ok(rel) => rel.to_string_lossy().into_owned(),
        Err(_) => file.to_string_lossy().into_owned(),
    }
}

/// `path` without `.` and `..` parts, and through symlinks where it exists.
fn normalize(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    // A new file: its folder through symlinks, then its name.
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => normalize(dir).join(name),
        _ => path.to_path_buf(),
    }
}
