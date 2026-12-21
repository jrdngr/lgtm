//! The Messages tab: conversations between spaces on the left, the picked one on the right.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, canvas, div, px, rgb,
};

use super::convo::{self, Convo, Pair, Spaces};
use super::transcript::unread;
use crate::agents::Message;
use crate::model::{SpaceId, Tab, TermId};
use crate::theme;
use crate::ui::{Workspace, badge};

/// What the tab shows.
pub struct View {
    pub(super) spaces: Option<Spaces>,
    pub(super) pair: Option<Pair>,
    pub(super) menu: bool,
    /// A conversation is open, which covers the list when there's no room for both.
    open: bool,
    width: Rc<Cell<f32>>,
    scroll: ScrollHandle,
    /// The conversation, pair and message count shown last; the view goes to the end
    /// when they change.
    last: Cell<Option<(Spaces, Option<Pair>, usize)>>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            spaces: None,
            pair: None,
            menu: false,
            open: false,
            width: Rc::new(Cell::new(f32::MAX)),
            scroll: ScrollHandle::new(),
            last: Cell::new(None),
        }
    }
}

/// The conversations' width beside an open one.
const LIST: f32 = 240.;
/// The least room an open conversation gets beside the list.
const TRANSCRIPT: f32 = 320.;

fn narrow(width: f32) -> bool {
    width < LIST + TRANSCRIPT
}

impl View {
    /// Whether the tab has room for only one of the list and a conversation.
    pub(super) fn narrow(&self) -> bool {
        narrow(self.width.get())
    }
}

/// A terminal and its space.
#[derive(Clone)]
pub(super) struct Who {
    pub space: u64,
    pub name: String,
    pub color: usize,
    /// The terminal's tab name.
    pub label: String,
    /// The name it was given, if any.
    pub named: Option<String>,
}

/// Where terminals that left no trace of their space go.
const UNKNOWN: u64 = u64::MAX;

impl Workspace {
    /// Where `t`, one end of `m`, is: its space now, or the one `m` saw it in.
    fn who(&self, m: &Message, t: TermId) -> Who {
        let (label, named) = if self.terms.contains_key(&t) {
            (
                self.term_label(Tab::Term(t)),
                self.model.name(t).map(str::to_owned),
            )
        } else if m.from == Some(t) {
            (m.from_label.clone(), m.from_name.clone())
        } else {
            (m.to_label.clone(), m.to_name.clone())
        };
        let live = |space: &crate::model::Space| Who {
            space: space.id.0,
            name: self.space_label(space),
            color: space.color,
            label: label.clone(),
            named: named.clone(),
        };
        if let Some(s) = self.model.space_of(Tab::Term(t)) {
            return live(s);
        }
        let tag = if m.from == Some(t) {
            &m.from_space
        } else {
            &m.to_space
        };
        match tag {
            Some(tag) => match self.model.find_space(SpaceId(tag.id)) {
                Some(s) => live(s),
                None => Who {
                    space: tag.id,
                    name: tag.name.clone(),
                    color: tag.color,
                    label,
                    named,
                },
            },
            None => Who {
                space: UNKNOWN,
                name: "Closed".into(),
                color: 0,
                label,
                named,
            },
        }
    }

    /// Closes the agent menu, or goes from the conversation back to the list it covers. Returns
    /// whether there was either.
    pub(in crate::ui) fn messages_back(&mut self, cx: &mut Context<Self>) -> bool {
        let v = &mut self.messages_view;
        if v.menu {
            v.menu = false;
        } else if v.open && v.narrow() {
            v.open = false;
        } else {
            return false;
        }
        cx.notify();
        true
    }

    /// Records the tab's width, and draws again when that changes what there's room for.
    fn messages_width(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let width = self.messages_view.width.clone();
        let this = cx.entity().downgrade();
        canvas(
            move |bounds, _, cx| {
                let now = bounds.size.width.as_f32();
                if narrow(width.replace(now)) != narrow(now) {
                    cx.defer(move |cx| {
                        let _ = this.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    pub(in crate::ui) fn render_messages(&self, cx: &mut Context<Self>) -> AnyElement {
        let messages = &self.agents.messages;
        // Each terminal as its newest message saw it.
        let mut who: HashMap<TermId, Who> = HashMap::new();
        for m in messages.iter().rev() {
            for t in [convo::sender(m), m.to] {
                who.entry(t).or_insert_with(|| self.who(m, t));
            }
        }
        let space = |_: &Message, t: TermId| who[&t].space;
        let convos = convo::convos(messages, &space);
        let v = &self.messages_view;
        let Some(c) = convos
            .iter()
            .find(|c| Some(c.spaces) == v.spaces)
            .or(convos.first())
        else {
            return div().size_full().into_any_element();
        };
        let pair = v.pair.filter(|p| c.pairs.contains(p));
        let shown: Vec<(usize, &Message)> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| convo::spaces_of(m, &space) == c.spaces)
            .filter(|(_, m)| pair.is_none_or(|p| convo::pair_of(m) == p))
            .collect();
        let alone = v.narrow();
        if alone && !v.open {
            return div()
                .relative()
                .size_full()
                .child(self.messages_width(cx))
                .child(self.convo_list(&convos, None, &who, cx).size_full())
                .into_any_element();
        }
        let key = Some((c.spaces, pair, shown.len()));
        if v.last.replace(key) != key {
            v.scroll.scroll_to_bottom();
        }
        let seen: Vec<usize> = shown
            .iter()
            .filter(|(_, m)| !m.read)
            .map(|&(i, _)| i)
            .collect();
        if !seen.is_empty() {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = this.update(cx, |w, cx| {
                    for i in seen {
                        if let Some(m) = w.agents.messages.get_mut(i) {
                            m.read = true;
                        }
                    }
                    cx.notify();
                });
            });
        }
        let shown: Vec<&Message> = shown.into_iter().map(|(_, m)| m).collect();
        div()
            .relative()
            .size_full()
            .flex()
            .font_weight(FontWeight::NORMAL)
            .child(self.messages_width(cx))
            .when(!alone, |d| {
                d.child(
                    self.convo_list(&convos, Some(c.spaces), &who, cx)
                        .w(px(LIST))
                        .flex_none()
                        .h_full()
                        .border_r_1(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.convo_header(c, pair, &who, cx))
                    .child(
                        div()
                            .id("transcript")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&v.scroll)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(26.))
                                    .px(px(24.))
                                    .py(px(20.))
                                    .children(
                                        convo::runs(&shown)
                                            .iter()
                                            .map(|run| super::transcript::run(run, &who)),
                                    ),
                            ),
                    ),
            )
            .when(v.menu, |d| d.child(self.menu_backdrop(cx)))
            .into_any_element()
    }

    fn convo_list(
        &self,
        convos: &[Convo],
        picked: Option<Spaces>,
        who: &HashMap<TermId, Who>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let space = |id: u64| who.values().find(|w| w.space == id).cloned();
        div()
            .id("conversations")
            .overflow_y_scroll()
            .border_color(rgb(theme::ROW_RULE))
            .children(convos.iter().enumerate().map(|(i, c)| {
                let on = Some(c.spaces) == picked;
                let bold = c.unread > 0;
                let spaces = c.spaces;
                div()
                    .id(("conversation", i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(rgb(theme::ROW_RULE))
                    .text_size(theme::ui(13.))
                    .when(on, |d| d.bg(rgb(theme::ROW_SELECTED)))
                    .when(!on, |d| d.hover(|s| s.bg(rgb(theme::ROW_HOVER))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .children(space(c.spaces.0).map(|w| space_line(&w, bold)))
                            .when(c.spaces.0 != c.spaces.1, |d| {
                                d.children(space(c.spaces.1).map(|w| space_line(&w, bold)))
                            }),
                    )
                    .children(unread(c.unread))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        let v = &mut w.messages_view;
                        v.spaces = Some(spaces);
                        v.pair = None;
                        v.menu = false;
                        v.open = true;
                        cx.notify();
                    }))
            }))
    }
}

/// A space's badge and name, bold when it has unread messages.
pub(super) fn space_line(w: &Who, bold: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(badge::badge(w.color, &w.name, None, 0))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_color(rgb(if bold {
                    theme::TEXT_STRONG
                } else {
                    theme::TEXT
                }))
                .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(SharedString::from(w.name.clone())),
        )
}
