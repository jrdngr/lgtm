//! The app as a whole: a real repo, keys and pastes in, and the screen that comes out.

use std::time::{Duration, Instant};

use lgtm_core::jj::test_support::{repo, write};
use lgtm_core::repo::Repo;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::Event;
use ratatui::layout::Rect;

use super::*;

struct Tui {
    app: App,
    rx: Receiver<Msg>,
    dir: tempfile::TempDir,
    left: bool,
}

/// How long to wait for the loaders before a test fails.
const PATIENCE: Duration = Duration::from_secs(20);

impl Tui {
    /// The app in a jj repo whose working copy adds `files`.
    fn new(files: &[(&str, &str)]) -> Self {
        Self::on(repo().0, files, true)
    }

    /// The app in a folder outside jj and git holding `files`.
    fn outside(files: &[(&str, &str)]) -> Self {
        Self::on(tempfile::tempdir().unwrap(), files, false)
    }

    fn on(dir: tempfile::TempDir, files: &[(&str, &str)], in_repo: bool) -> Self {
        for (path, text) in files {
            write(dir.path(), path, text);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let root = dir.path().canonicalize().unwrap();
        let loader = Loader::new(in_repo.then(|| Repo::open(&root)), tx).unwrap();
        Tui {
            app: App::new(&root, loader, None, None),
            rx,
            dir,
            left: false,
        }
    }

    /// Presses `keys`, written as in the editor's key tests.
    fn press(&mut self, keys: &str) {
        for key in crate::edit::spec::keys(keys) {
            self.send(Event::Key(key));
        }
    }

    fn send(&mut self, ev: Event) {
        self.left |= self.app.event(ev);
        self.screen();
    }

    /// The screen's text, once drawn, a line a row.
    fn screen(&mut self) -> String {
        let area = Rect::new(0, 0, 110, 30);
        let mut buf = Buffer::empty(area);
        self.app.draw(&mut Canvas::new(&mut buf, area));
        buf.content
            .chunks(area.width as usize)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect()
    }

    /// Takes what the loaders send until the screen shows `text`.
    fn wait(&mut self, text: &str) {
        let until = Instant::now() + PATIENCE;
        while !self.screen().contains(text) {
            assert!(Instant::now() < until, "no {text:?} in\n{}", self.screen());
            if let Ok(msg) = self.rx.recv_timeout(Duration::from_millis(20)) {
                self.app.message(msg);
            }
            self.app.tick();
        }
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap()
    }
}

/// The app with an unsaved edit to `a.txt`, then in the review.
fn unsaved_in_review() -> Tui {
    let mut t = Tui::new(&[("a.txt", "one\n")]);
    t.app.open_file("a.txt", 1);
    t.press("iedited <esc>");
    t.app.open(Target::Revset("@".into()));
    t.wait("+");
    t
}

#[test]
fn unsaved_edits_stop_every_way_out_of_the_review() {
    let mut t = unsaved_in_review();
    t.press(":q<ret>");
    assert!(!t.left);
    let screen = t.screen();
    assert!(screen.contains("unsaved: a.txt"), "{screen}");
    assert!(screen.contains("edited one"), "{screen}");

    let mut t = unsaved_in_review();
    let there = tempfile::tempdir().unwrap();
    t.app
        .drawer_outcome(drawer::Outcome::Workspace(there.path().to_path_buf()));
    assert!(t.app.switch_to.is_none());
    assert!(t.screen().contains("unsaved: a.txt"));

    let mut t = unsaved_in_review();
    t.press(":q!<ret>");
    assert!(t.left);
    assert_eq!(t.file("a.txt"), "one\n");
}

#[test]
fn a_paste_goes_where_keys_type_and_not_into_the_file_behind() {
    let mut t = Tui::new(&[("a.txt", "one\n")]);
    t.app.open_file("a.txt", 1);
    t.press(" j");
    t.wait("Describe");
    t.press("d");
    t.send(Event::Paste("pasted title\n".into()));
    assert!(t.screen().contains("Describe: pasted title"));
    assert!(t.app.buffers.unsaved().is_empty());

    t.press("<esc><esc>");
    t.app.open(Target::Revset("@".into()));
    t.wait("+");
    t.press(":");
    t.send(Event::Paste("review".into()));
    assert!(t.screen().contains(":review"));
    t.press("<esc>jjc");
    t.send(Event::Paste("two\nlines".into()));
    let screen = t.screen();
    assert!(
        screen.contains("two") && screen.contains("lines"),
        "{screen}"
    );
}

#[test]
fn outside_a_repo_the_editor_and_issues_run_and_revisions_say_there_are_none() {
    let mut t = Tui::outside(&[("a.txt", "one\n")]);
    t.app.open_file("a.txt", 1);
    t.wait("a.txt");
    t.press("<space>j");
    assert!(t.screen().contains("not in a jj or git repo"));
    t.press("ix<esc>:w<ret>");
    assert_eq!(t.file("a.txt"), "xone\n");
    lgtm_issues::folder::Folder::init(t.dir.path()).unwrap();
    t.press("<space>mi");
    assert_eq!(t.app.screen, Screen::Issues);
    t.press(":q<ret>");
    assert!(t.left);
}

#[test]
fn question_mark_shows_the_keys_over_issues_but_types_into_a_new_ones_title() {
    let mut t = Tui::new(&[]);
    lgtm_issues::folder::Folder::init(t.dir.path()).unwrap();
    t.press("<space>mi?");
    assert!(
        t.screen().contains("list a folded status"),
        "{}",
        t.screen()
    );
    t.press("<esc>nWhy?<ret>");
    assert!(t.screen().contains("Why?"));
    assert!(!t.screen().contains("list a folded status"));
}
