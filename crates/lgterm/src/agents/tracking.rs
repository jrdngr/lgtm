//! What agents keep beyond their status: the line each shows about its work, and who waits
//! for each message to go in.

use lgterm_proto::Reply;

use super::Agents;
use super::messages::{Re, first_line};
use crate::model::TermId;

/// Most characters of an agent's status line kept.
const LINE_CHARS: usize = 200;

impl Agents {
    /// What the agent in `term` last said it's doing.
    pub fn line(&self, term: TermId) -> Option<&str> {
        self.lines.get(&term).map(String::as_str)
    }

    /// Sets or, with nothing to say, clears `term`'s status line.
    pub fn set_line(&mut self, term: TermId, line: &str) {
        let line: String = line.trim().chars().take(LINE_CHARS).collect();
        if line.is_empty() {
            self.lines.remove(&term);
        } else {
            self.lines.insert(term, line);
        }
        self.changed = true;
    }

    /// The number the next message gets.
    pub fn next_id(&self) -> u64 {
        let messages = self.messages.iter().map(|m| m.id);
        let questions = self.questions.iter().map(|q| q.id);
        messages.chain(questions).max().unwrap_or(0) + 1
    }

    /// Message `id`, as a reply points to it.
    pub fn re(&self, id: u64) -> Option<Re> {
        let m = self.messages.iter().find(|m| m.id == id && id != 0)?;
        Some(Re {
            id,
            line: first_line(&m.text),
        })
    }

    /// Answers once message `id` goes in, or is dropped because its agent left.
    pub fn wait_delivery(&mut self, id: u64, reply: async_channel::Sender<Reply>) {
        match self.messages.iter().find(|m| m.id == id) {
            Some(m) if m.queued => {
                self.deliveries.retain(|(_, r)| !r.is_closed());
                self.deliveries.push((id, reply));
            }
            Some(m) => {
                let _ = reply.try_send(Reply::Ok(outcome(id, m.dropped)));
            }
            None => {
                let _ = reply.try_send(Reply::Err(format!("no message #{id}")));
            }
        }
    }

    /// Tells whoever waits on message `id` that it went in or was dropped.
    pub(super) fn settled(&mut self, id: u64, dropped: bool) {
        self.deliveries.retain(|(i, reply)| {
            if *i != id {
                return !reply.is_closed();
            }
            let _ = reply.try_send(Reply::Ok(outcome(id, dropped)));
            false
        });
    }
}

fn outcome(id: u64, dropped: bool) -> String {
    let word = if dropped { "dropped" } else { "delivered" };
    format!("{word} #{id}")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{AWAY, T, message, stop};
    use super::*;

    #[test]
    fn a_sender_waiting_on_a_queued_message_hears_when_it_goes_in() {
        let mut a = Agents::default();
        stop_then_work(&mut a);
        let mut m = message("first");
        m.id = a.next_id();
        a.send(m, &AWAY).unwrap();
        let (tx, rx) = async_channel::unbounded();
        a.wait_delivery(1, tx);
        assert!(rx.try_recv().is_err());
        stop(&mut a);
        assert_eq!(rx.try_recv(), Ok(Reply::Ok("delivered #1".into())));
        let (tx, rx) = async_channel::unbounded();
        a.wait_delivery(1, tx);
        assert_eq!(rx.try_recv(), Ok(Reply::Ok("delivered #1".into())));
    }

    #[test]
    fn a_message_whose_agent_leaves_is_dropped_for_its_waiters() {
        let mut a = Agents::default();
        stop_then_work(&mut a);
        let mut m = message("first");
        m.id = 7;
        a.send(m, &AWAY).unwrap();
        let (tx, rx) = async_channel::unbounded();
        a.wait_delivery(7, tx);
        a.closed(T);
        assert_eq!(rx.try_recv(), Ok(Reply::Ok("dropped #7".into())));
    }

    #[test]
    fn status_lines_clear_when_empty_and_when_the_agent_goes() {
        let mut a = Agents::default();
        a.set_line(T, "  phase 2: running  ");
        assert_eq!(a.line(T), Some("phase 2: running"));
        a.set_line(T, " ");
        assert_eq!(a.line(T), None);
        a.set_line(T, "phase 3");
        a.closed(T);
        assert_eq!(a.line(T), None);
    }

    fn stop_then_work(a: &mut Agents) {
        stop(a);
        a.hook(
            T,
            &serde_json::json!({"hook_event_name": "UserPromptSubmit"}),
            &AWAY,
        );
    }
}
