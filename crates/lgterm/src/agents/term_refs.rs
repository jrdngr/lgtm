//! Terminal ids, like `t406`, written in text meant for the user.

use crate::model::TermId;

/// Every `t<n>` in `text` that stands as a word of its own, in order, without repeats.
pub fn term_ids(text: &str) -> Vec<TermId> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('t') {
        let before = rest[..at].chars().next_back();
        let tail = &rest[at + 1..];
        let digits = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let after = tail[digits..].chars().next();
        if digits > 0
            && !before.is_some_and(word)
            && !after.is_some_and(word)
            && let Some(id) = TermId::parse(&tail[..digits])
            && !ids.contains(&id)
        {
            ids.push(id);
        }
        rest = &tail[digits..];
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ids_that_stand_alone() {
        let text = "Flag it to t406, then ask (t7) and t406 again.";
        assert_eq!(term_ids(text), [TermId(406), TermId(7)]);
    }

    #[test]
    fn skips_ids_inside_other_words() {
        assert_eq!(term_ids("at406 t40a t_3 st5 t"), []);
    }
}
