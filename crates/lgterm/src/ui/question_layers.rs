//! The Questions dialog: every agent's questions, grouped by agent.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use super::Workspace;
use super::badge;
use super::overlay::{Overlay, backdrop};
use super::question_view::{HELD, RULE, agent, close_button};
use crate::theme;

const DIALOG_W: f32 = 940.;
const LIST_W: f32 = 270.;

impl Workspace {
    pub(super) fn render_questions(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Overlay::Questions(a)) = &self.overlay else {
            return None;
        };
        let q = self.agents.questions.iter().find(|q| q.id == a.current)?;
        let viewport = window.viewport_size();
        let list = self.asked();
        let mut rows = Vec::new();
        let mut last = None;
        for p in &list {
            if last != Some(p.term) {
                last = Some(p.term);
                let (name, color) = self.asker(p);
                rows.push(
                    div()
                        .px(px(14.))
                        .pt(px(if rows.is_empty() { 4. } else { 14. }))
                        .pb(px(6.))
                        .child(agent(name, color))
                        .into_any_element(),
                );
            }
            let (id, on, held) = (p.id, p.id == q.id, self.agents.held(p));
            let s = p.shape();
            rows.push(
                div()
                    .id(("question-row", id))
                    .mx(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(rgb(theme::TAB_ACTIVE))
                        } else {
                            d.hover(|s| s.bg(rgb(theme::ROW_HOVER)))
                        }
                    })
                    .flex()
                    .gap(px(8.))
                    .text_size(theme::ui(12.5))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(if held { HELD } else { theme::BLOCKED }))
                            .child(s.qid),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(rgb(if held {
                                HELD
                            } else if on {
                                theme::TEXT_STRONG
                            } else {
                                theme::TEXT
                            }))
                            .child(s.subject),
                    )
                    .on_click(cx.listener(move |w, _, _, cx| w.show_question(id, cx)))
                    .into_any_element(),
            );
        }
        let h = viewport.height - px(120.);
        let dialog = self
            .question_frame(a, "questions-dialog", cx)
            .w(px(DIALOG_W).min(viewport.width - px(40.)))
            .max_h(h)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(20.))
                    .h(px(50.))
                    .border_b_1()
                    .border_color(rgb(RULE))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(theme::ui(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_STRONG))
                                    .child("Questions"),
                            )
                            .child(badge::chip(list.len())),
                    )
                    .child(close_button("close-questions", cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("question-list")
                            .w(px(LIST_W))
                            .flex_none()
                            .overflow_y_scroll()
                            .py(px(10.))
                            .border_r_1()
                            .border_color(rgb(RULE))
                            .children(rows),
                    )
                    .child(
                        div()
                            .id("question-scroll")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .p(px(20.))
                            .child(self.question_panel(a, q, cx)),
                    ),
            );
        Some(backdrop("questions-overlay", dialog.into_any_element(), cx))
    }
}
