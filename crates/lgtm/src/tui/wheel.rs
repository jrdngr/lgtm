//! Mouse wheel notches that scroll sideways.

use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

/// Columns a sideways notch scrolls.
const COLUMNS: isize = 3;

/// The columns a sideways notch scrolls, right when positive: a sideways wheel, a touchpad
/// swipe, or Shift with the wheel.
pub fn sideways(ev: MouseEvent) -> Option<isize> {
    let shift = ev.modifiers.contains(KeyModifiers::SHIFT);
    match ev.kind {
        MouseEventKind::ScrollRight => Some(COLUMNS),
        MouseEventKind::ScrollLeft => Some(-COLUMNS),
        MouseEventKind::ScrollDown if shift => Some(COLUMNS),
        MouseEventKind::ScrollUp if shift => Some(-COLUMNS),
        _ => None,
    }
}
