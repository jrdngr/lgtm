//! Alerts shown inside the window, in the bottom right corner of the agent's space (or of the
//! window when its space isn't shown), until clicked, closed, or timed out.

use std::time::Duration;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use super::Workspace;
use crate::agents::Status;
use crate::model::{SpaceId, TermId};
use crate::theme;

/// How long a toast stays up.
const SHOWN_FOR: Duration = Duration::from_secs(8);
/// The most toasts shown at once; older ones go first.
const MAX: usize = 4;

pub(super) struct Toast {
    id: u64,
    term: TermId,
    status: Status,
    title: String,
    body: String,
    /// For a question: shows the question mark, and a click opens the agent's questions.
    ask: bool,
}

impl Workspace {
    pub(super) fn toast(
        &mut self,
        term: TermId,
        status: Status,
        title: String,
        body: String,
        cx: &mut Context<Self>,
    ) {
        self.push_toast(term, status, title, body, false, cx);
    }

    /// A toast for a new question from the agent in `term`.
    pub(super) fn toast_question(
        &mut self,
        term: TermId,
        title: String,
        body: String,
        cx: &mut Context<Self>,
    ) {
        self.push_toast(term, Status::Done, title, body, true, cx);
    }

    /// A toast for an answer that couldn't go to the agent in question `id`'s terminal.
    pub(super) fn toast_question_error(
        &mut self,
        id: u64,
        title: String,
        error: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(q) = self.agents.questions.iter().find(|q| q.id == id) {
            let term = q.term;
            self.push_toast(term, Status::Blocked, title, error, false, cx);
        }
    }

    fn push_toast(
        &mut self,
        term: TermId,
        status: Status,
        title: String,
        body: String,
        ask: bool,
        cx: &mut Context<Self>,
    ) {
        self.toast_id += 1;
        let id = self.toast_id;
        self.toasts.retain(|t| t.term != term);
        self.toasts.push(Toast {
            id,
            term,
            status,
            title,
            body,
            ask,
        });
        if self.toasts.len() > MAX {
            self.toasts.remove(0);
        }
        cx.spawn(async move |w, cx| {
            cx.background_executor().timer(SHOWN_FOR).await;
            let _ = w.update(cx, |w, cx| w.close_toast(id, cx));
        })
        .detach();
        cx.notify();
    }

    fn close_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.id != id);
        if self.toasts.len() != before {
            cx.notify();
        }
    }

    /// The space a toast shows in: its agent's, when the window shows that space.
    fn toast_space(&self, term: TermId) -> Option<SpaceId> {
        let space = self.model.locate(term.into())?.space;
        self.model.layout().slot_of(space).map(|_| space)
    }

    /// The toasts for `space`'s bottom right corner, or with None, the window's.
    pub(super) fn render_toasts(
        &self,
        space: Option<SpaceId>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let toasts: Vec<&Toast> = self
            .toasts
            .iter()
            .filter(|t| self.toast_space(t.term) == space)
            .collect();
        if toasts.is_empty() {
            return None;
        }
        let cards = toasts.into_iter().map(|t| {
            let (id, term, ask) = (t.id, t.term, t.ask);
            div()
                .id(("toast", id))
                .w(px(300.))
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .bg(rgb(theme::DIALOG))
                .border_1()
                .border_color(rgb(theme::CARD_BORDER))
                .rounded(px(10.))
                .shadow_md()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.close_toast(id, cx);
                    w.model.focus_term(term);
                    w.focus_current(window, cx);
                    if ask {
                        cx.on_next_frame(window, move |w, window, cx| {
                            w.open_questions(Some(term), None, window, cx)
                        });
                    }
                }))
                .child(if ask {
                    super::waiting::question_chip("Q").into_any_element()
                } else {
                    self.mark(t.status)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(theme::ui(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::TEXT_STRONG))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(t.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(theme::ui(12.))
                                .text_color(rgb(theme::TEXT))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(t.body.clone()),
                        ),
                )
                .child(
                    div()
                        .id(("toast-close", id))
                        .text_size(theme::ui(15.))
                        .text_color(rgb(theme::ICON))
                        .child("×")
                        .on_click(cx.listener(move |w, _, _, cx| {
                            cx.stop_propagation();
                            w.close_toast(id, cx);
                        })),
                )
        });
        Some(
            div()
                .absolute()
                .bottom(px(theme::GAP * 2.))
                .right(px(theme::GAP * 2.))
                .left(px(theme::GAP * 2.))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(8.))
                .children(cards)
                .into_any_element(),
        )
    }
}
