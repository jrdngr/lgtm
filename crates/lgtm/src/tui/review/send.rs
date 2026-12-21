//! Sending the open comments to an agent.

use lgtm_core::anchor::Side;

use super::{Outcome, Review};
use crate::tui::mention::lines;

impl Review {
    /// `space A`: sends every open comment, each with where its code is now.
    pub(super) fn send_comments(&mut self) -> Outcome {
        let open: Vec<String> = self
            .comments
            .iter()
            .filter(|(c, _)| !c.done)
            .map(|(c, at)| {
                let row = at.map(|(f, h, r)| &self.files[f].hunks[h].rows[r]);
                let line = row
                    .and_then(|r| match c.side {
                        Side::Old => r.old_line,
                        Side::New => r.new_line,
                    })
                    .unwrap_or(c.line);
                let first = c
                    .start
                    .as_ref()
                    .map_or(line, |(from, _)| (line + from).saturating_sub(c.line));
                let place = lines(&c.path, first as usize, line as usize);
                let old = match c.side {
                    Side::Old => " (removed, old version)",
                    Side::New => "",
                };
                let by = c
                    .author
                    .as_ref()
                    .map_or(String::new(), |a| format!(", from {a}"));
                format!("C{} {place}{old}{by}\n{}", c.number, c.body.trim_end())
            })
            .collect();
        if open.is_empty() {
            self.notice = Some("no open comments".into());
            return Outcome::None;
        }
        Outcome::Mention(format!(
            "Open review comments. After each one, run `lgtm agent review resolve` with its number.\n\n{}",
            open.join("\n\n")
        ))
    }
}

#[cfg(test)]
mod tests {
    use lgtm_core::store::AgentComment;

    use super::super::tests::review;
    use super::*;

    fn comment(number: i64, side: Side, line: u32, body: &str) -> AgentComment {
        AgentComment {
            id: number,
            number,
            path: "a.rs".into(),
            side,
            line,
            line_text: String::new(),
            start: None,
            body: body.into(),
            review: String::new(),
            created_at: 0,
            done: false,
            author: None,
        }
    }

    #[test]
    fn every_open_comment_is_sent_with_where_its_code_is_now() {
        let mut r = review();
        assert!(matches!(r.send_comments(), Outcome::None));
        assert_eq!(r.notice.as_deref(), Some("no open comments"));

        let range = AgentComment {
            start: Some((8, String::new())),
            ..comment(1, Side::New, 10, "too long\n")
        };
        let done = AgentComment {
            done: true,
            ..comment(2, Side::New, 1, "resolved")
        };
        let removed = AgentComment {
            author: Some("Codex".into()),
            ..comment(3, Side::Old, 7, "why?")
        };
        let new = r.files[0].hunks[0]
            .rows
            .iter()
            .position(|r| r.new_line.is_some())
            .unwrap();
        r.files[0].hunks[0].rows[new].new_line = Some(12);
        r.comments = vec![(range, Some((0, 0, new))), (done, None), (removed, None)];
        let Outcome::Mention(text) = r.send_comments() else {
            panic!("nothing sent")
        };
        let (_, comments) = text.split_once("\n\n").unwrap();
        assert_eq!(
            comments,
            "C1 a.rs:10-12\ntoo long\n\nC3 a.rs:7 (removed, old version), from Codex\nwhy?"
        );
    }
}
