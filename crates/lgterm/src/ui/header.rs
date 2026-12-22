//! The window header's buttons: the sidebar toggle, then any others. Beside the traffic lights
//! when the sidebar is hidden, at the sidebar header's right edge when it's wide, and in rows
//! under the traffic lights when it shows only badges.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px, rgb, svg,
};

use super::Workspace;
use super::actions::{OpenQuestions, ToggleSidebar};
use super::waiting::question_chip;
use crate::theme;

const SIZE: f32 = 22.;
const GAP: f32 = 4.;

/// A header button showing `icon` in `color`.
pub(super) fn button(id: &'static str, icon: &'static str, color: u32) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .occlude()
        .cursor_pointer()
        .group(id)
        .hover(|s| s.bg(rgb(theme::ROW_HOVER)))
        .child(
            svg()
                .path(icon)
                .size(px(16.))
                .text_color(rgb(color))
                .group_hover(id, |s| s.text_color(rgb(theme::TEXT))),
        )
}

impl Workspace {
    fn header_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let icon = if self.sidebar {
            "ui/sidebar-open.svg"
        } else {
            "ui/sidebar-closed.svg"
        };
        let toggle = button("sidebar-toggle", icon, theme::TEXT_MUTED)
            .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx))
            .into_any_element();
        let mut buttons = vec![toggle];
        buttons.extend(self.update_button(cx));
        buttons.extend(self.questions_button());
        buttons
    }

    /// `Q 3` while any agent has questions waiting; opens the dialog with all of them.
    fn questions_button(&self) -> Option<AnyElement> {
        let n = self.agents.questions.len();
        (n > 0).then(|| {
            div()
                .id("all-questions-header")
                .h(px(SIZE))
                .flex_none()
                .flex()
                .items_center()
                .occlude()
                .cursor_pointer()
                .child(question_chip(&format!("Q {n}")))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenQuestions), cx))
                .into_any_element()
        })
    }

    /// The buttons in the badges-only sidebar, under the traffic lights, wrapping.
    pub(super) fn header_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(GAP))
            .px(px(8.))
            .pb(px(4.))
            .children(self.header_buttons(cx))
            .into_any_element()
    }

    /// The buttons in the title bar: right of the traffic lights when the sidebar is hidden,
    /// ending at the sidebar header's right edge when it's wide; none when the sidebar shows
    /// only badges, which holds them itself.
    pub(super) fn render_header_buttons(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.sidebar && self.sidebar_icons() {
            return None;
        }
        let mut buttons = self.header_buttons(cx);
        let row = div().absolute().top(px(12.)).flex().gap(px(GAP));
        let row = if self.sidebar {
            buttons.reverse();
            row.left_0().w(px(self.sidebar_width - 15.)).justify_end()
        } else {
            row.left(px(theme::TRAFFIC_X + theme::TRAFFIC_W + 2.))
        };
        let row = row.children(buttons);
        Some(row.into_any_element())
    }
}
