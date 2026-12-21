//! Starting terminals again: an agent's tab restarted in place as it was opened, and closed tabs
//! reopened where they were, their agents resuming their sessions.

use std::path::PathBuf;

use gpui::{Context, Window};
use serde::{Deserialize, Serialize};

use super::Workspace;
use crate::agents::{Hint, Kind};
use crate::model::{SplitId, Tab, TermId};

/// How a terminal was opened, to open it the same way again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Launch {
    /// The agent it started, with `args` as the agent's arguments; otherwise `args` is the
    /// program it ran, if any.
    pub kind: Option<Kind>,
    pub args: Vec<String>,
    /// The agent's first message, from a file, after `args`.
    #[serde(default)]
    pub prompt: Option<String>,
    pub cwd: PathBuf,
}

/// A closed tab, kept to open again.
pub(super) struct Closed {
    split: SplitId,
    index: usize,
    cwd: PathBuf,
    name: Option<String>,
    opener: Option<TermId>,
    agent: Option<(Kind, String)>,
    launch: Option<Launch>,
}

/// Closed tabs kept to reopen.
const KEEP_CLOSED: usize = 10;

impl Workspace {
    /// The program and arguments that open `launch` again.
    pub(super) fn launch_argv(&self, launch: &Launch) -> Vec<String> {
        match launch.kind {
            Some(kind) => {
                let mut args = launch.args.clone();
                args.extend(launch.prompt.clone());
                self.agent_argv(kind, &args)
            }
            None => launch.args.clone(),
        }
    }

    /// Ends what `term` runs and starts it again in the same tab, as it was opened, with
    /// `prompt` in place of its first message if given. Messages queued for it are dropped.
    pub(super) fn respawn(
        &mut self,
        term: TermId,
        prompt: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let t = self.terms.get(&term).ok_or(format!("no terminal {term}"))?;
        let mut launch = t.launch.clone().unwrap_or_else(|| Launch {
            cwd: t.cwd().to_path_buf(),
            ..Launch::default()
        });
        if prompt.is_some() {
            launch.prompt = prompt;
        }
        self.terms.remove(&term);
        self.agents.closed(term);
        self.run_effects(cx);
        let argv = self.launch_argv(&launch);
        let cwd = Some(launch.cwd.clone())
            .filter(|c| c.is_dir())
            .unwrap_or_else(|| self.home_dir());
        self.spawn(term, &cwd, &argv, window, cx)
            .map_err(|e| format!("can't start terminal: {e:#}"))?;
        if let Some(t) = self.terms.get_mut(&term) {
            t.hint = launch.kind.map(Hint::first);
            t.launch = Some(launch);
        }
        if self.model.term() == Some(term) {
            self.focus_current(window, cx);
        } else {
            cx.notify();
        }
        Ok(())
    }

    /// Keeps what it takes to reopen `term`, which is closing.
    pub(super) fn remember_closed(&mut self, term: TermId) {
        let (Some(place), Some(t)) = (self.model.locate(Tab::Term(term)), self.terms.get(&term))
        else {
            return;
        };
        let agent = self
            .agents
            .get(term)
            .and_then(|a| Some((a.kind, a.session.clone()?)));
        self.closed.push(Closed {
            split: place.split,
            index: place.tab,
            cwd: t.cwd().to_path_buf(),
            name: self.model.name(term).map(str::to_owned),
            opener: self.model.opener(term),
            agent,
            launch: t.launch.clone(),
        });
        if self.closed.len() > KEEP_CLOSED {
            self.closed.remove(0);
        }
    }

    /// Opens the last closed tab where it was, resuming its agent's session.
    pub(super) fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.closed.pop() else {
            return;
        };
        let term = self.model.reopen_tab(c.split, c.index);
        let cwd = Some(c.cwd)
            .filter(|c| c.is_dir())
            .unwrap_or_else(|| self.home_dir());
        if self.spawn(term, &cwd, &[], window, cx).is_err() {
            return;
        }
        if let Some(name) = c.name {
            self.model.set_name(term, name);
        }
        if let Some(opener) = c.opener.filter(|o| self.terms.contains_key(o)) {
            self.model.set_opener(term, opener);
        }
        if let Some((kind, session)) = &c.agent {
            self.resume_in(term, *kind, session, cx);
        }
        if let Some(t) = self.terms.get_mut(&term) {
            t.launch = c.launch;
        }
        self.focus_current(window, cx);
    }
}
