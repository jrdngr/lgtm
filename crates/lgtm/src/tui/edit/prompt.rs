//! The line along the bottom: `:` commands, `/` searches, the patterns `s` and `S` take, and
//! new files' paths.

use lgtm_tui_kit::input::{Edit, History, Input};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::cmdline::{self, Completing};
use super::{Editor, Outcome};
use crate::edit::buffer::Sel;

/// Which line is being typed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Command,
    Search,
    /// A pattern to select the matches of inside the selections, or to split them on.
    Matches {
        split: bool,
    },
    /// Whether to write over the file the line holds: y, or anything else for no.
    Overwrite,
    /// A new file's path from the root, starting at the sidebar's folder.
    New,
    /// Where to move the tree's file or folder, from the root.
    Move,
    /// The new name of the symbol at the cursor.
    Rename,
    /// Whether to delete the file or folder the line holds: y, or anything else for no.
    Delete,
}

impl Line {
    /// Whether it's a pattern to search for: those share their history.
    fn pattern(self) -> bool {
        matches!(self, Line::Search | Line::Matches { .. })
    }

    /// Whether it asks for y or n.
    fn asks(self) -> bool {
        matches!(self, Line::Overwrite | Line::Delete)
    }
}

pub struct Prompt {
    pub line: Line,
    pub input: Input,
    /// The path in the tree it's about.
    pub about: String,
    /// The selections and the view's first line and column before a pattern, which its
    /// matches show in place of as it's typed, and which Esc brings back.
    pub before: Option<(Sel, Vec<Sel>, (usize, usize))>,
    /// Where Up and Down are in the history.
    back: Option<usize>,
    /// Whether `C-r` waits for a register's name.
    register: bool,
    /// What Tab steps through, once it's pressed.
    pub(super) completing: Option<Completing>,
}

impl Prompt {
    pub fn new(line: Line) -> Self {
        Self {
            line,
            input: Input::default(),
            about: String::new(),
            before: None,
            back: None,
            register: false,
            completing: None,
        }
    }
}

/// The lines typed before, for Up and Down and an empty Enter.
#[derive(Default)]
pub struct Histories {
    commands: History,
    /// Searches and the patterns `s` and `S` took.
    patterns: History,
}

impl Editor {
    /// Opens the line for `line`. A pattern remembers the selections it starts from.
    pub(super) fn open_prompt(&mut self, line: Line) {
        let mut p = Prompt::new(line);
        if line.pattern() {
            p.before = (self.open.get(self.cur))
                .map(|o| (o.buf.sel, o.buf.extra.clone(), (o.top, o.left)));
            // `*` sets the search without typing it, so it's kept as typed searches are.
            if let Some(s) = self.keys.search.as_deref() {
                self.history.patterns.push(s);
            }
        }
        if line == Line::New
            && let Some(dir) = self.sidebar.selected_dir()
        {
            p.input.set(&format!("{dir}/"));
        }
        self.prompt = Some(p);
    }

    fn history_of(&mut self, line: Line) -> Option<&mut History> {
        match line {
            Line::Command => Some(&mut self.history.commands),
            Line::Search | Line::Matches { .. } => Some(&mut self.history.patterns),
            Line::New | Line::Overwrite | Line::Move | Line::Rename | Line::Delete => None,
        }
    }

    pub(super) fn prompt_key(&mut self, key: KeyEvent) -> Outcome {
        let Some(p) = self.prompt.as_mut() else {
            return Outcome::None;
        };
        if p.line == Line::Overwrite {
            let name = p.input.text().to_string();
            self.prompt = None;
            if key.code == KeyCode::Char('y') {
                match self.scratch {
                    true => self.write_note_to(&name),
                    false => self.write_as(&name),
                }
            }
            return Outcome::None;
        }
        if p.line == Line::Delete {
            let path = std::mem::take(&mut p.about);
            self.prompt = None;
            if key.code == KeyCode::Char('y') {
                self.delete_path(&path);
            }
            return Outcome::None;
        }
        if std::mem::take(&mut p.register) {
            if let KeyCode::Char(c) = key.code
                && let Some(text) = self.register(c)
            {
                self.type_in(&text);
            }
            return Outcome::None;
        }
        if !matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            p.completing = None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.cancel_prompt(),
            KeyCode::Enter => return self.submit(),
            KeyCode::Up => self.step_history(true),
            KeyCode::Char('p') if ctrl => self.step_history(true),
            KeyCode::Down => self.step_history(false),
            KeyCode::Char('n') if ctrl => self.step_history(false),
            KeyCode::Tab => self.complete(true),
            KeyCode::BackTab => self.complete(false),
            KeyCode::Char('r') if ctrl => p.register = true,
            KeyCode::Char('s') if ctrl => {
                if let Some(word) = self.word_at_cursor() {
                    self.type_in(&word);
                }
            }
            _ => {
                if p.input.key(&key) == Edit::Changed {
                    self.preview();
                }
            }
        }
        Outcome::None
    }

    fn cancel_prompt(&mut self) {
        self.restore();
        self.prompt = None;
    }

    /// Types `text` into the line at its cursor, all on one line.
    pub(super) fn type_in(&mut self, text: &str) {
        let Some(p) = self.prompt.as_mut().filter(|p| !p.line.asks()) else {
            return;
        };
        p.input.insert(&text.replace(['\n', '\r'], " "));
        p.completing = None;
        self.preview();
    }

    /// What `C-r` then `c` types: `"` the yank, `/` the search, `%` the file's name.
    fn register(&self, c: char) -> Option<String> {
        match c {
            '"' => Some(self.keys.yanked().trim_end_matches('\n').to_string()),
            '/' => self.keys.search.clone(),
            '%' => self.current().map(|b| b.name.clone()),
            _ => None,
        }
        .filter(|t| !t.is_empty())
    }

    /// The word under the cursor in the text.
    fn word_at_cursor(&self) -> Option<String> {
        let b = self.current()?;
        let (from, to) = crate::edit::objects::object(b, 'w', false, 1)?;
        Some(b.slice(from, to + 1)).filter(|w| !w.trim().is_empty())
    }

    /// Up and Down: the line typed before this, or after.
    fn step_history(&mut self, older: bool) {
        let Some(line) = self.prompt.as_ref().map(|p| p.line) else {
            return;
        };
        let at = self.prompt.as_ref().and_then(|p| p.back);
        let Some((i, text)) = self
            .history_of(line)
            .and_then(|h| h.step(at, older))
            .map(|(i, t)| (i, t.to_string()))
        else {
            return;
        };
        if let Some(p) = self.prompt.as_mut() {
            p.back = Some(i);
            p.input.set(&text);
        }
        self.preview();
    }

    /// Tab and S-Tab: fills in the next completion, or the one before.
    fn complete(&mut self, forward: bool) {
        let Some(p) = self.prompt.as_mut().filter(|p| p.line == Line::Command) else {
            return;
        };
        let c = p
            .completing
            .get_or_insert_with(|| Completing::new(cmdline::fills(p.input.text())));
        let Some(fill) = c.step(forward) else {
            p.completing = None;
            return;
        };
        p.input.set(&fill);
        // A lone folder opens up, to go on into it.
        if c.count() == 1 && fill.ends_with('/') {
            p.completing = None;
        }
    }

    /// Enter: runs the line, or with it empty the last one of its kind.
    fn submit(&mut self) -> Outcome {
        if let Some(p) = self.prompt.as_mut()
            && p.completing.is_some()
            && p.input.text().ends_with('/')
        {
            // Enter on a folder Tab filled in lists what's in it.
            p.completing = None;
            return Outcome::None;
        }
        self.restore();
        let Some(p) = self.prompt.take() else {
            return Outcome::None;
        };
        let typed = p.input.text().to_string();
        let text = match self.history_of(p.line) {
            Some(h) if typed.is_empty() => h.last().unwrap_or_default().to_string(),
            Some(h) => {
                h.push(&typed);
                typed
            }
            None => typed,
        };
        match p.line {
            Line::Command => return self.run_command(text.trim()),
            Line::Search | Line::Matches { .. } if text.is_empty() => {}
            Line::Search => {
                self.push_jump();
                if let Some(open) = self.open.get_mut(self.cur) {
                    open.place = Some(super::Place::CenterIfHidden);
                    let action = self.keys.search_for(&mut open.buf, &text);
                    self.act(action);
                }
            }
            Line::Matches { split } => {
                if let Some(open) = self.open.get_mut(self.cur) {
                    let action = self.keys.select_matches(&mut open.buf, &text, split);
                    self.keys.search = Some(text);
                    self.act(action);
                }
            }
            Line::New => self.new_file(text.trim()),
            Line::Move => self.move_path(&p.about, text.trim()),
            Line::Rename => self.rename_symbol(&p.about, text.trim()),
            Line::Overwrite | Line::Delete => {}
        }
        Outcome::None
    }

    /// Puts back the selections and the view a pattern started from.
    fn restore(&mut self) {
        let Some((sel, extra, (top, left))) = self.prompt.as_ref().and_then(|p| p.before.clone())
        else {
            return;
        };
        if let Some(open) = self.open.get_mut(self.cur) {
            open.buf.sel = sel;
            open.buf.extra = extra;
            open.buf.clamp();
            (open.top, open.left, open.place) = (top, left, None);
        }
    }

    /// Shows what the pattern typed so far selects, or the selections it started from while
    /// it selects nothing.
    fn preview(&mut self) {
        self.restore();
        let Some(p) = self.prompt.as_ref().filter(|p| !p.input.is_empty()) else {
            return;
        };
        let (line, text) = (p.line, p.input.text().to_string());
        let Some(open) = self.open.get_mut(self.cur) else {
            return;
        };
        // A pattern half typed may not parse or match yet: that's not news.
        match line {
            Line::Search => {
                open.place = Some(super::Place::CenterIfHidden);
                self.keys.preview_search(&mut open.buf, &text);
            }
            Line::Matches { split } => {
                let _ = self.keys.select_matches(&mut open.buf, &text, split);
            }
            Line::Command | Line::New | Line::Move | Line::Rename => {}
            Line::Overwrite | Line::Delete => {}
        }
    }

    /// The bottom line while typing a command or a search, and the char the cursor is on.
    pub fn prompt(&self) -> Option<(String, usize)> {
        let p = self.prompt.as_ref()?;
        let start = match p.line {
            Line::Command => ":",
            Line::Search => "/",
            Line::Matches { split: false } => "select: ",
            Line::Matches { split: true } => "split: ",
            Line::New => "new: ",
            Line::Move => "move: ",
            Line::Rename => "rename: ",
            Line::Overwrite | Line::Delete => {
                let text = match p.line {
                    Line::Delete => self.delete_question(&p.about),
                    _ => format!("Overwrite {}? y/n", p.input.text()),
                };
                let end = text.chars().count();
                return Some((text, end));
            }
        };
        let cursor = start.chars().count() + p.input.cursor();
        Some((format!("{start}{}", p.input.text()), cursor))
    }

    /// What Tab completes the command line to, and the one it filled in.
    pub fn command_menu(&self) -> (Vec<(String, &'static str)>, Option<usize>) {
        let Some(p) = self.prompt.as_ref().filter(|p| p.line == Line::Command) else {
            return (vec![], None);
        };
        match &p.completing {
            Some(c) => (c.menu(), c.at),
            None => (cmdline::menu(p.input.text()), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_on(text: &str) -> (tempfile::TempDir, Editor) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), text).unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        (dir, e)
    }

    fn press(e: &mut Editor, keys: &str) -> Outcome {
        let mut out = Outcome::None;
        for key in crate::edit::spec::keys(keys) {
            out = e.key(key);
        }
        out
    }

    fn sel(e: &Editor) -> (usize, usize) {
        let b = e.current().unwrap();
        (b.sel.from(), b.sel.to())
    }

    fn typed(e: &Editor) -> Option<(String, usize)> {
        e.prompt()
    }

    #[test]
    fn a_search_shows_its_next_match_as_typed_and_esc_goes_back() {
        let (_dir, mut e) = editor_on("ab x ab\n");
        press(&mut e, "/a");
        assert_eq!(sel(&e), (5, 5));
        press(&mut e, "b");
        assert_eq!(sel(&e), (5, 6));
        // Half a pattern that doesn't parse shows where the search started.
        press(&mut e, "(");
        assert_eq!(sel(&e), (0, 0));
        press(&mut e, "<esc>");
        assert_eq!((sel(&e), e.keys.search.as_deref()), ((0, 0), None));
        press(&mut e, "/x|ab<ret>");
        assert_eq!((sel(&e), e.keys.search.as_deref()), ((3, 3), Some("x|ab")));
        press(&mut e, "/(<ret>");
        assert_eq!(e.notice.as_deref(), Some("not a pattern: ("));
    }

    #[test]
    fn n_says_when_it_wraps_around() {
        let (_dir, mut e) = editor_on("ab ab\n");
        press(&mut e, "/ab<ret>");
        assert_eq!((sel(&e), e.notice.as_deref()), ((3, 4), None));
        press(&mut e, "n");
        assert_eq!(sel(&e), (0, 1));
        assert_eq!(e.notice.as_deref(), Some("wrapped around document"));
    }

    #[test]
    fn searches_and_patterns_share_a_history_that_up_and_down_step_through() {
        let (_dir, mut e) = editor_on("ab cd ab\n");
        press(&mut e, "/cd<ret>%sab<ret>;");
        // `s` set the search, for `n`.
        assert_eq!(e.keys.search.as_deref(), Some("ab"));
        press(&mut e, ":w<ret>/<up>");
        assert_eq!(typed(&e), Some(("/ab".into(), 3)));
        press(&mut e, "<C-p><C-p>");
        assert_eq!(typed(&e), Some(("/cd".into(), 3)));
        press(&mut e, "<down>");
        assert_eq!(typed(&e), Some(("/ab".into(), 3)));
        press(&mut e, "<esc>:<up>");
        assert_eq!(typed(&e), Some((":w".into(), 2)));
    }

    #[test]
    fn enter_on_an_empty_line_runs_the_last_of_its_kind_again() {
        let (_dir, mut e) = editor_on("ab cd ab cd\n");
        press(&mut e, "/cd<ret>");
        assert_eq!(sel(&e), (3, 4));
        press(&mut e, "/<ret>");
        assert_eq!(sel(&e), (9, 10));
        press(&mut e, ":1<ret>w");
        press(&mut e, ":<ret>");
        assert_eq!(sel(&e), (0, 0));
    }

    #[test]
    fn backspace_on_an_empty_line_keeps_it_and_esc_closes_it() {
        let (_dir, mut e) = editor_on("ab a\n");
        press(&mut e, ":<bs><bs>");
        assert_eq!(typed(&e), Some((":".into(), 1)));
        // Chars with ctrl or alt don't type.
        press(&mut e, "<C-o><A-x>");
        assert_eq!(typed(&e), Some((":".into(), 1)));
        press(&mut e, "<esc>");
        assert!(e.prompt.is_none());
        press(&mut e, "/a");
        assert_eq!(sel(&e), (3, 3));
        press(&mut e, "<esc>");
        assert_eq!((e.prompt.is_none(), sel(&e)), (true, (0, 0)));
    }

    #[test]
    fn the_line_edits_at_its_cursor() {
        let (_dir, mut e) = editor_on("ab\n");
        press(&mut e, ":wq<left><left>x<end>a");
        assert_eq!(typed(&e), Some((":xwqa".into(), 5)));
        press(&mut e, "<A-b><C-k>");
        assert_eq!(typed(&e), Some((":".into(), 1)));
    }

    #[test]
    fn ctrl_r_types_a_register_and_ctrl_s_the_word_at_the_cursor() {
        let (_dir, mut e) = editor_on("foo bar\n");
        press(&mut e, "ey/<C-r>\"");
        assert_eq!(typed(&e).map(|t| t.0), Some("/foo".into()));
        press(&mut e, "<esc>b*/<C-r>/");
        assert_eq!(typed(&e).map(|t| t.0), Some("/\\bfoo\\b".into()));
        press(&mut e, "<esc>:<C-r>%<space><C-s>");
        assert_eq!(typed(&e).map(|t| t.0), Some(":a.txt foo".into()));
        // A name with no register types nothing.
        press(&mut e, "<C-r>z");
        assert_eq!(typed(&e).map(|t| t.0), Some(":a.txt foo".into()));
    }

    #[test]
    fn tab_fills_in_the_commands_that_match_and_shift_tab_goes_back() {
        let (_dir, mut e) = editor_on("ab\n");
        press(&mut e, ":opn<tab>");
        assert_eq!(typed(&e).map(|t| t.0), Some(":open".into()));
        assert_eq!(e.command_menu().1, Some(0));
        press(&mut e, "<esc>:q<tab><tab><S-tab>");
        assert_eq!(typed(&e).map(|t| t.0), Some(":q".into()));
        // Typing again narrows the menu afresh.
        press(&mut e, "!");
        assert_eq!(e.command_menu().1, None);
    }

    #[test]
    fn a_paste_into_a_pattern_shows_its_matches() {
        let (_dir, mut e) = editor_on("ab ab\n");
        press(&mut e, "%s");
        e.paste("b");
        assert_eq!(e.current().map(|b| b.extra.len()), Some(1));
        assert_eq!(sel(&e), (1, 1));
    }
}
