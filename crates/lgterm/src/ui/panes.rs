//! The main area: the shown layout's slots, each empty or a space in its color holding a tree
//! of split cards with tabs.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, px, rgb, rgba,
};

use super::branch::{Kid, Owner};
use super::menu::For;
use super::space_drag::{self, DragsSpace};
use super::tab_drag::{self, DragsTab, TAB_STRIP};
use super::{MovesWindow, Workspace, badge, expand, folded, tip};
use crate::ipc::Place;
use crate::model::{Axis, Slot, SlotId, Space, Split, SplitId, Spot, Tab, Tree};
use crate::theme;

/// A space's title height.
pub(super) const SPACE_TITLE: f32 = 26.;
/// The tinted border around a space's splits.
const SPACE_PAD: f32 = 5.;

impl Workspace {
    pub(super) fn render_main(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.model.layout();
        let expanded = layout
            .expanded
            .and_then(|e| Some((layout.slot_of(e)?, self.model.find_space(e)?)));
        let body = match expanded {
            Some((slot, space)) => {
                let focused = slot == layout.focus;
                let el = self.space(space, slot, focused, cx);
                space_drag::track_slot(el, slot, cx).into_any_element()
            }
            None => self.slot_tree(&layout.slots, Owner::Layout(layout.id), vec![], cx),
        };
        let titlebar = div()
            .id("main-titlebar")
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(theme::TITLEBAR))
            .moves_window();
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .pt(px(if self.sidebar { 10. } else { theme::TITLEBAR }))
            .px(px(theme::GAP))
            .pb(px(theme::GAP))
            .child(titlebar)
            .child(body);
        space_drag::track_main(main, cx).into_any_element()
    }

    /// The slots.
    fn slot_tree(
        &self,
        t: &Tree<Slot>,
        owner: Owner,
        path: Vec<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match t {
            Tree::Leaf(slot) => {
                let focused = slot.id == self.model.layout().focus;
                let space = slot.space.and_then(|s| self.model.find_space(s));
                let el = match space {
                    Some(space) => self.space(space, slot.id, focused, cx),
                    None => self.empty_slot(slot.id, focused, cx),
                };
                space_drag::track_slot(el, slot.id, cx).into_any_element()
            }
            Tree::Branch { axis, children } => {
                let kids = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let mut path = path.clone();
                        path.push(i);
                        Kid {
                            index: i,
                            weight: c.weight,
                            fixed: None,
                            el: self.slot_tree(&c.tree, owner, path, cx),
                        }
                    })
                    .collect();
                self.branch(*axis, kids, owner, path, cx)
            }
        }
    }

    fn empty_slot(
        &self,
        slot: SlotId,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(("empty-slot", slot.0))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("empty-slot-title", slot.0))
                    .h(theme::ui(SPACE_TITLE))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(4.))
                    .child(expand::add(
                        ("add-space", slot.0),
                        cx.listener(move |w, _, window, cx| {
                            w.model.focus_slot(slot);
                            let _ = w.open(None, Place::Layout, None, &[], true, window, cx);
                        }),
                    ))
                    .child(div().flex_1())
                    .when(self.removable(slot), |d| {
                        d.child(expand::close(
                            ("close-slot", slot.0),
                            cx.listener(move |w, _, window, cx| {
                                w.confirm_remove_split(slot, window, cx)
                            }),
                        ))
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            w.open_menu(For::Slot(slot), ev.position, window, cx)
                        }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(rgb(theme::CARD))
                    .border_1()
                    .border_color(rgb(if focused {
                        theme::FOCUS
                    } else {
                        theme::CARD_BORDER
                    }))
                    .rounded(px(10.)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, window, cx| {
                    cx.stop_propagation();
                    w.apply(window, cx, |m| m.focus_slot(slot));
                }),
            )
    }

    /// A space in its color: a tinted title and background around its splits, brighter when
    /// focused.
    fn space(
        &self,
        space: &Space,
        slot: SlotId,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = self.space_label(space);
        let color = theme::space_color(space.color);
        let id = space.id;
        let expanded = self.model.layout().expanded == Some(id);
        let selected = self.selected.contains(&id);
        let magnet = self.model.layout().magnet == Some(slot);
        let group = format!("space-title-{}", id.0);
        let title = div()
            .id(("space-title", space.id.0))
            .h(theme::ui(SPACE_TITLE))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .rounded_t(px(12.))
            .bg(rgba(theme::tint(color, if focused { 0x66 } else { 0x33 })))
            .text_size(theme::ui(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(if focused {
                theme::TEXT_STRONG
            } else {
                theme::space_text(space.color)
            }))
            .when(selected, |d| d.border_2().border_color(rgb(color)))
            .group(group.clone())
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.modifiers.platform {
                        w.toggle_selected(id);
                        cx.notify();
                    } else {
                        w.selected.clear();
                        w.apply(window, cx, |m| m.show_space(id));
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    w.open_menu(For::Space(id, Some(slot)), ev.position, window, cx)
                }),
            )
            .map(|d| match self.space_number(id) {
                Some(n) => d.child(badge::chip(n)),
                None => d.child(div().text_size(theme::ui(11.)).child("⠿")),
            })
            .child(
                div()
                    .flex_initial()
                    .min_w_0()
                    .overflow_hidden()
                    .child(label.clone()),
            )
            .child(div().flex_1())
            .children(on_right(vec![
                (
                    magnet,
                    expand::magnet(
                        ("magnet", slot.0),
                        group.clone(),
                        magnet,
                        cx.listener(move |w, _, _, cx| {
                            w.model.toggle_magnet(slot);
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ),
                (
                    space.locked,
                    expand::lock(
                        ("lock-space", id.0),
                        group.clone(),
                        space.locked,
                        cx.listener(move |w, _, _, cx| {
                            if let Some(s) = w.model.find_space_mut(id) {
                                s.locked = !s.locked;
                            }
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ),
                (
                    expanded,
                    expand::button(
                        ("expand-space", id.0),
                        group,
                        expanded,
                        cx.listener(move |w, _, window, cx| {
                            w.apply(window, cx, |m| m.toggle_expand(id))
                        }),
                    )
                    .into_any_element(),
                ),
            ]))
            .drags_space(id, label);
        let focused_split = focused.then_some(space.focus);
        let zoomed = space.zoom.and_then(|z| space.splits.find(z));
        let splits = match zoomed {
            Some(split) => {
                let outline = (focused_split == Some(split.id)).then_some(space.color);
                self.card(split, outline, cx)
            }
            None => self.split_tree(
                &space.splits,
                space.color,
                focused_split,
                Owner::Space(space.id),
                vec![],
                cx,
            ),
        };
        div()
            .id(("space", space.id.0))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .relative()
            .rounded(px(12.))
            .bg(rgba(theme::tint(color, if focused { 0x38 } else { 0x1c })))
            .when(expanded, |d| d.border_2().border_color(rgb(color)))
            .when(self.dragged_space(cx) == Some(space.id), |d| {
                d.opacity(0.35)
            })
            .child(title)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .p(px(SPACE_PAD))
                    .child(splits),
            )
            .children(self.render_toasts(Some(id), cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn split_tree(
        &self,
        t: &Tree<Split>,
        color: usize,
        focused: Option<SplitId>,
        owner: Owner,
        path: Vec<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match t {
            Tree::Leaf(split) => {
                let outline = (Some(split.id) == focused).then_some(color);
                self.card(split, outline, cx)
            }
            Tree::Branch { axis, children } => {
                let mut kids: Vec<Kid> = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let open = c.tree.any(&|s: &Split| !s.collapsed);
                        let (fixed, el) = if open {
                            let mut path = path.clone();
                            path.push(i);
                            let el = self.split_tree(&c.tree, color, focused, owner, path, cx);
                            (None, el)
                        } else {
                            let at = (*axis, Spot::of(i, children.len()));
                            let (len, el) = self.folded(&c.tree.leaves(), at, cx);
                            (Some(len), el)
                        };
                        Kid {
                            index: i,
                            weight: c.weight,
                            fixed,
                            el,
                        }
                    })
                    .collect();
                if kids.len() == 1 {
                    return kids.pop().expect("one").el;
                }
                self.branch(*axis, kids, owner, path, cx)
            }
        }
    }

    /// A split's card; `outline` is the space color when it's the focused split.
    fn card(&self, split: &Split, outline: Option<usize>, cx: &mut Context<Self>) -> AnyElement {
        let split_id = split.id;
        let zoomed = self.model.spaces.iter().any(|s| s.zoom == Some(split_id));
        let numbered = outline.is_some() && self.held == super::Held::Ctrl;
        // Where it folds to; none when it's the last split shown in its space.
        let fold_to = self
            .model
            .spaces
            .iter()
            .find(|s| s.splits.contains(split_id))
            .and_then(|s| {
                s.splits
                    .fold_place(split_id, &|l: &Split| !l.collapsed && l.id != split_id)
            });
        self.fit_hidden(split, cx);
        let body = match split.tab() {
            Tab::Messages => Some(
                div()
                    .size_full()
                    .track_focus(&self.messages_focus)
                    .on_key_down(cx.listener(|w, ev: &KeyDownEvent, _, cx| {
                        if ev.keystroke.key == "escape" && w.messages_back(cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .child(self.render_messages(cx))
                    .into_any_element(),
            ),
            Tab::Term(t) => self.terms.get(&t).map(|t| {
                t.view
                    .clone()
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element()
            }),
        };
        let dragged = |tab: Tab| {
            if self.picked.contains(&tab) {
                self.picked.clone()
            } else {
                vec![tab]
            }
        };
        let whole = split.tabs.clone();
        let whole_label = self.drag_label(&whole);
        let tabs = split
            .tabs
            .iter()
            .enumerate()
            .map(|(i, &tab)| {
                let active = i == split.active;
                let picked = self.picked.contains(&tab);
                let key = match tab {
                    Tab::Term(t) => t.0,
                    Tab::Messages => 0,
                };
                tab_drag::track_pill(div().id(("tab", key)), tab, cx)
                    .drags_tabs(dragged(tab), self.drag_label(&dragged(tab)))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .h(theme::ui(26.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .text_size(theme::ui(12.5))
                    .whitespace_nowrap()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .text_color(rgb(theme::TEXT_MUTED))
                    .when(active, |d| {
                        d.bg(rgb(theme::TAB_ACTIVE))
                            .border_color(rgb(theme::CARD_BORDER))
                            .text_color(rgb(theme::TEXT_STRONG))
                    })
                    .when(picked, |d| {
                        d.border_color(rgb(theme::FOCUS))
                            .bg(rgba((theme::FOCUS << 8) | 0x2e))
                            .text_color(rgb(theme::TEXT_STRONG))
                    })
                    .when(numbered && i < 9, |d| {
                        d.child(badge::chip(i + 1).ml(px(-3.)))
                    })
                    .child(match tab {
                        Tab::Term(t) => self.tab_name(t, self.term_label(tab), cx),
                        Tab::Messages => self.term_label(tab).into_any_element(),
                    })
                    .children(
                        tab.term()
                            .and_then(|t| self.agents.shown(t))
                            .map(|s| self.mark(s)),
                    )
                    .children(tab.term().and_then(|t| self.waiting_mark(t, cx)))
                    .children(tab.term().and_then(|t| self.question_mark(t, true, cx)))
                    .when_some(tab.term().and_then(|t| self.agents.line(t)), |d, line| {
                        d.tooltip(tip::tip(line.to_owned()))
                    })
                    .when(active, |d| {
                        d.child(
                            div()
                                .id(("close", key))
                                .text_size(theme::ui(13.))
                                .text_color(rgb(theme::ICON))
                                .child("×")
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |w, _, window, cx| {
                                    cx.stop_propagation();
                                    w.close(tab, window, cx)
                                })),
                        )
                    })
                    .when_some(tab.term(), |d, t| {
                        d.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                w.open_menu(For::Tab(t), ev.position, window, cx)
                            }),
                        )
                    })
                    .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                        if ev.modifiers().platform {
                            w.toggle_pick(tab, cx);
                            return;
                        }
                        w.picked.clear();
                        w.model.focus_tab(tab);
                        w.focus_current(window, cx);
                    }))
            })
            .collect::<Vec<_>>();
        let plus = div()
            .id(("new-tab", split_id.0))
            .flex_none()
            .w(px(26.))
            .h(theme::ui(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(theme::ui(16.))
            .text_color(rgb(theme::ICON))
            .child("+")
            .on_click(cx.listener(move |w, _, window, cx| {
                w.model.focus_split(split_id);
                let _ = w.open(None, Place::Tab, None, &[], true, window, cx);
            }));
        let card = div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(theme::CARD))
            .map(|d| if zoomed { d.border_2() } else { d.border_1() })
            .border_color(rgb(outline.map_or(theme::CARD_BORDER, theme::space_color)))
            .rounded(px(10.))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, _, window, cx| {
                    cx.stop_propagation();
                    if w.model.split().map(|s| s.id) != Some(split_id) {
                        w.model.focus_split(split_id);
                        w.focus_current(window, cx);
                    }
                }),
            )
            .child(
                div()
                    .h(theme::ui(TAB_STRIP))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .px(px(6.))
                    .border_b_1()
                    .border_color(rgb(theme::TAB_STRIP_BORDER))
                    .group(format!("tab-bar-{}", split_id.0))
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                            w.open_menu(For::Tabs(split_id), ev.position, window, cx)
                        }),
                    )
                    .child(
                        div()
                            .id(("tabs", split_id.0))
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .overflow_x_scroll()
                            .track_scroll(&self.strips.scroll(split))
                            .on_scroll(cx.listener(move |w, _, _, _| {
                                w.strips.loosen(split_id);
                            }))
                            .children(tabs),
                    )
                    .child(plus)
                    .child(div().flex_1())
                    .child(grip(split_id, whole, whole_label))
                    .when_some(fold_to, |d, to| d.child(fold_button(split_id, to, cx)))
                    .child(expand::button(
                        ("zoom-split", split_id.0),
                        format!("tab-bar-{}", split_id.0),
                        zoomed,
                        cx.listener(move |w, _, window, cx| {
                            w.model.focus_split(split_id);
                            w.apply(window, cx, |m| m.toggle_zoom())
                        }),
                    )),
            )
            .child(div().flex_1().min_h_0().children(body));
        tab_drag::track_card(card, split_id, cx).into_any_element()
    }
}

/// The handle that drags a split's tabs together, shown while the pointer is over its tabs.
fn grip(split: SplitId, tabs: Vec<Tab>, label: String) -> impl IntoElement {
    div()
        .id(("pane-grip", split.0))
        .flex_none()
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .text_size(theme::ui(11.))
        .text_color(rgb(theme::ICON))
        .opacity(0.)
        .group_hover(format!("tab-bar-{}", split.0), |s| s.opacity(1.))
        .hover(|s| s.bg(rgb(theme::ROW_HOVER)).text_color(rgb(theme::TEXT)))
        .cursor_grab()
        .child("⠿")
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .drags_tabs(tabs, label)
}

/// The button that takes a split out of its space.
fn fold_button(split: SplitId, to: (Axis, Spot), cx: &mut Context<Workspace>) -> impl IntoElement {
    expand::fold(
        ("fold-split", split.0),
        folded::icon(to, false),
        format!("tab-bar-{}", split.0),
        cx.listener(move |w, _, window, cx| w.apply(window, cx, |m| m.fold(split))),
    )
}

/// Header buttons in their order, the ones that are on moved after the rest.
fn on_right(mut buttons: Vec<(bool, AnyElement)>) -> impl Iterator<Item = AnyElement> {
    buttons.sort_by_key(|(on, _)| *on);
    buttons.into_iter().map(|(_, b)| b)
}
