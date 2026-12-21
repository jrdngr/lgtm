//! Searching the text of the repo's files for a string or a regex, on a thread of its own so
//! typing never waits for it. Files are read once, and what's found comes in as it's found.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};

/// Files bigger than this aren't searched.
const MAX_FILE: u64 = 16 << 20;
/// How often a running search hands over what it found.
const BATCH: Duration = Duration::from_millis(30);
/// The longest a pick waits for a search's first lines.
const PATIENCE: Duration = Duration::from_secs(2);

struct Source {
    path: String,
    text: String,
}

/// A line that matches: its file, its number from 0, and the match's bytes in the file.
#[derive(Clone)]
pub struct Found {
    source: Arc<Source>,
    line: u32,
    start: u32,
    end: u32,
}

impl Found {
    pub fn path(&self) -> &str {
        &self.source.path
    }

    pub fn line(&self) -> u32 {
        self.line
    }

    /// The line without its indent, and the match's chars in it.
    pub fn text(&self) -> (&str, std::ops::Range<usize>) {
        let text = &self.source.text;
        let (start, end) = (self.start as usize, self.end as usize);
        let from = text[..start].rfind('\n').map_or(0, |i| i + 1);
        let line = text[from..].lines().next().unwrap_or("");
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let char_at = |byte: usize| {
            let at = byte.saturating_sub(from + indent).min(trimmed.len());
            trimmed[..at].chars().count()
        };
        (trimmed, char_at(start)..char_at(end))
    }
}

enum Job {
    /// Search these files from here on.
    Files(Vec<String>),
    /// Look for this, as search number `.0`.
    Find(u64, Regex),
}

struct Answer {
    search: u64,
    found: Vec<Found>,
    done: bool,
}

pub struct Search {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    /// The number of the last search asked for, which stops the ones before.
    latest: Arc<AtomicU64>,
    /// What's found: by the last search, or by the one before until the last finds something
    /// or is done.
    found: Vec<Found>,
    /// Whether the last search has yet to find something or finish.
    waiting: bool,
    /// Why the regex typed isn't one.
    pub error: Option<String>,
}

impl Search {
    /// A search of `files` under `root`.
    pub fn new(root: &Path, files: Vec<String>) -> Self {
        let (jobs, inbox) = channel();
        let (outbox, answers) = channel();
        let latest = Arc::new(AtomicU64::new(0));
        let worker = Worker {
            root: root.to_path_buf(),
            files,
            read: 0,
            texts: HashMap::new(),
            latest: latest.clone(),
            outbox,
        };
        std::thread::spawn(move || worker.run(&inbox));
        Self {
            jobs,
            answers,
            latest,
            found: vec![],
            waiting: false,
            error: None,
        }
    }

    pub fn set_files(&self, files: Vec<String>) {
        let _ = self.jobs.send(Job::Files(files));
    }

    /// Looks for `query`, a regex when `regex`, matching case only when it has a capital.
    pub fn find(&mut self, query: &str, regex: bool) {
        let n = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        self.error = None;
        self.waiting = false;
        if query.is_empty() {
            self.found.clear();
            return;
        }
        let pattern = match regex {
            true => query.to_string(),
            false => regex::escape(query),
        };
        let built = RegexBuilder::new(&pattern)
            .case_insensitive(!has_capital(query, regex))
            .multi_line(true)
            .crlf(true)
            .build();
        match built {
            Ok(re) => {
                self.waiting = self.jobs.send(Job::Find(n, re)).is_ok();
            }
            Err(e) => {
                self.found.clear();
                self.error = Some(reason(&e));
            }
        }
    }

    /// Takes what came in, and returns the lines found so far.
    pub fn found(&mut self) -> &[Found] {
        while let Ok(a) = self.answers.try_recv() {
            self.take(a);
        }
        &self.found
    }

    /// Waits until what's found is the last search's.
    pub fn settle(&mut self) {
        let until = Instant::now() + PATIENCE;
        while self.waiting {
            match self
                .answers
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(a) => self.take(a),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn take(&mut self, a: Answer) {
        if a.search != self.latest.load(Ordering::Relaxed) {
            return;
        }
        if self.waiting && (a.done || !a.found.is_empty()) {
            self.waiting = false;
            self.found.clear();
        }
        self.found.extend(a.found);
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.latest.store(u64::MAX, Ordering::Relaxed);
    }
}

/// Whether `query` has a capital, leaving out a regex's escapes like `\S`.
fn has_capital(query: &str, regex: bool) -> bool {
    let mut escaped = false;
    query.chars().any(|c| {
        let was = escaped;
        escaped = regex && c == '\\' && !was;
        c.is_uppercase() && !was
    })
}

/// The last line of a regex's error, which says what's wrong.
fn reason(e: &regex::Error) -> String {
    let text = e.to_string();
    let last = text.lines().last().unwrap_or_default();
    last.trim_start_matches("error: ").to_string()
}

struct Worker {
    root: PathBuf,
    files: Vec<String>,
    /// How many of `files` are read ahead of a search.
    read: usize,
    /// The text of each file read, or none for one that isn't text.
    texts: HashMap<String, Option<Arc<Source>>>,
    latest: Arc<AtomicU64>,
    outbox: Sender<Answer>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Job>) {
        loop {
            let job = match inbox.try_recv() {
                Ok(job) => job,
                Err(TryRecvError::Empty) if self.read < self.files.len() => {
                    self.text(self.read);
                    self.read += 1;
                    continue;
                }
                Err(TryRecvError::Empty) => match inbox.recv() {
                    Ok(job) => job,
                    Err(_) => return,
                },
                Err(TryRecvError::Disconnected) => return,
            };
            match job {
                Job::Files(files) => {
                    self.files = files;
                    self.read = 0;
                }
                Job::Find(n, re) => self.find(n, &re),
            }
        }
    }

    /// The text of file `i`, read the first time.
    fn text(&mut self, i: usize) -> Option<Arc<Source>> {
        let path = &self.files[i];
        if let Some(text) = self.texts.get(path) {
            return text.clone();
        }
        let full = self.root.join(path);
        let text = std::fs::metadata(&full)
            .ok()
            .filter(|m| m.len() <= MAX_FILE)
            .and_then(|_| super::peek::read_text(&full, MAX_FILE))
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|text| {
                Arc::new(Source {
                    path: path.clone(),
                    text,
                })
            });
        self.texts.insert(path.clone(), text.clone());
        text
    }

    /// Sends each line that matches `re`, until another search is asked for.
    fn find(&mut self, n: u64, re: &Regex) {
        let mut found = Vec::new();
        let mut sent = Instant::now();
        let outbox = self.outbox.clone();
        let send = |found: &mut Vec<Found>, done| {
            let found = std::mem::take(found);
            let _ = outbox.send(Answer {
                search: n,
                found,
                done,
            });
        };
        for i in 0..self.files.len() {
            if self.latest.load(Ordering::Relaxed) != n {
                return;
            }
            if let Some(source) = self.text(i) {
                matches(&source, re, &mut found);
            }
            if sent.elapsed() >= BATCH && !found.is_empty() {
                send(&mut found, false);
                sent = Instant::now();
            }
        }
        send(&mut found, true);
    }
}

/// Adds the lines of `source` matching `re` to `out`, each with its first match.
fn matches(source: &Arc<Source>, re: &Regex, out: &mut Vec<Found>) {
    let text = &source.text;
    let (mut line, mut counted, mut from) = (0, 0, 0);
    while let Some(m) = re.find_at(text, from) {
        let start = m.start();
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        line += text[counted..start].matches('\n').count();
        counted = start;
        if m.is_empty() {
            // Matching nothing isn't worth a line, but later in the line may match something.
            let Some(next) = text[start..].chars().next() else {
                return;
            };
            from = start + next.len_utf8();
            continue;
        }
        out.push(Found {
            source: source.clone(),
            line: line as u32,
            start: start as u32,
            end: m.end().min(end) as u32,
        });
        from = end + 1;
        if from > text.len() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, query: &str, regex: bool) -> Vec<(u32, String)> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), text).unwrap();
        let mut s = Search::new(dir.path(), vec!["a".into()]);
        s.find(query, regex);
        s.settle();
        assert_eq!(s.error, None);
        s.found()
            .iter()
            .map(|f| {
                let (text, hit) = f.text();
                let hit = text.chars().skip(hit.start).take(hit.len()).collect();
                (f.line(), hit)
            })
            .collect()
    }

    #[test]
    fn a_line_shows_once_with_its_first_match_which_ends_with_the_line() {
        let text = "é one one\r\n\n  two\none";
        let one = |n| (n, "one".to_string());
        assert_eq!(lines(text, "one", false), [one(0), one(3)]);
        assert_eq!(lines(text, "one$", true), [one(0), one(3)]);
        assert_eq!(lines(text, r"two\s+one", true), [(2, "two".into())]);
        assert_eq!(lines(text, "w*", true), [(2, "w".into())]);
        assert!(lines(text, "o.e", false).is_empty());
    }

    #[test]
    fn a_capital_matches_case_but_an_escape_does_not() {
        let text = "Foo\nfoo\n";
        assert_eq!(lines(text, "Foo", false).len(), 1);
        assert_eq!(lines(text, r"foo\W", true).len(), 2);
    }

    #[test]
    fn a_broken_regex_says_why() {
        let mut s = Search::new(Path::new("."), vec![]);
        s.find("a(", true);
        assert_eq!(s.error.as_deref(), Some("unclosed group"));
        s.find("a(", false);
        assert_eq!(s.error, None);
    }

    #[test]
    fn every_line_is_found() {
        assert_eq!(lines(&"x\n".repeat(20_000), "x", false).len(), 20_000);
    }
}
