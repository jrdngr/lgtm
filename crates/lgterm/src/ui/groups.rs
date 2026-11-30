//! Groups in the sidebar: a card around the group's spaces, under a header with its name.
//! Folded, the header shows its spaces' badges and the worst status of the agents in them.
//! In the narrow sidebar, a card around the badges, or one badge in the spaces' colors.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, div,
    px, rgb,
};

use super::menu::For;
use super::rename::Target;
use super::space_drag::{self, DragsSpace};
use super::{Workspace, badge};
use crate::model::{GroupId, SpaceId};
use crate::theme;

impl Workspace {
    /// The status worst off among the agents in a group's spaces.
    fn group_status(&self, spaces: &[SpaceId]) -> Option<AnyElement> {
        let terms = spaces
            .iter()
            .filter_map(|&s| self.model.find_space(s))
            .flat_map(|s| s.terms());
        self.agents.worst(terms).map(|s| self.mark(s))
    }

    pub(super) fn group_card(&self, g: GroupId, first: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(group) = self.model.find_group(g) else {
            return div().into_any_element();
        };
        let name = group.name.clone();
        let spaces = self.model.group_spaces(g);
        let folded = self.collapsed.contains(&g.0);
        let hover = SharedString::from(format!("group-card-{}", g.0));
        let chevron = div()
            .id(("group-fold", g.0))
            .w(px(12.))
            .flex_none()
            .text_size(theme::ui(10.))
            .text_color(gpui::transparent_black())
            .group_hover(hover.clone(), |s| s.text_color(rgb(theme::ICON)))
            .child(if folded { "▸" } else { "▾" })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, _, win, cx| {
                if !w.collapsed.remove(&g.0) {
                    w.collapsed.insert(g.0);
                }
                if w.renaming().is_some() {
                    w.focus_current(win, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }));
        let stack = folded.then(|| {
            div()
                .flex()
                .flex_none()
                .ml(px(-2.))
                .children(spaces.iter().enumerate().filter_map(|(i, &s)| {
                    let space = self.model.find_space(s)?;
                    let label = self.space_label(space);
                    Some(
                        div()
                            .flex_none()
                            .rounded(px(7.))
                            .border_2()
                            .border_color(rgb(theme::GROUP))
                            .when(i > 0, |d| d.ml(px(-8.)))
                            .child(badge::badge(space.color, &label, None, theme::GROUP)),
                    )
                }))
        });
        let status = folded.then(|| self.group_status(&spaces)).flatten();
        let head = div()
            .id(("group-head", g.0))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(theme::ui(28.))
            .flex_none()
            .pl(px(4.))
            .pr(px(10.))
            .text_size(theme::ui(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme::TEXT_STRONG))
            .child(chevron)
            .children(stack)
            .child(self.row_label(Target::Group(g), name.clone(), cx))
            .children(status)
            .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                if ev.click_count() == 2 {
                    let text = w.model.find_group(g).map(|g| g.name.clone());
                    w.start_rename(Target::Group(g), text.unwrap_or_default(), window, cx);
                }
            }))
            .group_menu(g, cx)
            .map(|d| match spaces.first() {
                Some(&s) => d.drags_group(g, s, name),
                None => d,
            });
        let rows = (!folded).then(|| {
            spaces
                .iter()
                .filter_map(|&s| self.model.find_space(s))
                .flat_map(|space| self.space_block(space, false, cx))
                .collect::<Vec<_>>()
        });
        let card = div()
            .id(("group-card", g.0))
            .group(hover)
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .when(!first, |d| d.mt(px(6.)))
            // Out into the rows' margin, so the badges inside line up with the ones outside.
            .mx(px(-4.))
            .px(px(3.))
            .when(!folded, |d| d.pb(px(3.)))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(self.card_border(g, cx)))
            .bg(rgb(theme::GROUP))
            .when(self.dragged_group(cx) == Some(g), |d| d.opacity(0.35))
            .child(head)
            .children(rows.into_iter().flatten());
        space_drag::track_card(card, g, cx).into_any_element()
    }

    /// A group in the narrow sidebar: a card around its badges, or one badge in its spaces'
    /// colors when folded.
    pub(super) fn group_badges(&self, g: GroupId, cx: &mut Context<Self>) -> AnyElement {
        let spaces = self.model.group_spaces(g);
        let folded = self.collapsed.contains(&g.0);
        let label = self.model.find_group(g).map(|g| g.name.clone());
        let inner: Vec<AnyElement> = if folded {
            vec![self.quad(&spaces)]
        } else {
            spaces
                .iter()
                .filter_map(|&s| self.model.find_space(s))
                .map(|space| self.badge_row(space, theme::GROUP, cx))
                .collect()
        };
        let card = div()
            .id(("group-badges", g.0))
            .w(px(48.))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .py(px(6.))
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(self.card_border(g, cx)))
            .bg(rgb(theme::GROUP))
            .when(self.dragged_group(cx) == Some(g), |d| d.opacity(0.35))
            .children(inner)
            .group_menu(g, cx)
            .map(|d| match spaces.first() {
                Some(&s) => d.drags_group(g, s, label.unwrap_or_default()),
                None => d,
            });
        space_drag::track_card(card, g, cx).into_any_element()
    }

    /// One badge split into up to four of the spaces' colors, with their worst status.
    fn quad(&self, spaces: &[SpaceId]) -> AnyElement {
        let colors: Vec<u32> = spaces
            .iter()
            .filter_map(|&s| self.model.find_space(s))
            .take(4)
            .map(|s| theme::space_color(s.color))
            .collect();
        let cell = |i: usize| {
            div()
                .flex_1()
                .bg(rgb(colors.get(i).copied().unwrap_or(theme::GROUP)))
        };
        let row = |i: usize| {
            div()
                .flex_1()
                .flex()
                .gap(px(1.))
                .child(cell(i))
                .child(cell(i + 1))
        };
        let tile = div()
            .relative()
            .size(px(20.))
            .flex()
            .flex_col()
            .gap(px(1.))
            .rounded(px(5.))
            .overflow_hidden()
            .child(row(0))
            .child(row(2));
        let status = self.group_status(spaces);
        div()
            .relative()
            .w(px(36.))
            .h(theme::ui(32.))
            .flex()
            .items_center()
            .justify_center()
            .child(tile)
            .when_some(status, |d, mark| {
                d.child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .bottom(px(2.))
                        .size(px(11.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(theme::GROUP))
                        .child(mark),
                )
            })
            .into_any_element()
    }

    /// A card's border: the drop color while a space dragged over it would join it.
    fn card_border(&self, g: GroupId, cx: &mut Context<Self>) -> u32 {
        if self.drop_group(cx) == Some(g) {
            theme::FOCUS
        } else {
            theme::GROUP_BORDER
        }
    }
}

trait GroupMenu: Sized {
    /// Opens the group's menu on right click.
    fn group_menu(self, g: GroupId, cx: &mut Context<Workspace>) -> Self;
}

impl GroupMenu for Stateful<gpui::Div> {
    fn group_menu(self, g: GroupId, cx: &mut Context<Workspace>) -> Self {
        self.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                w.open_menu(For::Group(g), ev.position, window, cx)
            }),
        )
    }
}
