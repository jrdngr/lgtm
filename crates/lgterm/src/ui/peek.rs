//! Hovering a space's badge in the badges-only sidebar shows the space's row and its agents
//! beside the sidebar, as the full sidebar lists them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, anchored, canvas, deferred, div, point, px, rgb,
};

use super::Workspace;
use crate::model::SpaceId;
use crate::theme;

/// How long the list stays up after the pointer leaves its badge, to cross over to it.
const CLOSE_AFTER: Duration = Duration::from_millis(250);
/// Space around the rows inside the list.
const PAD: f32 = 4.;

#[derive(Default)]
pub(super) struct Peek {
    space: Option<SpaceId>,
    /// Counts hover changes, so a close only goes through if none came after it.
    serial: u64,
    /// Where each badge was last drawn.
    badges: Rc<RefCell<HashMap<SpaceId, Bounds<Pixels>>>>,
}

impl Workspace {
    /// Fills a badge to record where it's drawn.
    pub(super) fn track_badge(&self, id: SpaceId) -> AnyElement {
        let badges = self.peek.badges.clone();
        canvas(
            move |bounds, _, _| {
                badges.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    pub(super) fn hover_badge(&mut self, id: SpaceId, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.peek.serial += 1;
            self.peek.space = Some(id);
            cx.notify();
        } else {
            self.close_peek_soon(cx);
        }
    }

    fn hover_peek(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.peek.serial += 1;
        } else {
            self.close_peek_soon(cx);
        }
    }

    fn close_peek_soon(&mut self, cx: &mut Context<Self>) {
        self.peek.serial += 1;
        let serial = self.peek.serial;
        cx.spawn(async move |w, cx| {
            cx.background_executor().timer(CLOSE_AFTER).await;
            let _ = w.update(cx, |w, cx| {
                if w.peek.serial == serial && w.peek.space.take().is_some() {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The hovered badge's space and its agents, level with the badge.
    pub(super) fn render_peek(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.sidebar || !self.sidebar_icons() || self.overlay.is_some() || cx.has_active_drag()
        {
            return None;
        }
        let id = self.peek.space?;
        let space = self.model.find_space(id)?;
        let badge = *self.peek.badges.borrow().get(&id)?;
        let row = theme::ui(28.);
        let at = point(
            px(self.sidebar_width + 2.),
            badge.center().y - row / 2. - px(PAD),
        );
        let list = div()
            .id("peek")
            .occlude()
            .w(px(theme::SIDEBAR_WIDTH - 16.))
            .p(px(PAD))
            .flex()
            .flex_col()
            .gap(px(1.))
            .rounded(px(8.))
            .bg(rgb(theme::SIDEBAR))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .shadow_lg()
            .on_hover(cx.listener(|w, hovered: &bool, _, cx| w.hover_peek(*hovered, cx)))
            .child(self.space_row(space, false, false, cx))
            .children(self.agent_rows(space, cx));
        Some(deferred(anchored().position(at).snap_to_window().child(list)).into_any_element())
    }
}
