//! How a question looks: its decision line, subject, context, option cards and the answer box,
//! inside the frame the popover and the dialog share.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, rgb, rgba,
};

use lgterm_proto::qq::{Opt, Shape, Tag};

use super::Workspace;
use super::message_body::inline;
use super::questions::{
    Asking, CONTEXT, CloseQuestions, Draft, NextQuestion, PrevQuestion, SendAnswer,
};
use crate::agents::Question;
use crate::model::Tab;
use crate::theme;

pub(super) const RULE: u32 = 0x333333;
pub(super) const HELD: u32 = 0x6a6a6a;
const ORANGE: u32 = 0xdb8a3a;
const FUCHSIA: u32 = 0xc76bd6;

fn text(t: &str, size: f32, color: u32) -> gpui::Div {
    div()
        .text_size(theme::ui(size))
        .text_color(rgb(color))
        .child(inline(t, color))
}

fn tag(t: Tag) -> gpui::Div {
    let (label, c) = match t {
        Tag::Pro => ("PRO", theme::DONE),
        Tag::Con => ("CON", ORANGE),
        Tag::Risk => ("RISK", theme::DANGER),
    };
    div()
        .flex_none()
        .w(px(38.))
        .h(theme::ui(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(rgba(theme::tint(c, 0x26)))
        .text_size(theme::ui(9.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(c))
        .child(label)
}

fn number(n: usize, on: bool) -> gpui::Div {
    div()
        .flex_none()
        .min_w(px(22.))
        .h(theme::ui(22.))
        .px(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(if on { theme::FOCUS } else { theme::CARD_BORDER }))
        .bg(rgb(if on { theme::FOCUS } else { theme::WINDOW }))
        .text_size(theme::ui(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if on { 0xffffff } else { theme::TEXT }))
        .child(n.to_string())
}

fn pill(label: &str, bg: u32) -> gpui::Div {
    div()
        .flex_none()
        .px(px(7.))
        .h(theme::ui(20.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(rgb(bg))
        .text_size(theme::ui(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(label.to_owned())
}

fn bullet(t: &str) -> gpui::Div {
    div()
        .flex()
        .gap(px(8.))
        .child(
            div()
                .mt(theme::ui(7.))
                .size(px(4.))
                .flex_none()
                .rounded_full()
                .bg(rgb(theme::TEXT_MUTED)),
        )
        .child(div().flex_1().min_w_0().child(text(t, 13., theme::TEXT)))
}

/// The agent that asked: its space's color and its tab's name.
pub(super) fn agent(name: String, color: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .min_w_0()
        .child(
            div()
                .flex_none()
                .size(px(8.))
                .rounded(px(2.))
                .bg(rgb(color)),
        )
        .child(
            div()
                .text_size(theme::ui(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_STRONG))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(name),
        )
}

pub(super) fn close_button(id: &'static str, cx: &mut Context<Workspace>) -> impl IntoElement {
    div()
        .id(id)
        .ml(px(10.))
        .text_size(theme::ui(18.))
        .text_color(rgb(theme::TEXT_MUTED))
        .cursor_pointer()
        .child("×")
        .on_click(cx.listener(|w, _, window, cx| w.close_overlay(window, cx)))
}

impl Workspace {
    /// The asking agent's name and color, as it is now or as it was when it asked.
    pub(super) fn asker(&self, q: &Question) -> (String, u32) {
        let tab = Tab::Term(q.term);
        match self.model.space_of(tab) {
            Some(s) if self.terms.contains_key(&q.term) => {
                (self.term_label(tab), theme::space_color(s.color))
            }
            _ => (
                q.label.clone(),
                q.space
                    .as_ref()
                    .map_or(theme::ICON, |s| theme::space_color(s.color)),
            ),
        }
    }

    fn option_card(&self, o: &Opt, picked: bool, held: bool, cx: &mut Context<Self>) -> AnyElement {
        let n = o.n;
        div()
            .id(("option", n))
            .flex()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(if picked {
                theme::FOCUS
            } else {
                theme::CARD_BORDER
            }))
            .map(|d| {
                if picked {
                    d.bg(rgba(theme::tint(theme::FOCUS, 0x24)))
                } else {
                    d.bg(rgb(theme::CARD))
                }
            })
            .when(!held, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |w, _, _, cx| w.pick_option(n, cx)))
            })
            .child(number(n, picked))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(theme::ui(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(theme::TEXT_STRONG))
                                    .child(inline(&o.name, theme::TEXT_STRONG)),
                            )
                            .when(o.recommended, |d| {
                                d.child(
                                    div()
                                        .px(px(6.))
                                        .h(theme::ui(17.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(5.))
                                        .bg(rgba(theme::tint(theme::DONE, 0x26)))
                                        .text_size(theme::ui(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::DONE))
                                        .child("Recommended"),
                                )
                            }),
                    )
                    .children(o.means.iter().map(|m| text(m, 12.5, theme::TEXT_MUTED)))
                    .when(!o.tags.is_empty(), |d| {
                        d.child(div().flex().flex_col().gap(px(4.)).pt(px(3.)).children(
                            o.tags.iter().map(|(t, s)| {
                                div().flex().items_start().gap(px(8.)).child(tag(*t)).child(
                                    div().flex_1().min_w_0().child(text(s, 12.5, theme::TEXT)),
                                )
                            }),
                        ))
                    }),
            )
            .into_any_element()
    }

    /// The question: the decision before it, its subject, context, options and the
    /// recommendation.
    fn question_body(
        &self,
        s: &Shape,
        draft: &Draft,
        held: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .when_some(s.decided.as_ref(), |d, decided| {
                let (id, rest) = decided.split_once(':').unwrap_or((decided, ""));
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .text_size(theme::ui(12.))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(theme::DONE))
                                        .child(format!("✓ {id}")),
                                )
                                .child(div().flex_1().min_w_0().child(text(
                                    rest.trim(),
                                    12.,
                                    theme::TEXT_MUTED,
                                ))),
                        )
                        .children(s.effects.iter().map(|e| text(e, 12., theme::TEXT_MUTED))),
                )
            })
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(theme::ui(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(if held { HELD } else { theme::BLOCKED }))
                            .child(s.qid.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::ui(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::TEXT_STRONG))
                            .child(inline(&s.subject, theme::TEXT_STRONG)),
                    ),
            )
            .when(!s.context.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .children(s.context.iter().map(|c| bullet(c))),
                )
            })
            .child(
                div().flex().flex_col().gap(px(8.)).children(
                    s.options
                        .iter()
                        .map(|o| self.option_card(o, draft.pick == Some(o.n), held, cx)),
                ),
            )
            .when_some(s.recommendation.as_ref(), |d, r| {
                d.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(theme::ui(13.))
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::TEXT_STRONG))
                                .child("Recommendation:"),
                        )
                        .child(div().flex_1().min_w_0().child(text(r, 13., theme::TEXT))),
                )
            })
    }

    /// The box the answer is written in, and Send.
    fn answer_box(
        &self,
        a: &Asking,
        draft: &Draft,
        held: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let chip = match draft.pick {
            Some(n) => Some(pill(&format!("Option {n}"), theme::FOCUS)),
            None if !draft.text.trim().is_empty() => Some(pill("Reply", FUCHSIA)),
            None => None,
        };
        let ready = !held && (draft.pick.is_some() || !draft.text.trim().is_empty());
        div()
            .flex()
            .items_end()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(64.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(if ready { 0x4a4a4a } else { theme::CARD_BORDER }))
                    .bg(rgb(theme::WINDOW))
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .children(chip)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::ui(13.))
                            .text_color(rgb(theme::TEXT))
                            .child(a.input.clone()),
                    ),
            )
            .child(
                div()
                    .id("send-answer")
                    .flex_none()
                    .px(px(14.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .bg(rgb(if ready { theme::FOCUS } else { theme::CHIP }))
                    .text_size(theme::ui(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(if ready { 0xffffff } else { theme::TEXT_MUTED }))
                    .when(ready, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(|w, _, window, cx| w.send_answer(window, cx)))
                    })
                    .child("Send")
                    .child(
                        div()
                            .text_size(theme::ui(11.))
                            .text_color(rgba(if ready { 0xffffffb0 } else { 0x9b9b9b90 }))
                            .child("⌘↩"),
                    ),
            )
    }

    /// The shown question and its answer box.
    pub(super) fn question_panel(
        &self,
        a: &Asking,
        q: &Question,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let held = self.agents.held(q);
        let draft = self.drafts.get(&q.id).cloned().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(self.question_body(&q.shape(), &draft, held, cx))
            .child(self.answer_box(a, &draft, held, cx))
    }

    /// The keys the popover and dialog take before the text box: ⌥1-9 pick an option.
    fn question_keys(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.modifiers.alt
            && !k.modifiers.platform
            && !k.modifiers.control
            && let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=9).contains(n))
        {
            self.pick_option(n, cx);
            cx.stop_propagation();
        }
    }

    /// The dialog or popover frame: keyboard, focus and the question keys.
    pub(super) fn question_frame(
        &self,
        a: &Asking,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focus = a.focus.clone();
        div()
            .id(id)
            .key_context(CONTEXT)
            .track_focus(&a.focus)
            .capture_key_down(cx.listener(Self::question_keys))
            .on_action(cx.listener(|w, _: &SendAnswer, window, cx| w.send_answer(window, cx)))
            .on_action(cx.listener(|w, _: &PrevQuestion, _, cx| w.step_question(-1, cx)))
            .on_action(cx.listener(|w, _: &NextQuestion, _, cx| w.step_question(1, cx)))
            .on_action(cx.listener(|w, _: &CloseQuestions, window, cx| w.close_overlay(window, cx)))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !focus.contains_focused(window, cx) {
                    window.focus(&focus, cx);
                }
                cx.stop_propagation();
            })
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .rounded(px(12.))
            .shadow_lg()
            .flex()
            .flex_col()
    }
}
