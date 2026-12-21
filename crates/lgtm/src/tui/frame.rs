//! The screen's frame: the top bar with `lgtm` and a title, and room for the key bar.

use lgtm_tui_kit::flow::{self, Piece};
use ratatui::layout::Rect;

use super::notes::{self, Notes};
use super::paint::Canvas;
use super::theme::{self, ACCENT, BG, PANEL};
use super::{drawer, edit, help, keybar, mention};

/// Paints the background and the top bar with `lgtm`, then `left`, on it, and `right` on its
/// right, wrapping onto more rows when they don't fit. Returns the body between it and a key
/// bar `foot` rows tall, when there's room.
pub(super) fn frame(c: &mut Canvas, left: Vec<Piece>, right: &[Piece], foot: u16) -> Option<Rect> {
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

/// Draws the editor screen, with the notes beside it when they show and the keys over it
/// when `help` is up.
pub(super) fn draw_editor(
    c: &mut Canvas,
    e: &mut edit::Editor,
    help: Option<&mut help::Help>,
    pick: Option<&mention::Pick>,
    notes: Option<&mut Notes>,
) {
    let mut notes = notes.filter(|n| n.open);
    let bottom = c.area.bottom().saturating_sub(1);
    let (left, right) = {
        let (left, right) = e.title();
        match notes.as_ref().filter(|n| n.focused) {
            Some(n) => (left, n.editor.title().1),
            None => (left, right),
        }
    };
    let keys: &edit::Editor = match notes.as_ref().filter(|n| n.focused) {
        Some(n) => &n.editor,
        None => e,
    };
    let prompt = keys.prompt();
    let badge = Some(keys.badge());
    let hints = keys.hints();
    let pending = keys.pending_menu();
    let groups = keys.help_groups();
    let foot = match prompt {
        Some(_) => 1,
        None => keybar::rows(c.area.width, badge, &hints),
    };
    let Some(body) = frame(c, left, &right, foot) else {
        return;
    };
    match notes.as_mut() {
        Some(n) => notes::draw_beside(c, n, body, |c, rest| e.draw_without_tree(c, rest)),
        None => e.draw(c, body),
    }
    if let Some((text, cursor)) = prompt {
        keybar::prompt_at(c, bottom, &text, cursor, &[]);
        let keys: &edit::Editor = match notes.as_ref().filter(|n| n.focused) {
            Some(n) => &n.editor,
            None => e,
        };
        let (menu, picked) = keys.command_menu();
        keybar::menu_picked(c, body, &menu, picked);
        return;
    }
    keybar::draw_badged(c, bottom, badge, &hints);
    if !pending.is_empty() {
        keybar::menu(c, body, &pending);
    }
    if let Some(pick) = pick {
        keybar::menu(c, body, &pick.menu());
    }
    if let Some(h) = help {
        h.draw(c, body, &groups);
    }
}

/// The editor with the revisions drawer open over its file tree's side, and the drawer's keys.
pub(super) fn draw_editor_with_drawer(
    c: &mut Canvas,
    e: &mut edit::Editor,
    d: &mut drawer::Drawer,
    help: Option<&mut help::Help>,
) {
    let bottom = c.area.bottom().saturating_sub(1);
    let (left, mut right) = e.title();
    if let Some(n) = &d.notice {
        right = vec![Piece::new(2, n.clone(), theme::fg(theme::RED).bg(PANEL))];
    }
    let prompt = d.prompt();
    let hints = d.hints();
    let badge = Some(e.badge());
    let foot = match prompt {
        Some(_) => 1,
        None => keybar::rows(c.area.width, badge, &hints),
    };
    let Some(body) = frame(c, left, &right, foot) else {
        return;
    };
    e.draw(c, drawer::Drawer::beside(body));
    d.draw(c, body);
    match prompt {
        Some((text, cursor)) => keybar::prompt_at(c, bottom, &text, cursor, &[]),
        None => {
            keybar::draw_badged(c, bottom, badge, &hints);
        }
    }
    keybar::menu(c, body, &d.leader_menu());
    if let Some(h) = help {
        h.draw(c, body, &drawer::help_groups(d.picker.git));
    }
}
