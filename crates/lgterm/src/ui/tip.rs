//! The text shown after hovering a badge in the badges-only sidebar, a folded strip's tab or
//! an agent.

use gpui::{
    AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    Window, div, px, rgb,
};

use super::Workspace;
use crate::model::TermId;
use crate::theme;

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .shadow_lg()
            .text_size(theme::ui(12.))
            .text_color(rgb(theme::TEXT))
            .child(self.0.clone())
    }
}

/// A tooltip builder showing `text`.
pub(super) fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

impl Workspace {
    /// An agent's terminal number, with what it last said it's doing; nothing for a plain
    /// terminal.
    pub(super) fn agent_tip(&self, term: TermId) -> Option<String> {
        self.agents.get(term)?;
        Some(match self.agents.line(term) {
            Some(line) => format!("{term}\n{line}"),
            None => term.to_string(),
        })
    }
}
