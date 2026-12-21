//! Saving the layouts as they are, and opening them again with their agents resumed and their
//! lgtm sessions started again.

use std::time::Duration;

use gpui::{Context, Window};

use super::{Workspace, sidebar};
use crate::agents::{Hint, Kind, launch};
use crate::model::TermId;
use crate::state::{SavedTerm, State};

/// How often the state is saved, if it changed.
const SAVE_EVERY: Duration = Duration::from_secs(5);

impl Workspace {
    fn snapshot(&self) -> State {
        let terms = self
            .terms
            .iter()
            .map(|(id, t)| {
                let agent = self
                    .agents
                    .get(*id)
                    .and_then(|a| Some((a.kind, a.session.clone()?)));
                let saved = SavedTerm {
                    cwd: t.cwd().to_path_buf(),
                    agent,
                    launch: t.launch.clone(),
                    lgtm: t.info.lgtm.clone(),
                };
                (*id, saved)
            })
            .collect();
        let mut collapsed: Vec<u64> = self.collapsed.iter().copied().collect();
        collapsed.sort_unstable();
        let mut state = State::new(
            self.model.clone(),
            terms,
            &self.agents.messages,
            collapsed,
            self.sidebar,
            self.sidebar_width,
        );
        state.questions = self.agents.questions.clone();
        state
    }

    /// Writes the state if anything changed since the last save.
    pub(super) fn save_state(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let Some(json) = self.snapshot().to_json() else {
            return;
        };
        if self.saved.as_deref() != Some(&json[..]) {
            State::write(&json);
            self.saved = Some(json);
        }
    }

    /// Opens every terminal in a saved state, resuming agents if settings say so.
    pub(super) fn restore(&mut self, state: State, window: &mut Window, cx: &mut Context<Self>) {
        self.model = state.model;
        self.agents.messages = state.messages;
        let terms = self.model.terms();
        self.agents.questions = state.questions;
        self.agents.questions.retain(|q| terms.contains(&q.term));
        self.collapsed = state.collapsed.into_iter().collect();
        self.sidebar = state.sidebar;
        if let Some(w) = state.sidebar_width {
            self.sidebar_width = sidebar::snap(w);
        }
        let home = self.home_dir();
        for id in self.model.terms() {
            let saved = state.terms.get(&id);
            let cwd = saved
                .map(|s| s.cwd.clone())
                .filter(|c| c.is_dir())
                .unwrap_or_else(|| home.clone());
            let _ = self.spawn(id, &cwd, &[], window, cx);
            if let Some(t) = self.terms.get_mut(&id) {
                t.launch = saved.and_then(|s| s.launch.clone());
            }
            let resume = saved
                .and_then(|s| s.agent.as_ref())
                .filter(|_| self.settings.resume);
            if let Some((kind, session)) = resume {
                self.resume_in(id, *kind, session, cx);
            } else if let Some(args) = saved.and_then(|s| s.lgtm.as_ref()) {
                self.type_line(id, &launch::line("lgtm", args), cx);
            }
        }
    }

    /// Picks `kind`'s `session` back up in `term`'s new shell.
    pub(super) fn resume_in(
        &mut self,
        term: TermId,
        kind: Kind,
        session: &str,
        cx: &mut Context<Self>,
    ) {
        let command = self.settings.agent_command(kind);
        self.type_line(term, &kind.resume(command, session), cx);
        if let Some(t) = self.terms.get_mut(&term) {
            t.hint = Some(Hint::typed(kind));
        }
    }

    /// Runs `line` at `term`'s shell prompt.
    fn type_line(&self, term: TermId, line: &str, cx: &mut Context<Self>) {
        if let Some(t) = self.terms.get(&term) {
            let line = format!("{line}\r");
            t.view.update(cx, |v, cx| v.input(line.as_bytes(), cx));
        }
    }

    pub(super) fn start_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_self(|w, _| w.dirty = true).detach();
        cx.on_app_quit(|w, _| {
            if w.settings.restore {
                w.dirty = true;
                w.save_state();
            }
            async {}
        })
        .detach();
        cx.on_release(|w, _| {
            if w.settings.restore {
                w.dirty = true;
                w.save_state();
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SAVE_EVERY).await;
                let alive = this.update(cx, |w, _| {
                    if w.settings.restore {
                        w.save_state();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}
