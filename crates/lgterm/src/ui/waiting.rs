//! The marks on an agent that has messages waiting to go in, or questions for the user.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, StatefulInteractiveElement, Styled, canvas, div, point, px, rgb, rgba,
};

use super::Workspace;
use crate::model::TermId;
use crate::theme;

impl Workspace {
    /// ✉ beside a tab's or row's name while messages wait for the agent in `t`. Clicking it
    /// hands the agent the oldest one now.
    pub(super) fn waiting_mark(&self, t: TermId, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.agents
            .messages
            .iter()
            .any(|m| m.queued && m.to == t)
            .then(|| {
                div()
                    .id(("waiting", t.0))
                    .flex_none()
                    .cursor_pointer()
                    .text_size(theme::ui(12.))
                    .text_color(rgb(theme::WAITING))
                    .child("✉")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |w, _, window, cx| {
                        cx.stop_propagation();
                        w.with_agents(window, cx, |a, _| a.deliver_now(t));
                    }))
                    .into_any_element()
            })
    }
}

/// The amber chip that marks questions: `Q`, or `Q 2` with a count.
pub(super) fn question_chip(text: &str) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.))
        .h(theme::ui(17.))
        .px(px(5.))
        .rounded(px(5.))
        .bg(rgba(theme::tint(theme::BLOCKED, 0x2e)))
        .border_1()
        .border_color(rgba(theme::tint(theme::BLOCKED, 0x70)))
        .text_size(theme::ui(10.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(theme::BLOCKED))
        .children(text.split(' ').map(str::to_owned))
}

impl Workspace {
    /// `Q 2` beside a tab's or row's name while the agent in `t` has questions waiting.
    /// Clicking it opens them under the tab. On a tab (`tab`), it records where it is, for the
    /// popover to hang from.
    pub(super) fn question_mark(
        &self,
        t: TermId,
        tab: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let n = self.agents.questions_of(t).len();
        if n == 0 {
            return None;
        }
        let marks = self.marks.clone();
        Some(
            question_chip(&format!("Q {n}"))
                .id(("questions", t.0))
                .relative()
                .cursor_pointer()
                .when(tab, |d| {
                    d.child(
                        canvas(
                            move |bounds, _, _| {
                                marks.borrow_mut().insert(t, bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        let at = point(ev.position.x - px(24.), ev.position.y + px(14.));
                        w.open_questions(Some(t), Some(at), window, cx);
                    }),
                )
                .into_any_element(),
        )
    }
}
