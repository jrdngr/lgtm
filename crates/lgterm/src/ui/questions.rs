//! Agents' questions for the user: the popover under an asking tab, the Questions dialog with
//! every waiting question, drafts, and sending answers back to the agents that asked.

use std::collections::HashMap;

use gpui::{
    AppContext, Bounds, Context, Entity, Focusable, KeyBinding, Pixels, Point, Subscription,
    Window, actions, point, px,
};

use lgterm_proto::IssueQuestion;
use lgtm_issues::linked;

use super::Workspace;
use super::overlay::Overlay;
use crate::agents::messages::{Re, clock};
use crate::agents::{Question, Response, Status};
use crate::input::{InputEvent, TextInput};
use crate::model::{Tab, TermId};

actions!(
    questions,
    [SendAnswer, PrevQuestion, NextQuestion, CloseQuestions]
);

pub const CONTEXT: &str = "Questions";

pub fn bind(cx: &mut gpui::App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-enter", SendAnswer, c),
        KeyBinding::new("cmd-[", PrevQuestion, c),
        KeyBinding::new("cmd-]", NextQuestion, c),
        KeyBinding::new("escape", CloseQuestions, c),
    ]);
}

/// An answer being written: the option picked, if any, and the text.
#[derive(Clone, Debug, Default)]
pub(super) struct Draft {
    pub pick: Option<usize>,
    pub text: String,
}

/// Questions shown over the window: the popover for one agent's, under its tab, or the dialog
/// with everyone's.
pub(super) struct Asking {
    pub focus: gpui::FocusHandle,
    pub _blur: Subscription,
    /// The agent whose questions the popover pages through; none for the dialog.
    pub term: Option<TermId>,
    /// Where the popover hangs from; centered at the top without one.
    pub at: Option<Point<Pixels>>,
    /// The question shown.
    pub current: u64,
    pub input: Entity<TextInput>,
    pub _changes: Subscription,
}

/// Where each tab's question mark was last drawn, to hang the popover from.
pub(super) type Marks = std::rc::Rc<std::cell::RefCell<HashMap<TermId, Bounds<Pixels>>>>;

impl Workspace {
    /// The questions the open popover or dialog pages through, oldest first.
    pub(super) fn asked(&self, term: Option<TermId>) -> Vec<&Question> {
        match term {
            Some(t) => self.agents.questions_of(t),
            None => {
                let order = self.model.terms();
                let mut all: Vec<&Question> = self.agents.questions.iter().collect();
                all.sort_by_key(|q| {
                    let place = order.iter().position(|t| *t == q.term);
                    (place.unwrap_or(usize::MAX), q.id)
                });
                all
            }
        }
    }

    /// Opens `term`'s questions under its tab, or with no term, the dialog with all of them.
    /// `at` is where the popover hangs from, else the tab's mark.
    pub(super) fn open_questions(
        &mut self,
        term: Option<TermId>,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.asked(term);
        let Some(first) = list
            .iter()
            .find(|q| !self.agents.held(q))
            .or(list.first())
            .map(|q| q.id)
        else {
            return;
        };
        let at = at.or_else(|| {
            let marks = self.marks.borrow();
            term.and_then(|t| marks.get(&t))
                .map(|b| point(b.left() - px(24.), b.bottom() + px(8.)))
        });
        let input = cx.new(|cx| TextInput::new(String::new(), cx).wrap());
        let changes = cx.subscribe_in(&input, window, |w, input, ev, window, cx| match ev {
            InputEvent::Changed => {
                let text = input.read(cx).text().to_owned();
                if let Some(Overlay::Questions(a)) = &w.overlay {
                    w.drafts.entry(a.current).or_default().text = text;
                }
            }
            InputEvent::Submit => w.send_answer(window, cx),
        });
        let input_focus = input.focus_handle(cx);
        self.show_overlay(window, cx, |focus, _blur| {
            Overlay::Questions(Asking {
                focus,
                _blur,
                term,
                at,
                current: first,
                input,
                _changes: changes,
            })
        });
        self.show_question(first, cx);
        window.focus(&input_focus, cx);
    }

    /// Shows question `id`, with its draft in the text box.
    pub(super) fn show_question(&mut self, id: u64, cx: &mut Context<Self>) {
        let text = self
            .drafts
            .get(&id)
            .map(|d| d.text.clone())
            .unwrap_or_default();
        if let Some(Overlay::Questions(a)) = &mut self.overlay {
            a.current = id;
            a.input.update(cx, |i, cx| i.set_text(text, cx));
        }
        cx.notify();
    }

    /// Moves `by` questions along the list the popover or dialog shows.
    pub(super) fn step_question(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(Overlay::Questions(a)) = &self.overlay else {
            return;
        };
        let ids: Vec<u64> = self.asked(a.term).iter().map(|q| q.id).collect();
        let Some(at) = ids.iter().position(|&id| id == a.current) else {
            return;
        };
        let next = at as isize + by;
        if next >= 0 && (next as usize) < ids.len() {
            self.show_question(ids[next as usize], cx);
        }
    }

    /// Picks option `n` of the shown question, or drops it when it's already picked.
    pub(super) fn pick_option(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(Overlay::Questions(a)) = &self.overlay else {
            return;
        };
        let id = a.current;
        let Some(q) = self.agents.questions.iter().find(|q| q.id == id) else {
            return;
        };
        if self.agents.held(q) || !q.shape().options.iter().any(|o| o.n == n) {
            return;
        }
        let draft = self.drafts.entry(id).or_default();
        draft.pick = (draft.pick != Some(n)).then_some(n);
        cx.notify();
    }

    /// Sends the shown question's answer to the agent that asked it, then shows its next one.
    pub(super) fn send_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::Questions(a)) = &self.overlay else {
            return;
        };
        let id = a.current;
        let draft = self.drafts.get(&id).cloned().unwrap_or_default();
        let response = match draft.pick {
            Some(option) => Response::Pick {
                option,
                notes: draft.text.trim().to_owned(),
            },
            None if draft.text.trim().is_empty() => return,
            None => Response::Reply(draft.text.trim().to_owned()),
        };
        let sent = self.agents.answer(id, &response).and_then(|(q, text)| {
            let re = Some(Re {
                id,
                line: q.title(),
            });
            let (to, text) = match &q.issue {
                Some(at) => self.answer_issue(at, &response, &q)?,
                None => (q.term, text),
            };
            self.send_message(None, to, text, re, window, cx).map(|_| q)
        });
        let q = match sent {
            Ok(q) => q,
            Err(e) => {
                let title = self
                    .agents
                    .questions
                    .iter()
                    .find(|q| q.id == id)
                    .map(|q| q.label.clone())
                    .unwrap_or_default();
                self.toast_question_error(id, title, e, cx);
                return;
            }
        };
        self.done_with(&q, window, cx);
    }

    /// Records an issue's answer in the issue. Returns the terminal the issue's answers go to,
    /// or the asker's when that's gone, and the message for it.
    fn answer_issue(
        &self,
        at: &IssueQuestion,
        response: &Response,
        q: &Question,
    ) -> Result<(TermId, String), String> {
        let sent =
            linked::answer(at, &lgtm_issues::user(), response).map_err(|e| format!("{e:#}"))?;
        let sent = sent.ok_or("the answer is saved, but the issue names no terminal")?;
        let to = TermId::parse(&sent.to)
            .filter(|t| self.terms.contains_key(t))
            .unwrap_or(q.term);
        Ok((to, sent.text))
    }

    /// Drops `q`, and when it's the one shown, shows the next: the same agent's first.
    fn done_with(&mut self, q: &Question, window: &mut Window, cx: &mut Context<Self>) {
        self.agents.answered(q.id);
        self.drafts.remove(&q.id);
        self.dirty = true;
        cx.notify();
        let term = match &self.overlay {
            Some(Overlay::Questions(a)) if a.current == q.id => a.term,
            _ => return,
        };
        let list = self.asked(term);
        let next = list
            .iter()
            .find(|p| p.term == q.term && !self.agents.held(p))
            .or_else(|| list.iter().find(|p| !self.agents.held(p)))
            .or(list.first())
            .map(|p| p.id);
        match next {
            Some(next) => self.show_question(next, cx),
            None => self.close_overlay(window, cx),
        }
    }

    /// Drops the issues' questions that were answered in the issue.
    pub(super) fn check_issue_questions(&self, window: &mut Window, cx: &mut Context<Self>) {
        let linked: Vec<Question> = self
            .agents
            .questions
            .iter()
            .filter(|q| q.issue.is_some())
            .cloned()
            .collect();
        if linked.is_empty() {
            return;
        }
        let closed = cx.background_spawn(async move {
            linked
                .into_iter()
                .filter(|q| q.issue.as_ref().is_some_and(|at| !linked::is_open(at)))
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let closed = closed.await;
            this.update_in(cx, |w, window, cx| {
                for q in closed {
                    if w.agents.questions.iter().any(|p| p.id == q.id) {
                        w.done_with(&q, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes a question from the agent in `term` and puts up a toast for it.
    pub(super) fn ask(
        &mut self,
        term: TermId,
        text: String,
        after: Option<u64>,
        issue: Option<IssueQuestion>,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let q = Question {
            id: 0,
            term,
            label: self.term_label(Tab::Term(term)),
            space: self.space_tag(term),
            time: clock(),
            text,
            after,
            issue,
        };
        let id = self.agents.ask(q)?;
        if let Some(q) = self.agents.questions.iter().find(|q| q.id == id) {
            let (label, title) = (q.label.clone(), q.title());
            self.toast_question(term, label, title, cx);
        }
        self.dirty = true;
        cx.notify();
        Ok(id)
    }

    /// `term`'s open questions, one line each, for `lgterm questions`.
    pub(super) fn question_list(&self, term: TermId) -> String {
        self.agents
            .questions_of(term)
            .iter()
            .map(|q| {
                let held = q
                    .after
                    .filter(|_| self.agents.held(q))
                    .map(|a| format!(" (after #{a})"))
                    .unwrap_or_default();
                format!("#{} {}{held}", q.id, q.title())
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Questions go with their tab when it closes.
    pub(super) fn drop_questions(&mut self, term: TermId) {
        for q in self.agents.take_questions(term) {
            self.drafts.remove(&q.id);
        }
        if let Some(Overlay::Questions(a)) = &self.overlay
            && !self.agents.questions.iter().any(|q| q.id == a.current)
        {
            self.overlay = None;
        }
    }

    /// The next agent ⌘J goes to: a blocked one, else one with a question, else a done one.
    /// Landing on one with a question opens its popover.
    pub(super) fn next_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.model.terms();
        let Some(term) = self.agents.next_waiting(&order, self.model.term()) else {
            return;
        };
        self.model.focus_term(term);
        self.focus_current(window, cx);
        if self.agents.status(term) != Some(Status::Blocked) && self.agents.has_answerable(term) {
            // The tab's mark moves once the tab is shown, so the popover waits for a frame.
            cx.on_next_frame(window, move |w, window, cx| {
                w.open_questions(Some(term), None, window, cx)
            });
        }
    }
}
