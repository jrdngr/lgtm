//! Sending messages between agents, and the Messages tab that lists them.

mod convo;
mod transcript;
mod view;

pub use view::View;

use gpui::{Context, Window};

use super::Workspace;
use crate::agents::Message;
use crate::agents::messages::clock;
use crate::agents::messages::{Re, SpaceTag};
use crate::model::{Tab, TermId};

impl Workspace {
    /// Sends `text` to the agent in `to`, answering message `re`, and returns its number.
    pub(super) fn send_message(
        &mut self,
        from: Option<TermId>,
        to: TermId,
        text: String,
        re: Option<Re>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let id = self.agents.next_id();
        let message = Message {
            time: clock(),
            from,
            from_label: from
                .map(|f| self.term_label(Tab::Term(f)))
                .unwrap_or_default(),
            to,
            to_label: self.term_label(Tab::Term(to)),
            text,
            queued: true,
            dropped: false,
            read: from.is_none(),
            from_space: from.and_then(|f| self.space_tag(f)),
            to_space: self.space_tag(to),
            from_name: from.and_then(|f| self.model.name(f).map(str::to_owned)),
            to_name: self.model.name(to).map(str::to_owned),
            id,
            re,
        };
        self.with_agents(window, cx, |a, env| a.send(message, env))?;
        Ok(id)
    }
}

impl Workspace {
    /// `t`'s space as it is now, kept with a message for after it closes.
    pub(super) fn space_tag(&self, t: TermId) -> Option<SpaceTag> {
        let s = self.model.space_of(Tab::Term(t))?;
        Some(SpaceTag {
            id: s.id.0,
            name: self.space_label(s),
            color: s.color,
        })
    }
}
