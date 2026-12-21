//! Questions agents ask the user in the qq shape, and the answers that go back to them.

use lgterm_proto::IssueQuestion;
use lgterm_proto::qq::{Response, Shape, parse, read};
use serde::{Deserialize, Serialize};

use super::Agents;
use super::messages::SpaceTag;
use crate::model::TermId;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// Its number, from the same series as messages.
    pub id: u64,
    /// The terminal that asked, which gets the answer.
    pub term: TermId,
    /// The asking tab's name and space when it asked.
    pub label: String,
    pub space: Option<SpaceTag>,
    /// Local time asked, as HH:MM.
    pub time: String,
    pub text: String,
    /// Held until this question of the same terminal is answered.
    pub after: Option<u64>,
    /// The issue that holds it, which gets the answer too.
    #[serde(default)]
    pub issue: Option<IssueQuestion>,
}

impl Question {
    pub fn shape(&self) -> Shape {
        read(&self.text)
    }

    /// `Q3 — Subject`, as a reply to it shows.
    pub fn title(&self) -> String {
        let s = self.shape();
        format!("{} — {}", s.qid, s.subject)
    }
}

/// What the agent that asked `q` reads: the answer, the questions it still has waiting, and
/// `q` itself, so the answer stands alone after any amount of work.
pub fn answer_text(q: &Question, response: &Response, waiting: &[(String, u64)]) -> String {
    let shape = q.shape();
    let title = format!("{} — {}", shape.qid, shape.subject);
    let mut out = match response {
        Response::Pick { option, notes } => {
            let name = shape
                .options
                .iter()
                .find(|o| o.n == *option)
                .map(|o| format!(", {}", o.name))
                .unwrap_or_default();
            let mut s = format!("Answer to {title}: option {option}{name}.");
            if !notes.trim().is_empty() {
                s += &format!("\nNotes: {}", notes.trim());
            }
            s
        }
        Response::Reply(text) => format!(
            "Reply to {title}, instead of an option. {qid} is closed; rethink it with this and \
             ask a new question if you still need one:\n{}",
            text.trim(),
            qid = shape.qid,
        ),
    };
    if !waiting.is_empty() {
        let list: Vec<String> = waiting
            .iter()
            .map(|(qid, id)| format!("{qid} (#{id})"))
            .collect();
        out += &format!("\nStill waiting: {}.", list.join(", "));
    }
    out += &format!(
        "\n\n--- #{id}, asked by you ({label}, {term}) at {time} ---\n{text}",
        id = q.id,
        label = q.label,
        term = q.term,
        time = q.time,
        text = q.text.trim_end(),
    );
    out
}

impl Agents {
    /// Takes a question from the agent in `q.term`. Refuses one not in the qq shape, or held
    /// for a question that isn't one of that terminal's. An issue's can go without options,
    /// and asked again it takes the old one's place.
    pub fn ask(&mut self, mut q: Question) -> Result<u64, String> {
        if let Some(at) = &q.issue {
            q.after = at
                .after
                .as_deref()
                .and_then(|qid| self.in_issue(at, qid))
                .map(|p| p.id);
        } else {
            parse(&q.text)?;
        }
        if let Some(after) = q.after
            && !self
                .questions
                .iter()
                .any(|p| p.id == after && p.term == q.term)
        {
            return Err(format!("#{after} isn't one of your open questions"));
        }
        q.id = self.next_id();
        let id = q.id;
        let old = q
            .issue
            .as_ref()
            .and_then(|at| self.in_issue(at, &at.qid))
            .map(|old| old.id);
        if let Some(old) = old {
            self.questions.retain(|p| p.id != old);
            for p in self.questions.iter_mut().filter(|p| p.after == Some(old)) {
                p.after = Some(id);
            }
        }
        self.questions.push(q);
        self.changed = true;
        Ok(id)
    }

    /// Question `qid` of the issue `at` is in.
    fn in_issue(&self, at: &IssueQuestion, qid: &str) -> Option<&Question> {
        self.questions.iter().find(|q| {
            q.issue
                .as_ref()
                .is_some_and(|i| i.folder == at.folder && i.issue == at.issue && i.qid == qid)
        })
    }

    /// Withdraws question `id`, which `term` asked. Questions held for it aren't any more.
    pub fn cancel(&mut self, term: TermId, id: u64) -> Result<(), String> {
        let before = self.questions.len();
        self.questions.retain(|q| !(q.id == id && q.term == term));
        if self.questions.len() == before {
            return Err(format!("#{id} isn't one of your open questions"));
        }
        self.release(id);
        self.changed = true;
        Ok(())
    }

    /// Questions held for `id` stop being held.
    fn release(&mut self, id: u64) {
        for q in self.questions.iter_mut().filter(|q| q.after == Some(id)) {
            q.after = None;
        }
    }

    /// The questions `term` has open, oldest first.
    pub fn questions_of(&self, term: TermId) -> Vec<&Question> {
        self.questions.iter().filter(|q| q.term == term).collect()
    }

    /// Whether `q` waits for another question to be answered.
    pub fn held(&self, q: &Question) -> bool {
        q.after
            .is_some_and(|a| self.questions.iter().any(|p| p.id == a))
    }

    /// Whether `term` has a question the user can answer now.
    pub fn has_answerable(&self, term: TermId) -> bool {
        self.questions
            .iter()
            .any(|q| q.term == term && !self.held(q))
    }

    /// Takes question `id` out as answered, with the message the asking agent gets.
    pub fn answer(&mut self, id: u64, response: &Response) -> Result<(Question, String), String> {
        let q = self
            .questions
            .iter()
            .find(|q| q.id == id)
            .ok_or(format!("no question #{id}"))?;
        if self.held(q) {
            return Err(format!("#{id} waits for another question first"));
        }
        if let Response::Pick { option, .. } = response
            && !q.shape().options.iter().any(|o| o.n == *option)
        {
            return Err(format!("#{id} has no option {option}"));
        }
        if matches!(response, Response::Reply(t) if t.trim().is_empty()) {
            return Err("the reply is empty".into());
        }
        let q = q.clone();
        let waiting: Vec<(String, u64)> = self
            .questions
            .iter()
            .filter(|p| p.term == q.term && p.id != id)
            .map(|p| (p.shape().qid, p.id))
            .collect();
        let text = answer_text(&q, response, &waiting);
        Ok((q, text))
    }

    /// Drops question `id` once its answer is on its way.
    pub fn answered(&mut self, id: u64) {
        self.questions.retain(|q| q.id != id);
        self.release(id);
        self.changed = true;
    }

    /// Takes `term`'s questions out, as it closes.
    pub fn take_questions(&mut self, term: TermId) -> Vec<Question> {
        let (gone, kept) = std::mem::take(&mut self.questions)
            .into_iter()
            .partition(|q| q.term == term);
        self.questions = kept;
        self.changed = true;
        gone
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const Q: &str = "✅ Q2: Middleware owns the redirect

- Q5 rewritten: no guards.

Question 3 of 4
Q3 — Where an expired session goes

Context:

- `/account` sends a stale cookie to `/login`,
  which sends it back.
- The iOS app reads 401 bodies.

Options:

1. `/login?next=<path>` (recommended)
   Back to login, then where they were.
   - Pro: one code path
   - Con: no reason shown
2. 401 and a login sheet
   The client shows a sheet.
   - Risk: every client has to handle it

Recommendation: option 1. It fixes the loop
in one place.
";

    pub(in crate::agents) fn question(id: u64, term: u64, after: Option<u64>) -> Question {
        Question {
            id,
            term: TermId(term),
            label: "auth-fixer".into(),
            space: None,
            time: "14:02".into(),
            text: Q.into(),
            after,
            issue: None,
        }
    }

    fn in_issue(qid: &str, after: Option<&str>) -> Question {
        Question {
            text: format!("{qid} — Login loops\n\nWhere?"),
            issue: Some(IssueQuestion {
                folder: "/issues".into(),
                issue: 4,
                qid: qid.into(),
                after: after.map(Into::into),
            }),
            ..question(0, 3, None)
        }
    }

    #[test]
    fn an_issues_question_needs_no_options_and_asked_again_takes_its_own_place() {
        let mut a = Agents::default();
        let first = a.ask(in_issue("Q1", None)).unwrap();
        let second = a.ask(in_issue("Q2", Some("Q1"))).unwrap();
        let again = a.ask(in_issue("Q1", None)).unwrap();
        let open: Vec<_> = a.questions.iter().map(|q| (q.id, q.after)).collect();
        assert_eq!(open, [(second, Some(again)), (again, None)]);
        assert_ne!(first, again);
        let mut plain = in_issue("Q1", None);
        plain.issue = None;
        assert!(a.ask(plain).is_err());
    }

    #[test]
    fn an_answer_names_the_option_and_carries_the_whole_question() {
        let q = question(57, 3, None);
        let pick = Response::Pick {
            option: 1,
            notes: "keep it short".into(),
        };
        let text = answer_text(&q, &pick, &[("Q4".into(), 58)]);
        assert!(text.starts_with(
            "Answer to Q3 — Where an expired session goes: option 1, `/login?next=<path>`.\n\
             Notes: keep it short\nStill waiting: Q4 (#58).\n\n\
             --- #57, asked by you (auth-fixer, t3) at 14:02 ---\n✅ Q2:"
        ));
        assert!(text.ends_with("in one place."));
        let reply = answer_text(&q, &Response::Reply("Neither.".into()), &[]);
        assert!(reply.starts_with(
            "Reply to Q3 — Where an expired session goes, instead of an option. Q3 is closed"
        ));
        assert!(reply.contains(":\nNeither.\n\n--- #57"));
    }

    #[test]
    fn held_questions_wait_for_theirs_and_are_freed_when_it_goes() {
        let mut a = Agents::default();
        let first = a.ask(question(0, 3, None)).unwrap();
        let second = a.ask(question(0, 3, Some(first))).unwrap();
        assert!(a.ask(question(0, 4, Some(first))).is_err());
        let held = a.questions.iter().find(|q| q.id == second).unwrap();
        assert!(a.held(held));
        assert!(a.answer(second, &Response::Reply("x".into())).is_err());
        let (_, text) = a
            .answer(
                first,
                &Response::Pick {
                    option: 2,
                    notes: String::new(),
                },
            )
            .unwrap();
        assert!(text.contains(&format!("Still waiting: Q3 (#{second}).")));
        a.answered(first);
        let freed = a.questions.iter().find(|q| q.id == second).unwrap();
        assert!(!a.held(freed));
        assert!(
            a.answer(
                second,
                &Response::Pick {
                    option: 9,
                    notes: String::new()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn question_ids_come_from_the_message_series() {
        let mut a = Agents::default();
        let first = a.ask(question(0, 3, None)).unwrap();
        assert_eq!(a.next_id(), first + 1);
        a.cancel(TermId(3), first).unwrap();
        assert!(a.cancel(TermId(3), first).is_err());
    }
}
