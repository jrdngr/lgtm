//! Runs wrapped at word breaks to fit a width.

use super::render::Run;
use crate::cols;

/// `runs` as lines of at most `avail` columns. Words wider than a line are cut across lines.
pub fn wrap(runs: impl Iterator<Item = Run>, avail: usize) -> Vec<Vec<Run>> {
    wrap_tagged(runs.map(|r| (r, ())), avail)
        .into_iter()
        .map(|line| line.into_iter().map(|(r, _)| r).collect())
        .collect()
}

/// `runs` wrapped as [`wrap`] does, each piece keeping its run's tag.
pub fn wrap_tagged<T: Clone>(
    runs: impl Iterator<Item = (Run, T)>,
    avail: usize,
) -> Vec<Vec<(Run, T)>> {
    let avail = avail.max(1);
    let mut out = vec![];
    let mut line: Vec<(Run, T)> = vec![];
    let mut used = 0;
    for word in words(runs) {
        let w: usize = word.iter().map(|(r, _)| r.width()).sum();
        let space = word.first().is_some_and(|(r, _)| r.text.starts_with(' '));
        if used + w > avail && used > 0 {
            out.push(std::mem::take(&mut line));
            used = 0;
        }
        for (mut run, tag) in word {
            if used == 0 && space {
                run.text = run.text.trim_start().to_string();
            }
            while used + run.width() > avail {
                let take = avail - used;
                let mut cut = cols::fit(&run.text, take).len();
                if cut == 0 && used == 0 {
                    // Not even one char fits a line: it goes on one anyway.
                    cut = run.text.chars().next().map_or(0, char::len_utf8);
                }
                let rest = run.text.split_off(cut);
                let head = std::mem::replace(&mut run.text, rest);
                line.push((
                    Run {
                        text: head,
                        ..run.clone()
                    },
                    tag.clone(),
                ));
                out.push(std::mem::take(&mut line));
                used = 0;
            }
            used += run.width();
            if !run.text.is_empty() {
                line.push((run, tag));
            }
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// Runs split into words, each a list of runs with the space before it.
fn words<T: Clone>(runs: impl Iterator<Item = (Run, T)>) -> Vec<Vec<(Run, T)>> {
    let mut out: Vec<Vec<(Run, T)>> = vec![vec![]];
    // Whether the word being read has more than spaces, in this run or one before.
    let mut has_text = false;
    for (run, tag) in runs {
        let mut piece = String::new();
        for ch in run.text.chars() {
            if ch == ' ' && has_text {
                if !piece.is_empty() {
                    out.last_mut().unwrap().push((
                        Run {
                            text: std::mem::take(&mut piece),
                            ..run.clone()
                        },
                        tag.clone(),
                    ));
                }
                out.push(vec![]);
                has_text = false;
            }
            has_text |= ch != ' ';
            piece.push(ch);
        }
        if !piece.is_empty() {
            out.last_mut()
                .unwrap()
                .push((Run { text: piece, ..run }, tag));
        }
    }
    out.retain(|w| !w.is_empty());
    out
}
