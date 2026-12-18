//! Messages between agents: what they say, and what the receiver reads.

use serde::{Deserialize, Serialize};

use crate::model::TermId;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// Local time sent, as HH:MM.
    pub time: String,
    pub from: Option<TermId>,
    pub from_label: String,
    pub to: TermId,
    pub to_label: String,
    pub text: String,
    pub queued: bool,
    /// The agent it was queued for left before it could go in.
    #[serde(default)]
    pub dropped: bool,
    /// Seen by the user. Messages saved before this was kept count as seen.
    #[serde(default = "seen")]
    pub read: bool,
    /// The sender's and receiver's spaces when it was sent, for once they've closed.
    #[serde(default)]
    pub from_space: Option<SpaceTag>,
    #[serde(default)]
    pub to_space: Option<SpaceTag>,
    /// The sender's and receiver's names when it was sent, if they'd been named.
    #[serde(default)]
    pub from_name: Option<String>,
    #[serde(default)]
    pub to_name: Option<String>,
    /// Its number, which replies point to. Messages saved before numbering are 0.
    #[serde(default)]
    pub id: u64,
    /// The message it answers.
    #[serde(default)]
    pub re: Option<Re>,
}

/// The message a reply answers: its number and first line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Re {
    pub id: u64,
    pub line: String,
}

/// Most characters of a question shown with a reply to it.
const RE_CHARS: usize = 60;

/// The first line of `text`, cut short for showing with a reply.
pub fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if line.chars().count() <= RE_CHARS {
        return line.to_owned();
    }
    let cut: String = line.chars().take(RE_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// A space as it was: its id, name and color.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpaceTag {
    pub id: u64,
    pub name: String,
    pub color: usize,
}

fn seen() -> bool {
    true
}

/// The oldest messages are dropped past this many.
const KEEP: usize = 500;

/// The local time as HH:MM.
pub fn clock() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    // SAFETY: localtime_r only writes the struct it's given.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

/// Drops the oldest message past `KEEP`, sparing queued ones unless nothing else is left.
pub fn trim(messages: &mut Vec<Message>) {
    if messages.len() > KEEP {
        let i = messages.iter().position(|m| !m.queued).unwrap_or(0);
        messages.remove(i);
    }
}

/// What the receiving agent reads.
pub fn envelope(m: &Message) -> String {
    match m.from {
        Some(from) => {
            let re =
                m.re.as_ref()
                    .map(|r| format!(", re #{} \"{}\"", r.id, r.line))
                    .unwrap_or_default();
            format!(
                "[lgterm message #{id} from {from} · {label}{re}] {text}\n(Reply with: lgterm \
                 send {from} --re {id} \"...\")",
                id = m.id,
                label = m.from_label,
                text = m.text,
            )
        }
        None => match &m.re {
            Some(r) => format!(
                "[lgterm message #{id} from the user, re #{re} \"{line}\"] {text}",
                id = m.id,
                re = r.id,
                line = r.line,
                text = m.text,
            ),
            None => format!("[lgterm message] {}", m.text),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(from: Option<u64>) -> Message {
        Message {
            time: "14:31".into(),
            from: from.map(TermId),
            from_label: "Review keys".into(),
            to: TermId(5),
            to_label: "Modal bar".into(),
            text: "tests pass".into(),
            queued: true,
            dropped: false,
            read: false,
            from_space: None,
            to_space: None,
            from_name: None,
            to_name: None,
            id: 42,
            re: None,
        }
    }

    #[test]
    fn envelopes_say_who_to_reply_to_and_what_to_point_at() {
        let e = envelope(&message(Some(2)));
        assert!(e.starts_with("[lgterm message #42 from t2 · Review keys] tests pass"));
        assert!(e.contains("lgterm send t2 --re 42 \"...\""));
        assert_eq!(envelope(&message(None)), "[lgterm message] tests pass");
        let answer = Message {
            re: Some(Re {
                id: 41,
                line: "Q3 — Where it goes".into(),
            }),
            ..message(None)
        };
        assert_eq!(
            envelope(&answer),
            "[lgterm message #42 from the user, re #41 \"Q3 — Where it goes\"] tests pass"
        );
    }

    #[test]
    fn replies_arrive_with_the_question_they_answer() {
        let reply = Message {
            re: Some(Re {
                id: 41,
                line: first_line("\nWhich auth scheme?\nContext follows"),
            }),
            ..message(Some(2))
        };
        assert!(envelope(&reply).starts_with(
            "[lgterm message #42 from t2 · Review keys, re #41 \"Which auth scheme?\"] tests pass"
        ));
        let long = first_line(&"word ".repeat(30));
        assert!(long.ends_with('…') && long.chars().count() <= RE_CHARS + 1);
    }

    #[test]
    fn trimming_keeps_undelivered_messages() {
        let mut log = vec![message(Some(1))];
        log.extend((0..KEEP).map(|_| Message {
            queued: false,
            ..message(Some(2))
        }));
        trim(&mut log);
        assert_eq!(log.len(), KEEP);
        assert_eq!(log[0], message(Some(1)));

        let mut queued = vec![message(Some(1)); KEEP + 1];
        queued[1].text = "second".into();
        trim(&mut queued);
        assert_eq!((queued.len(), queued[0].text.as_str()), (KEEP, "second"));
    }

    #[test]
    fn the_clock_reads_hours_and_minutes() {
        let c = clock();
        assert_eq!(c.len(), 5);
        assert_eq!(&c[2..3], ":");
    }
}
