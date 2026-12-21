//! The issues screen's keys and pastes, on the list, an issue and a question.

use lgtm_tui_kit::markdown::Outcome as ViewOutcome;
use lgtm_tui_kit::mode::{self, Mode};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::input::Input;
use super::list::Row;
use super::{Ask, Issues, Outcome, Screen, qq};
use crate::ops;

impl Issues {
    pub fn paste(&mut self, text: &str) {
        if let Some((_, input)) = self.prompt.as_mut() {
            input.insert(text);
        } else if let Screen::Question { id, qid, .. } = &self.screen {
            let key = (*id, qid.clone());
            self.drafts.entry(key).or_default().input.insert(text);
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        self.notice = None;
        self.outcome = Outcome::None;
        self.loose = false;
        if key.code == KeyCode::Char('c')
            && key.modifiers.contains(KeyModifiers::SUPER)
            && let Some(text) = self.selection()
        {
            self.notice = Some(match lgtm_tui_kit::clipboard::copy(&text) {
                Ok(()) => "copied".into(),
                Err(e) => format!("couldn't copy: {e}"),
            });
            return Outcome::None;
        }
        if self.prompt.is_some() {
            self.prompt_key(key);
        } else if let Some(id) = self.status_for.take() {
            let status = self
                .wf
                .statuses
                .iter()
                .find(|s| key.code == KeyCode::Char(s.key));
            if let Some(status) = status.map(|s| s.id.clone()) {
                self.set_status(id, status);
            }
        } else if std::mem::take(&mut self.mode_menu) {
            if let KeyCode::Char(c) = key.code
                && let Some(m) = Mode::pick(c, &self.modes)
            {
                self.outcome = Outcome::Mode(m);
            }
        } else if std::mem::take(&mut self.space) {
            match key.code {
                KeyCode::Char('f') => self.outcome = Outcome::Folders,
                KeyCode::Char('m') => self.mode_menu = true,
                _ => {}
            }
        } else if key.code == KeyCode::Char(' ') && !matches!(self.screen, Screen::Question { .. })
        {
            self.space = true;
        } else {
            match &self.screen {
                Screen::List => self.list_key(key),
                Screen::Question { .. } => self.question_key(key),
                Screen::View(_) => self.view_key(key),
            }
        }
        std::mem::replace(&mut self.outcome, Outcome::None)
    }

    /// The space menu, while Space waits for its second key, or the status menu, where a
    /// status shows what the issue lacks to move there.
    pub fn space_menu(&self) -> Vec<(String, String)> {
        if let Some(issue) = self.status_for.and_then(|id| self.issue(id)) {
            return self
                .wf
                .statuses
                .iter()
                .map(|s| {
                    let unmet = self.wf.unmet(issue, &self.issues, s);
                    let label = match unmet.is_empty() {
                        true => s.label.clone(),
                        false => {
                            let needs = ops::needs(issue, &self.issues, &self.wf, &unmet);
                            format!("{} · {needs}", s.label)
                        }
                    };
                    (s.key.to_string(), label)
                })
                .collect();
        }
        if self.mode_menu {
            return mode::menu(&self.modes)
                .into_iter()
                .map(|(k, l)| (k, l.to_string()))
                .collect();
        }
        if !self.space {
            return vec![];
        }
        vec![
            ("f".into(), "issues folders".into()),
            ("m".into(), "mode".into()),
        ]
    }

    /// Runs a `:` command.
    pub(super) fn command(&mut self, line: &str) {
        match line.trim() {
            "q" | "qa" | "quit" => self.outcome = Outcome::Quit { force: false },
            "q!" | "qa!" => self.outcome = Outcome::Quit { force: true },
            "" => {}
            other => self.notice = Some(format!("unknown command :{other}")),
        }
    }

    pub(super) fn prompt_key(&mut self, key: KeyEvent) {
        let Some((ask, mut input)) = self.prompt.take() else {
            return;
        };
        let mut sent = None;
        match key.code {
            KeyCode::Esc => {
                if ask == Ask::Filter {
                    self.filter.clear();
                }
            }
            KeyCode::Enter => match ask {
                Ask::New => match self.history.record(&self.folder, None, || {
                    let (id, d) =
                        ops::file(&self.folder, &input.text, "", &self.who, None, vec![])?;
                    sent = d;
                    Ok(id)
                }) {
                    Ok(id) => {
                        let d = sent.take();
                        self.deliver(d);
                        self.reload();
                        self.select_issue(id);
                    }
                    Err(e) => self.notice = Some(format!("{e:#}")),
                },
                Ask::Filter => {}
                Ask::Command => self.command(&input.text),
            },
            _ => {
                input.key(key);
                if ask == Ask::Filter {
                    self.filter = input.text.clone();
                    self.clamp();
                }
                self.prompt = Some((ask, input));
            }
        }
    }

    pub(super) fn list_key(&mut self, key: KeyEvent) {
        let rows = self.rows();
        let row = rows.get(self.sel).cloned();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_sel(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_sel(-1),
            KeyCode::Char('g') | KeyCode::Home => {
                self.sel = 0;
                self.clamp();
            }
            KeyCode::Char('G') | KeyCode::End => {
                self.sel = rows.iter().rposition(Row::pickable).unwrap_or(0);
            }
            KeyCode::Enter => match row {
                Some(Row::Question { id, qid }) => {
                    self.screen = Screen::Question { id, qid, top: 0 }
                }
                Some(Row::Issue(id)) => self.open(id),
                Some(Row::Folded(status, ..)) => self.toggle(status),
                _ => {}
            },
            KeyCode::Char('s') => self.status_for = row.and_then(|r| r.issue()),
            KeyCode::Char('z') if ctrl => self.undo(false),
            KeyCode::Char('r') if ctrl => self.undo(true),
            KeyCode::Char('n') => self.prompt = Some((Ask::New, Input::default())),
            KeyCode::Char('/') => {
                let mut input = Input::default();
                input.insert(&self.filter);
                self.prompt = Some((Ask::Filter, input));
            }
            KeyCode::Char(':') => self.prompt = Some((Ask::Command, Input::default())),
            KeyCode::Esc => {
                self.filter.clear();
                self.clamp();
            }
            _ => {}
        }
    }

    pub(super) fn view_key(&mut self, key: KeyEvent) {
        let Screen::View(v) = &mut self.screen else {
            return;
        };
        let id = v.id;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('e') => {
                if let Ok(path) = self.folder.path(id) {
                    self.outcome = Outcome::Edit(path);
                }
            }
            KeyCode::Char('s') => self.status_for = Some(id),
            KeyCode::Char('z') if ctrl => self.undo(false),
            KeyCode::Char('r') if ctrl => self.undo(true),
            KeyCode::Enter => {
                let next = self
                    .issue(id)
                    .and_then(|i| i.waiting().first().and_then(|q| q.qid()).map(str::to_owned));
                if let Some(qid) = next {
                    self.screen = Screen::Question { id, qid, top: 0 };
                }
            }
            _ => match v.key(key) {
                ViewOutcome::Close => self.screen = Screen::List,
                ViewOutcome::Command => self.prompt = Some((Ask::Command, Input::default())),
                ViewOutcome::None => {}
            },
        }
    }

    pub(super) fn question_key(&mut self, key: KeyEvent) {
        let Screen::Question { id, qid, top } = &mut self.screen else {
            return;
        };
        let (id, qid) = (*id, qid.clone());
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half = (self.height / 2).max(1) as isize;
        let draft = self.drafts.entry((id, qid.clone())).or_default();
        match key.code {
            KeyCode::Esc => self.screen = Screen::List,
            KeyCode::Tab => {
                if let Some((id, qid)) = self.next_question(Some((id, &qid))) {
                    self.screen = Screen::Question { id, qid, top: 0 };
                }
            }
            KeyCode::Char('o') if ctrl => self.open(id),
            KeyCode::Char('d') if ctrl => *top = top.saturating_add_signed(half),
            KeyCode::Char('u') if ctrl && draft.input.is_empty() => {
                *top = top.saturating_sub(half as usize)
            }
            KeyCode::PageDown => *top = top.saturating_add_signed(half * 2),
            KeyCode::PageUp => *top = top.saturating_sub(half as usize * 2),
            KeyCode::Enter => self.send(id, &qid),
            KeyCode::Backspace if draft.input.is_empty() => draft.pick = None,
            _ => {
                if let Some(n) = alt_digit(&key) {
                    let count = self
                        .issue(id)
                        .and_then(|i| i.log.iter().rev().find(|e| e.qid() == Some(&qid)))
                        .map_or(0, |q| qq::options(&q.text).len());
                    let draft = self.drafts.entry((id, qid)).or_default();
                    if n <= count {
                        draft.pick = Some(n);
                    }
                } else {
                    draft.input.key(key);
                }
            }
        }
    }
}

/// ⌥1 to ⌥9: as Alt and a digit, or as the characters a US Mac keyboard types for them.
pub(super) fn alt_digit(key: &KeyEvent) -> Option<usize> {
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    if key.modifiers.contains(KeyModifiers::ALT) && ('1'..='9').contains(&c) {
        return c.to_digit(10).map(|d| d as usize);
    }
    "¡™£¢∞§¶•ª".chars().position(|m| m == c).map(|i| i + 1)
}
