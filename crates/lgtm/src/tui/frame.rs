//! The screen's frame: the top bar with `lgtm` and a title, and the key bar with its prompt
//! and menus.

use lgtm_tui_kit::flow::{self, Piece};
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::drawer::{self, Drawer};
use super::edit::Editor;
use super::help::{Group, Help};
use super::keybar::{self, Hint};
use super::mention;
use super::paint::Canvas;
use super::review::Review;
use super::theme::{self, ACCENT, BG, CYAN, PANEL, RED};

/// Paints the background and the top bar with `lgtm`, then `left`, on it, and `right` on its
/// right, wrapping onto more rows when they don't fit. Returns the body between it and a key
/// bar `foot` rows tall, when there's room.
fn frame(c: &mut Canvas, left: Vec<Piece>, right: &[Piece], foot: u16) -> Option<Rect> {
    let area = c.area;
    let mut pieces = vec![Piece::new(0, "lgtm", theme::bold(ACCENT).bg(PANEL))];
    pieces.extend(left);
    let width = area.width.saturating_sub(2);
    let head = flow::rows(width, &pieces, right);
    if area.height < head + foot + 1 {
        return None;
    }
    for y in area.top()..area.bottom() {
        c.fill(area.x, y, area.width, BG);
    }
    for y in area.y..area.y + head {
        c.fill(area.x, y, area.width, PANEL);
    }
    flow::draw(c, (area.x + 1, area.y), width, &pieces, right);
    Some(Rect::new(
        area.x,
        area.y + head,
        area.width,
        area.height - head - foot,
    ))
}

/// What's around a screen's body: the top bar's two sides, and the key bar, prompt and menus
/// of whatever has the keys.
pub(super) struct Chrome {
    pub title: (Vec<Piece>, Vec<Piece>),
    badge: (&'static str, Color),
    hints: Vec<Hint<'static>>,
    prompt: Option<Prompt>,
    menu: Vec<(String, &'static str)>,
    help: Vec<Group>,
}

/// A line being typed in the key bar's place, what completes it, and the commands it matches.
struct Prompt {
    text: String,
    cursor: usize,
    offers: Vec<String>,
    commands: Vec<(String, &'static str)>,
    picked: Option<usize>,
}

/// What shows over any screen: agents to pick from, and the keys.
#[derive(Default)]
pub(super) struct Over<'a> {
    pub pick: Option<&'a mention::Pick>,
    pub help: Option<&'a mut Help>,
}

impl Chrome {
    pub fn editor(e: &Editor) -> Self {
        let (commands, picked) = e.command_menu();
        Self {
            title: e.title(),
            badge: e.badge(),
            hints: e.hints(),
            prompt: e.prompt().map(|(text, cursor)| Prompt {
                text,
                cursor,
                offers: vec![],
                commands,
                picked,
            }),
            menu: e.pending_menu(),
            help: e.help_groups(),
        }
    }

    pub fn review(r: &Review, shift: bool) -> Self {
        Self {
            title: r.title(),
            badge: ("REV", CYAN),
            hints: r.hints(shift),
            prompt: r.prompt().map(|(text, cursor, offers)| Prompt {
                text,
                cursor,
                offers: offers.to_vec(),
                commands: r.command_menu(),
                picked: None,
            }),
            menu: r.space_menu(),
            help: r.help_groups(),
        }
    }

    /// The same screen with the keys the drawer's.
    pub fn with_drawer(self, d: &Drawer) -> Self {
        let (left, right) = self.title;
        let notice = |n: &String| vec![Piece::new(2, n.clone(), theme::fg(RED).bg(PANEL))];
        Self {
            title: (left, d.notice.as_ref().map_or(right, notice)),
            badge: self.badge,
            hints: d.hints(),
            prompt: d.prompt().map(|(text, cursor)| Prompt {
                text,
                cursor,
                offers: vec![],
                commands: vec![],
                picked: None,
            }),
            menu: d.leader_menu(),
            help: drawer::help_groups(d.picker.git),
        }
    }

    /// Draws `body` inside it, then what's `over` them.
    pub fn draw(mut self, c: &mut Canvas, over: Over, body: impl FnOnce(&mut Canvas, Rect)) {
        if let Some(h) = &over.help {
            self.hints = h.hints();
            self.menu.clear();
        }
        let bottom = c.area.bottom().saturating_sub(1);
        let badge = Some(self.badge);
        let foot = match self.prompt {
            Some(_) => 1,
            None => keybar::rows(c.area.width, badge, &self.hints),
        };
        let (left, right) = self.title;
        let Some(area) = frame(c, left, &right, foot) else {
            return;
        };
        body(c, area);
        if let Some(p) = self.prompt {
            keybar::prompt_at(c, bottom, &p.text, p.cursor, &p.offers);
            keybar::menu_picked(c, area, &p.commands, p.picked);
            return;
        }
        keybar::draw_badged(c, bottom, badge, &self.hints);
        keybar::menu(c, area, &self.menu);
        if let Some(pick) = over.pick {
            keybar::menu(c, area, &pick.menu());
        }
        if let Some(h) = over.help {
            h.draw(c, area, &self.help);
        }
    }
}
