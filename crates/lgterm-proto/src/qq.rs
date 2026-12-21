//! A question's text read as the qq shape: the last decision, the subject, context, options
//! with their pros, cons and risks, and the recommendation.

/// A question's text, read as the qq shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// The decision before this one, like `Q2: Middleware owns the redirect`.
    pub decided: Option<String>,
    /// What that decision did to other questions, one line each.
    pub effects: Vec<String>,
    /// `Question 3 of 4`.
    pub progress: Option<String>,
    pub qid: String,
    pub subject: String,
    pub context: Vec<String>,
    pub options: Vec<Opt>,
    pub recommendation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opt {
    pub n: usize,
    pub name: String,
    pub recommended: bool,
    pub means: Vec<String>,
    pub tags: Vec<(Tag, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Pro,
    Con,
    Risk,
}

/// How the user answered: an option with notes, or words instead.
#[derive(Clone, Debug, PartialEq)]
pub enum Response {
    Pick { option: usize, notes: String },
    Reply(String),
}

/// `Q3 — Subject`, with an em dash or a plain one.
fn header(line: &str) -> Option<(String, String)> {
    let (id, subject) = line.split_once(" — ").or_else(|| line.split_once(" - "))?;
    let id = id.trim();
    let digits = id.strip_prefix('Q')?;
    (digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_alphanumeric())
        && !subject.trim().is_empty())
    .then(|| (id.to_owned(), subject.trim().to_owned()))
}

/// `2. Name` at the left edge: its number and the rest.
pub fn numbered(line: &str) -> Option<(usize, &str)> {
    let (n, rest) = line.split_once(". ")?;
    let n = n.parse().ok()?;
    (!rest.trim().is_empty()).then_some((n, rest))
}

fn tag(bullet: &str) -> Option<(Tag, String)> {
    [("Pro:", Tag::Pro), ("Con:", Tag::Con), ("Risk:", Tag::Risk)]
        .into_iter()
        .find_map(|(label, tag)| {
            bullet
                .strip_prefix(label)
                .map(|rest| (tag, rest.trim().to_owned()))
        })
}

#[derive(PartialEq)]
enum Section {
    Context,
    Options,
    Recommendation,
}

/// Reads `text` as a qq question. Refuses one without a `Qn — subject` line or numbered
/// options under `Options:`.
pub fn parse(text: &str) -> Result<Shape, String> {
    let shape = read(text);
    if shape.qid.is_empty() {
        return Err("the question needs a `Q<n> — <subject>` line".into());
    }
    if shape.options.is_empty() {
        return Err("the question needs numbered options under `Options:`".into());
    }
    Ok(shape)
}

/// Reads what there is of the qq shape in `text`. Without a `Qn — subject` line, the id and
/// subject are empty and all of it is the question's body.
pub fn read(text: &str) -> Shape {
    let lines: Vec<&str> = text.lines().collect();
    let found = lines
        .iter()
        .enumerate()
        .find_map(|(i, l)| Some((i, header(l.trim())?)));
    let (before, body) = match &found {
        Some((at, _)) => (&lines[..*at], &lines[at + 1..]),
        None => (&lines[..0], &lines[..]),
    };
    let (qid, subject) = found.map(|(_, h)| h).unwrap_or_default();
    let mut shape = Shape {
        qid,
        subject,
        ..Shape::default()
    };
    for line in before {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("- ") {
            shape.effects.push(rest.to_owned());
        } else if t.starts_with("Question ") && t.contains(" of ") {
            shape.progress = Some(t.to_owned());
        } else if !t.is_empty() {
            let t = t.trim_start_matches('✅').trim();
            shape.decided = Some(t.to_owned());
        }
    }
    let mut section = Section::Context;
    for line in body {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        match t {
            "Context:" => {
                section = Section::Context;
                continue;
            }
            "Options:" => {
                section = Section::Options;
                continue;
            }
            _ => {}
        }
        if let Some(rest) = t.strip_prefix("Recommendation:") {
            section = Section::Recommendation;
            shape.recommendation = Some(rest.trim().to_owned());
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        match section {
            Section::Context => {
                let bullet = t.strip_prefix("- ");
                match (bullet, shape.context.last_mut()) {
                    (None, Some(last)) if indented => {
                        last.push(' ');
                        last.push_str(t);
                    }
                    _ => shape.context.push(bullet.unwrap_or(t).to_owned()),
                }
            }
            Section::Options => match numbered(t).filter(|_| !indented) {
                Some((n, rest)) => {
                    let recommended = rest.contains("(recommended)");
                    shape.options.push(Opt {
                        n,
                        name: rest.replace("(recommended)", "").trim().to_owned(),
                        recommended,
                        ..Opt::default()
                    });
                }
                None => {
                    let Some(opt) = shape.options.last_mut() else {
                        shape.context.push(t.to_owned());
                        continue;
                    };
                    let bullet = t.strip_prefix("- ");
                    match bullet.and_then(tag) {
                        Some(tagged) => opt.tags.push(tagged),
                        None => opt.means.push(bullet.unwrap_or(t).to_owned()),
                    }
                }
            },
            Section::Recommendation => {
                let r = shape.recommendation.get_or_insert_default();
                if !r.is_empty() {
                    r.push(' ');
                }
                r.push_str(t);
            }
        }
    }
    shape
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn a_qq_question_reads_into_its_parts() {
        let s = parse(Q).unwrap();
        assert_eq!(
            s.decided.as_deref(),
            Some("Q2: Middleware owns the redirect")
        );
        assert_eq!(s.effects, ["Q5 rewritten: no guards."]);
        assert_eq!(s.progress.as_deref(), Some("Question 3 of 4"));
        assert_eq!(
            (s.qid.as_str(), s.subject.as_str()),
            ("Q3", "Where an expired session goes")
        );
        assert_eq!(
            s.context,
            [
                "`/account` sends a stale cookie to `/login`, which sends it back.",
                "The iOS app reads 401 bodies."
            ]
        );
        assert_eq!(s.options.len(), 2);
        let one = &s.options[0];
        assert_eq!((one.n, one.name.as_str()), (1, "`/login?next=<path>`"));
        assert!(one.recommended && !s.options[1].recommended);
        assert_eq!(one.means, ["Back to login, then where they were."]);
        assert_eq!(
            one.tags,
            [
                (Tag::Pro, "one code path".to_string()),
                (Tag::Con, "no reason shown".to_string())
            ]
        );
        assert_eq!(s.options[1].tags[0].0, Tag::Risk);
        assert_eq!(
            s.recommendation.as_deref(),
            Some("option 1. It fixes the loop in one place.")
        );
    }

    #[test]
    fn a_question_without_a_subject_line_or_options_is_refused() {
        assert!(parse("Where should it go?\n\nOptions:\n\n1. Here\n").is_err());
        assert!(parse("Q1 — Where it goes\n\nContext:\n\n- loops\n").is_err());
        assert!(parse("Q1 - Where it goes\n\nOptions:\n\n1. Here\n").is_ok());
    }

    #[test]
    fn text_without_a_subject_line_still_gives_its_context_and_options() {
        let s = read("Where should it go?\n\nOptions:\n\n1. Here (recommended)\n2. There\n");
        assert_eq!((s.qid.as_str(), s.subject.as_str()), ("", ""));
        assert_eq!(s.context, ["Where should it go?"]);
        let names: Vec<_> = s.options.iter().map(|o| (o.n, o.name.as_str())).collect();
        assert_eq!(names, [(1, "Here"), (2, "There")]);
        assert!(read("1. not under options").options.is_empty());
    }
}
