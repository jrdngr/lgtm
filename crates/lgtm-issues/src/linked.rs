//! Issues' questions shown in lgterm: asking one there, recording its answer in the issue, and
//! telling when it's been answered somewhere else.

use anyhow::{Context, Result, bail};
use lgterm_proto::qq::{Response, read};
use lgterm_proto::{IssueQuestion, Request};

use crate::folder::Folder;
use crate::issue::{Asked, Entry, Issue, Kind, qid_of};
use crate::ops::{self, Delivery};

/// Question `qid` of issue `id` as lgterm takes it, asked from `term`. One without a
/// `Qn — subject` line gets one with the issue's title.
pub(crate) fn request(folder: &Folder, id: u32, qid: &str, term: String) -> Result<Request> {
    let issue = folder.get(id)?;
    let qid = qid_of(qid).unwrap_or_else(|| qid.to_owned());
    let (entry, _) = find(&issue, &qid).with_context(|| format!("#{id} has no {qid}"))?;
    let after = match &entry.kind {
        Kind::Question { after, .. } => after.clone(),
        _ => None,
    };
    let mut text = entry.text.clone();
    if read(&text).qid.is_empty() {
        text = format!("{qid} — {}\n\n{text}", issue.title);
    }
    Ok(Request::Ask {
        term,
        text,
        after: None,
        issue: Some(IssueQuestion {
            folder: folder.root.clone(),
            issue: id,
            qid,
            after,
        }),
    })
}

fn find<'a>(issue: &'a Issue, qid: &str) -> Option<(&'a Entry, Asked)> {
    issue
        .questions()
        .into_iter()
        .find(|(q, _)| q.qid() == Some(qid))
}

/// Records the answer in the issue, and says what to send to which terminal. Refuses a
/// question that's been answered.
pub fn answer(q: &IssueQuestion, who: &str, response: &Response) -> Result<Option<Delivery>> {
    if !is_open(q) {
        bail!("{} of issue #{} is already answered", q.qid, q.issue);
    }
    let folder = Folder::open(&q.folder)?;
    ops::answer(&folder, q.issue, &q.qid, who, response)
}

/// Whether the question still needs an answer. One whose issue is gone doesn't.
pub fn is_open(q: &IssueQuestion) -> bool {
    let folder = Folder {
        root: q.folder.clone(),
    };
    // An issue changing status is in neither folder for a moment, so nothing can be moving it.
    let Ok(_lock) = folder.lock() else {
        return false;
    };
    if folder.path(q.issue).is_err() {
        return false;
    }
    match folder.get(q.issue) {
        Ok(i) => find(&i, &q.qid).is_some_and(|(_, asked)| asked != Asked::Answered),
        // A file someone is halfway through editing.
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(text: &str) -> (tempfile::TempDir, Folder, IssueQuestion, String) {
        let dir = tempfile::tempdir().unwrap();
        let folder = Folder::init(dir.path()).unwrap();
        let (id, _) = ops::file(&folder, "Login loops", "", "a", None, vec![]).unwrap();
        ops::ask(&folder, id, "q1", None, "a", Some("t3".into()), text).unwrap();
        let Request::Ask {
            text,
            issue: Some(q),
            ..
        } = request(&folder, id, "q1", "t3".into()).unwrap()
        else {
            panic!("not an ask");
        };
        (dir, folder, q, text)
    }

    #[test]
    fn a_question_without_a_subject_line_is_titled_by_its_issue() {
        let (_dir, _, q, text) = setup("Where?");
        assert_eq!(q.qid, "Q1");
        assert_eq!(text, "Q1 — Login loops\n\nWhere?");
        let (_dir, _, _, text) = setup("Q1 — Which page\n\nOptions:\n\n1. /login");
        assert!(text.starts_with("Q1 — Which page\n"), "{text}");
    }

    #[test]
    fn an_answer_goes_in_the_issue_once_and_closes_the_question() {
        let (_dir, folder, q, _) = setup("Options:\n\n1. /login");
        assert!(is_open(&q));
        let pick = Response::Pick {
            option: 1,
            notes: String::new(),
        };
        let sent = answer(&q, "jordan", &pick).unwrap().unwrap();
        assert_eq!(sent.to, "t3");
        assert!(!is_open(&q));
        assert!(answer(&q, "jordan", &pick).is_err());
        let issue = folder.get(q.issue).unwrap();
        assert_eq!(issue.answer_to("Q1").unwrap().text, "1");
    }

    #[test]
    fn a_question_whose_issue_is_gone_is_closed() {
        let (_dir, folder, q, _) = setup("Where?");
        std::fs::remove_file(folder.path(q.issue).unwrap()).unwrap();
        assert!(!is_open(&q));
    }
}
