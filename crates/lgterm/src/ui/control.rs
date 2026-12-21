//! Requests from the `lgterm` command in the app's terminals.

use std::path::PathBuf;

use gpui::{Context, Window};
use serde_json::json;

use super::Launch;
use super::Workspace;
use crate::agents::{Hint, Kind, launch};
use crate::ipc::{Incoming, Place, Reply, Request};
use crate::model::{Axis, Model, Tab, TermId};

impl Workspace {
    pub(super) fn handle(&mut self, inc: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        let reply = match inc.request {
            Request::Wait { term } => match self.term_arg(&term) {
                Ok(id) => {
                    self.agents.wait(id, inc.reply);
                    return;
                }
                Err(e) => e,
            },
            Request::Ps { term } => match term.map(|t| self.term_arg(&t)).transpose() {
                Ok(id) => {
                    self.ps(id, inc.reply, cx);
                    return;
                }
                Err(e) => e,
            },
            Request::Send {
                from,
                to,
                text,
                re,
                wait: true,
            } => match self.send_request(from, &to, text, re, window, cx) {
                Ok(id) => {
                    self.agents.wait_delivery(id, inc.reply);
                    return;
                }
                Err(e) => e,
            },
            request => self.reply(request, window, cx),
        };
        let _ = inc.reply.try_send(reply);
    }

    /// Refuses a change in `at`'s space when the user locked it.
    fn unlocked(&self, at: Tab) -> Result<(), Reply> {
        match self.model.space_of(at) {
            Some(s) if s.locked => Err(Reply::Err(format!(
                "the space {} is locked: the user has to unlock it",
                self.space_label(s)
            ))),
            _ => Ok(()),
        }
    }

    fn term_arg(&self, term: &str) -> Result<TermId, Reply> {
        TermId::parse(term)
            .filter(|id| self.terms.contains_key(id))
            .ok_or_else(|| Reply::Err(format!("no terminal {term}")))
    }

    /// `term`, when the space it's in isn't locked and, asked from terminal `by`, `by` opened
    /// it, directly or through the terminals it opened.
    fn owned_arg(&self, term: &str, by: Option<&str>, verb: &str) -> Result<TermId, Reply> {
        let id = self.term_arg(term)?;
        self.unlocked(Tab::Term(id))?;
        match by.and_then(TermId::parse) {
            Some(by) if !self.model.opened_by(id, by) => Err(Reply::Err(format!(
                "{id} isn't yours to {verb}: you can {verb} terminals you opened and the ones \
                 they opened"
            ))),
            _ => Ok(id),
        }
    }

    /// Queues a message from `lgterm send` and returns its number.
    fn send_request(
        &mut self,
        from: Option<String>,
        to: &str,
        text: String,
        re: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, Reply> {
        let to = self.term_arg(to)?;
        let from = from.and_then(|f| TermId::parse(&f));
        let re = re
            .map(|id| {
                self.agents
                    .re(id)
                    .ok_or_else(|| Reply::Err(format!("no message #{id}")))
            })
            .transpose()?;
        self.send_message(from, to, text, re, window, cx)
            .map_err(Reply::Err)
    }

    fn reply(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) -> Reply {
        let result = (|| -> Result<Reply, Reply> {
            Ok(match request {
                Request::Hook { term, event, pid } => {
                    let id = self.term_arg(&term)?;
                    let own = pid.and_then(|p| self.hook_is_own(id, p as i32, cx));
                    let out =
                        self.with_agents(window, cx, |a, env| a.hook_from(id, &event, env, own));
                    Reply::Ok(out.unwrap_or_default())
                }
                Request::Ls { json, tree } => Reply::Ok(self.list(json, tree, cx)),
                Request::Ask {
                    term,
                    text,
                    after,
                    issue,
                } => {
                    let id = self.term_arg(&term)?;
                    let n = self.ask(id, text, after, issue, cx).map_err(Reply::Err)?;
                    Reply::Ok(format!("#{n}"))
                }
                Request::Unask { term, id } => {
                    let term = self.term_arg(&term)?;
                    self.agents.cancel(term, id).map_err(Reply::Err)?;
                    self.drafts.remove(&id);
                    if matches!(&self.overlay, Some(super::overlay::Overlay::Questions(a)) if a.current == id)
                    {
                        self.close_overlay(window, cx);
                    }
                    self.dirty = true;
                    cx.notify();
                    Reply::Ok(String::new())
                }
                Request::Questions { term } => {
                    let term = self.term_arg(&term)?;
                    Reply::Ok(self.question_list(term))
                }
                Request::Status { term, text } => {
                    let id = self.term_arg(&term)?;
                    self.agents.set_line(id, &text);
                    cx.notify();
                    Reply::Ok(String::new())
                }
                Request::Open {
                    from,
                    place,
                    cwd,
                    argv,
                    focus,
                    by,
                    agent,
                    name,
                    prompt,
                } => {
                    let from = match from {
                        Some(f) => Some(Tab::Term(self.term_arg(&f)?)),
                        None => None,
                    };
                    if let Some(at) = from.or(self.model.tab()) {
                        self.unlocked(at)?;
                    }
                    let kind = agent.as_deref().map(agent_kind).transpose()?;
                    let mut launch = Launch {
                        kind,
                        args: argv,
                        prompt,
                        cwd: PathBuf::new(),
                    };
                    let argv = self.launch_argv(&launch);
                    let id = self
                        .open(from, place, cwd, &argv, focus, window, cx)
                        .map_err(Reply::Err)?;
                    launch.cwd = self.cwd_of(Tab::Term(id));
                    if let Some(t) = self.terms.get_mut(&id) {
                        t.launch = Some(launch);
                    }
                    if let Some(by) = by.as_deref().and_then(TermId::parse) {
                        self.model.set_opener(id, by);
                    }
                    if let Some(name) = name.filter(|n| !n.trim().is_empty()) {
                        self.model.set_name(id, name.trim().to_owned());
                    }
                    if let Some(t) = self.terms.get_mut(&id) {
                        t.hint = kind.map(Hint::first);
                    }
                    Reply::Ok(id.to_string())
                }
                Request::Send {
                    from, to, text, re, ..
                } => {
                    let id = self.send_request(from, &to, text, re, window, cx)?;
                    let queued = self.agents.messages.iter().any(|m| m.id == id && m.queued);
                    let word = if queued { "queued" } else { "sent" };
                    Reply::Ok(format!("{word} #{id}"))
                }
                Request::Type { to, text, enter } => {
                    let to = self.term_arg(&to)?;
                    self.unlocked(Tab::Term(to))?;
                    if let Some(t) = self.terms.get(&to) {
                        t.view.update(cx, |v, cx| v.input(text.as_bytes(), cx));
                        if enter {
                            self.press_return(to, cx);
                        }
                    }
                    Reply::Ok(String::new())
                }
                Request::Read { term, lines } => {
                    let id = self.term_arg(&term)?;
                    let text = self
                        .terms
                        .get(&id)
                        .map(|t| t.view.read(cx).text(lines))
                        .unwrap_or_default();
                    Reply::Ok(text)
                }
                Request::Focus { term } => {
                    let id = self.term_arg(&term)?;
                    self.unlocked(Tab::Term(id))?;
                    self.model.focus_term(id);
                    self.focus_current(window, cx);
                    Reply::Ok(String::new())
                }
                Request::Agents { term } => {
                    let id = self.term_arg(&term)?;
                    Reply::Ok(self.agents_near(id))
                }
                Request::Paste { to, text, focus } => {
                    let to = self.term_arg(&to)?;
                    self.unlocked(Tab::Term(to))?;
                    if let Some(t) = self.terms.get(&to) {
                        t.view.update(cx, |v, cx| v.paste_text(text, cx));
                    }
                    if focus {
                        self.model.focus_term(to);
                        self.focus_current(window, cx);
                    }
                    Reply::Ok(String::new())
                }
                Request::Close { term, by } => {
                    let id = self.owned_arg(&term, by.as_deref(), "close")?;
                    self.close(Tab::Term(id), window, cx);
                    Reply::Ok(String::new())
                }
                Request::Respawn { term, by, prompt } => {
                    let id = self.owned_arg(&term, by.as_deref(), "respawn")?;
                    self.respawn(id, prompt, window, cx).map_err(Reply::Err)?;
                    Reply::Ok(String::new())
                }
                Request::Wait { .. } | Request::Ps { .. } => {
                    unreachable!("handled before")
                }
            })
        })();
        result.unwrap_or_else(|e| e)
    }

    /// The program and arguments that start `kind` with `args`, through the user's shell.
    pub(super) fn agent_argv(&self, kind: Kind, args: &[String]) -> Vec<String> {
        let shell = std::env::var("SHELL").unwrap_or_default();
        launch::argv(self.settings.agent_command(kind), args, &shell)
    }

    /// Opens a tab beside the focused one running `kind`.
    pub(super) fn open_agent(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let argv = self.agent_argv(kind, &[]);
        if let Ok(id) = self.open(None, Place::Tab, None, &argv, true, window, cx) {
            let cwd = self.cwd_of(Tab::Term(id));
            if let Some(t) = self.terms.get_mut(&id) {
                t.hint = Some(Hint::first(kind));
                t.launch = Some(Launch {
                    kind: Some(kind),
                    cwd,
                    ..Launch::default()
                });
            }
        }
    }

    /// Opens a terminal beside `from`, or the focused tab, and returns its id. A new space from
    /// the sidebar, or one in an empty slot, starts in the home folder. Without `focus`, focus
    /// and zoom stay as they are.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn open(
        &mut self,
        from: Option<Tab>,
        place: Place,
        cwd: Option<PathBuf>,
        argv: &[String],
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<TermId, String> {
        let from = from.or_else(|| self.model.tab());
        let cwd = cwd.unwrap_or_else(|| match (place, from) {
            (Place::Layout, _) | (_, None) => self.home_dir(),
            (_, Some(from)) => self.cwd_of(from),
        });
        let m = &mut self.model;
        let id = match from {
            Some(from) if !focus => open_at(m, from, place),
            Some(from) => {
                m.focus_tab(from);
                Some(open_focused(m, place))
            }
            None => Some(open_focused(m, place)),
        };
        let id = id.ok_or("no such terminal")?;
        if let Err(err) = self.spawn(id, &cwd, argv, window, cx) {
            return Err(format!("can't start terminal: {err:#}"));
        }
        if focus {
            self.focus_current(window, cx);
        } else {
            cx.notify();
        }
        Ok(id)
    }

    /// The other agents in `term`'s space, in reading order, as JSON.
    fn agents_near(&self, term: TermId) -> String {
        let spaces = self.model.space_of(Tab::Term(term)).into_iter();
        let agents: Vec<_> = spaces
            .flat_map(|s| s.terms())
            .filter(|&t| t != term && self.is_agent(Tab::Term(t)))
            .map(|t| json!({ "id": t.to_string(), "label": self.term_label(Tab::Term(t)) }))
            .collect();
        serde_json::to_string(&agents).unwrap_or_default()
    }
}

/// The agent a `--agent` value names.
fn agent_kind(name: &str) -> Result<Kind, Reply> {
    Kind::from_process(name)
        .ok_or_else(|| Reply::Err(format!("unknown agent {name}: pick claude, codex or pi")))
}

/// Opens a terminal beside the focused tab, focusing it.
fn open_focused(m: &mut Model, place: Place) -> TermId {
    match place {
        Place::Tab => m.new_tab(),
        Place::Right => m.split_split(Axis::Row),
        Place::Down => m.split_split(Axis::Column),
        Place::SpaceRight => m.split_slot_with_space(Axis::Row),
        Place::SpaceDown => m.split_slot_with_space(Axis::Column),
        Place::Layout => m.open_space(),
    }
}

/// Opens a terminal beside `at`, leaving focus where it is.
fn open_at(m: &mut Model, at: Tab, place: Place) -> Option<TermId> {
    match place {
        Place::Tab => m.new_tab_at(at),
        Place::Right => m.split_split_at(at, Axis::Row),
        Place::Down => m.split_split_at(at, Axis::Column),
        Place::SpaceRight => m.split_slot_at(at, Axis::Row),
        Place::SpaceDown => m.split_slot_at(at, Axis::Column),
        Place::Layout => Some(m.add_space_behind()),
    }
}
