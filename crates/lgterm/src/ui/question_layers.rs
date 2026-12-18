//! The two places questions show: the popover hanging under an asking tab, paging through
//! that agent's questions, and the Questions dialog with every agent's.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, rgb, svg,
};

use super::Workspace;
use super::badge;
use super::overlay::{Overlay, backdrop};
use super::question_view::{HELD, RULE, agent, close_button};
use crate::theme;

const POPOVER_W: f32 = 600.;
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
        match a.term {
            Some(term) => {
                let list = self.asked(Some(term));
                let at = list.iter().position(|p| p.id == q.id).unwrap_or(0);
                let (name, color) = self.asker(q);
                let w = px(POPOVER_W).min(viewport.width - px(16.));
                let (left, top) = match a.at {
                    Some(at) => (at.x.min(viewport.width - w - px(8.)).max(px(8.)), at.y),
                    None => ((viewport.width - w) / 2., px(60.)),
                };
                let arrow = |id: &'static str, glyph: &'static str, on: bool, by: isize| {
                    div()
                        .id(id)
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .text_size(theme::ui(14.))
                        .text_color(rgb(if on { theme::TEXT } else { 0x555555 }))
                        .when(on, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(rgb(theme::ROW_HOVER)))
                                .on_click(cx.listener(move |w, _, _, cx| w.step_question(by, cx)))
                        })
                        .child(glyph)
                };
                let all = div()
                    .id("all-questions")
                    .size(px(24.))
                    .mr(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .group("all-questions")
                    .hover(|s| s.bg(rgb(theme::ROW_HOVER)))
                    .child(
                        svg()
                            .path("ui/questions.svg")
                            .size(px(14.))
                            .text_color(rgb(theme::ICON))
                            .group_hover("all-questions", |s| s.text_color(rgb(theme::TEXT))),
                    )
                    .on_click(cx.listener(|w, _, window, cx| {
                        w.close_overlay(window, cx);
                        w.open_questions(None, None, window, cx);
                    }));
                let prev = arrow("prev-question", "‹", at > 0, -1);
                let next = arrow("next-question", "›", at + 1 < list.len(), 1);
                let card = self
                    .question_frame(a, "question-popover", cx)
                    .absolute()
                    .top(top)
                    .left(left)
                    .w(w)
                    .max_h(viewport.height - top - px(12.))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(18.))
                            .h(px(44.))
                            .border_b_1()
                            .border_color(rgb(RULE))
                            .child(agent(name, color))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .child(all)
                                    .child(prev)
                                    .child(
                                        div()
                                            .px(px(4.))
                                            .text_size(theme::ui(12.))
                                            .text_color(rgb(theme::TEXT_MUTED))
                                            .child(format!("{} of {}", at + 1, list.len())),
                                    )
                                    .child(next)
                                    .child(close_button("close-questions", cx)),
                            ),
                    )
                    .child(
                        div()
                            .id("question-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(18.))
                            .child(self.question_panel(a, q, cx)),
                    );
                Some(
                    div()
                        .id("question-layer")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|w, _, window, cx| w.close_overlay(window, cx)),
                        )
                        .child(card)
                        .into_any_element(),
                )
            }
            None => {
                let list = self.asked(None);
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
    }
}
