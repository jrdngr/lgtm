//! Drawing the issues screen: its title, the list or the issue, and the key bar.

use lgtm_tui_kit::cols;
use lgtm_tui_kit::flow::{self, Piece};
use lgtm_tui_kit::keybar::{self, Hint};
use lgtm_tui_kit::paint::Canvas;
use lgtm_tui_kit::theme::{self, ACCENT, AMBER, BG, FG, GREEN, PANEL, RED};
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::list;
use super::{Ask, Issues, Screen, marks, picker, question};

impl Issues {
    /// The key bar's badge and hints for the screen that's up.
    pub(super) fn hints(&self) -> (Option<(&'static str, Color)>, Vec<Hint<'static>>) {
        match &self.screen {
            Screen::List => {
                let hints = vec![
                    ("j k", "move", false),
                    ("Enter", "open", false),
                    ("n", "new", false),
                    ("s", "status", false),
                    ("C-z C-r", "undo redo", false),
                    ("/", "filter", !self.filter.is_empty()),
                    ("Space", "menu", false),
                ];
                (Some(("ISS", AMBER)), hints)
            }
            Screen::Question { id, qid, .. } => {
                let picked = self
                    .drafts
                    .get(&(*id, qid.clone()))
                    .is_some_and(|d| d.pick.is_some());
                let mut hints = vec![("⌥1-9", "pick", picked), ("Enter", "send", false)];
                if picked {
                    hints.push(("BS", "unpick", false));
                }
                hints.extend([
                    ("C-d C-u", "scroll", false),
                    ("Tab", "next question", false),
                    ("C-o", "issue", false),
                    ("Esc", "list", false),
                ]);
                (Some(("ANS", AMBER)), hints)
            }
            Screen::View(v) => {
                let mut hints = vec![("j k", "scroll", false)];
                let waiting = self
                    .issues
                    .iter()
                    .find(|i| i.id == v.id)
                    .is_some_and(|i| !i.waiting().is_empty());
                if waiting {
                    hints.push(("Enter", "answer", false));
                }
                hints.extend([
                    ("e", "edit", false),
                    ("s", "status", false),
                    ("C-z C-r", "undo redo", false),
                    ("Esc", "list", false),
                ]);
                (Some(("ISS", AMBER)), hints)
            }
        }
    }

    /// Draws the screen, with the hints of the box `over` it when one is.
    pub fn draw(&mut self, c: &mut Canvas, over: Option<Vec<Hint<'static>>>) {
        let area = c.area;
        for y in area.y..area.bottom() {
            c.fill(area.x, y, area.width, BG);
        }
        let (left, right) = self.title();
        let width = area.width.saturating_sub(1);
        let head = flow::rows(width, &left, &right);
        let (badge, mut hints) = self.hints();
        if let Some(over) = &over {
            hints.clone_from(over);
        }
        let foot = if self.prompt.is_some() || self.notice.is_some() {
            1
        } else {
            keybar::rows(area.width, badge, &hints)
        };
        if area.height < head + foot + 2 {
            return;
        }
        flow::draw(c, (area.x, area.y), width, &left, &right);
        let body = Rect {
            y: area.y + head + 1,
            height: area.height - head - 1 - foot,
            ..area
        };
        let bottom = area.bottom() - 1;
        match &mut self.screen {
            Screen::List => {
                let rows = self.rows();
                self.height = body.height as usize;
                if self.loose {
                    self.top = self.top.min(rows.len().saturating_sub(1));
                } else if self.sel < self.top {
                    self.top = self.sel;
                } else if self.sel >= self.top + self.height {
                    self.top = self.sel + 1 - self.height;
                }
                self.list_area = body;
                list::draw(c, body, (&self.issues, &self.wf), &rows, self.sel, self.top);
                if !self.bad.is_empty() {
                    let y = body.bottom() - 1;
                    c.fill(area.x, y, area.width, BG);
                    c.put(
                        area.x + 1,
                        y,
                        &format!("unreadable: {}", self.bad.join(", ")),
                        theme::fg(RED),
                    );
                }
            }
            Screen::Question { id, qid, top } => {
                let (id, qid) = (*id, qid.clone());
                let Some(issue) = self.issues.iter().find(|i| i.id == id) else {
                    self.screen = Screen::List;
                    return self.draw(c, over);
                };
                let Some(q) = issue.log.iter().rev().find(|e| e.qid() == Some(&qid)) else {
                    self.screen = Screen::List;
                    return self.draw(c, over);
                };
                let draft = self
                    .drafts
                    .get(&(id, qid.clone()))
                    .cloned()
                    .unwrap_or_default();
                self.height = body.height.saturating_sub(2) as usize;
                question::draw(c, body, (issue, &self.wf, &self.issues), q, &draft, top);
                keybar::draw_badged(c, bottom, badge, &hints);
                return self.overlay(c, bottom);
            }
            Screen::View(v) => {
                let id = v.id;
                let Some(issue) = self.issues.iter().find(|i| i.id == id) else {
                    self.screen = Screen::List;
                    return self.draw(c, over);
                };
                v.draw(c, body, (issue, &self.wf, &self.issues));
            }
        }
        keybar::draw_badged(c, bottom, badge, &hints);
        let items = self.space_menu();
        let menu: Vec<(String, &str)> =
            items.iter().map(|(k, l)| (k.clone(), l.as_str())).collect();
        keybar::menu(c, body, &menu);
        self.overlay(c, bottom);
    }

    /// The prompt or notice over the key bar.
    pub(super) fn overlay(&self, c: &mut Canvas, y: u16) {
        let x0 = c.area.x;
        if let Some((ask, input)) = &self.prompt {
            let label = match ask {
                Ask::New => "new issue: ",
                Ask::Filter => "/",
                Ask::Command => ":",
            };
            c.fill(x0, y, c.area.width, PANEL);
            let x = c.put(x0 + 1, y, label, theme::bold(ACCENT).bg(PANEL));
            let before: String = input.text.chars().take(input.at).collect();
            c.put(x, y, &input.text, theme::fg(FG).bg(PANEL));
            c.bar_at(x + cols::text(&before) as u16, y);
        } else if let Some(n) = &self.notice {
            c.fill(x0, y, c.area.width, PANEL);
            c.put(x0 + 1, y, n, theme::fg(FG).bg(PANEL));
        }
    }

    /// The title bar's pieces: the folder on the left and the counts by status on the right.
    pub(super) fn title(&self) -> (Vec<Piece>, Vec<Piece>) {
        let waiting: usize = self.issues.iter().map(|i| i.waiting().len()).sum();
        let quiet = |id: &str| {
            self.issues
                .iter()
                .filter(|i| i.status == id && i.waiting().is_empty())
                .count()
        };
        let left = vec![
            Piece::new(0, "issues", theme::fg(ACCENT)),
            Piece::new(2, picker::home(&self.folder.root), theme::fg(FG)),
        ];
        let mut right = vec![Piece::new(2, format!("● {waiting}"), theme::fg(AMBER))];
        for s in self.wf.statuses.iter().filter(|s| !s.fold) {
            let text = format!("{} {}", s.glyph, quiet(&s.id));
            right.push(Piece::new(2, text, theme::fg(marks::color(&s.color))));
        }
        let folded: usize = self
            .wf
            .statuses
            .iter()
            .filter(|s| s.fold)
            .map(|s| quiet(&s.id))
            .sum();
        right.push(Piece::new(2, format!("✓ {folded}"), theme::fg(GREEN)));
        (left, right)
    }
}
