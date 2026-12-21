//! Keyboard, mouse and scroll input for a terminal.

use ghostty_vt::key::{self, Action};
use ghostty_vt::mouse::{self, EncoderSize};
use ghostty_vt::paste;
use ghostty_vt::screen::Screen;
use ghostty_vt::selection::{
    FormatOptions, Order, SelectLineOptions, SelectWordOptions, Selection,
};
use ghostty_vt::terminal::{Mode, Point as VtPoint, PointCoordinate, PointSpace, ScrollViewport};
use ghostty_vt::{Terminal, fmt};
use gpui::{
    Context, KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, Window, px,
};

use super::links::{self, Link};
use super::{OptionAsAlt, TermEvent, TermView, keys};

/// How far, in points, the pointer moves with the button down before a drag selects.
const DRAG_THRESHOLD: f32 = 4.;

/// Whether a drag from `press` to `now` selects: it has to go `DRAG_THRESHOLD` and leave the
/// cell it started in, so a click that wobbles selects nothing.
fn drag_selects(
    press: Point<Pixels>,
    now: Point<Pixels>,
    from: (u16, u32),
    to: (u16, u32),
) -> bool {
    let (dx, dy) = ((now.x - press.x).as_f32(), (now.y - press.y).as_f32());
    from != to && dx.hypot(dy) >= DRAG_THRESHOLD
}

pub fn selection_text(vt: &Terminal) -> Option<String> {
    let opts = FormatOptions::new()
        .with_emit_format(fmt::Format::Plain)
        .with_unwrap(true)
        .with_trim(true);
    let bytes = vt.format_selection_alloc(opts).ok()??;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `text` as the shell should receive it, bracketed if the program asked for that.
pub fn paste(vt: &Terminal, text: String) -> Vec<u8> {
    let bracketed = vt.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
    let mut data = text.into_bytes();
    let mut buf = vec![0u8; data.len() + 16];
    match paste::encode(&mut data, bracketed, &mut buf) {
        Ok(n) => {
            buf.truncate(n);
            buf
        }
        Err(_) => data,
    }
}

fn mouse_button(b: MouseButton) -> Option<mouse::Button> {
    match b {
        MouseButton::Left => Some(mouse::Button::Left),
        MouseButton::Right => Some(mouse::Button::Right),
        MouseButton::Middle => Some(mouse::Button::Middle),
        _ => None,
    }
}

impl TermView {
    pub(super) fn key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &ev.keystroke;
        // Keys typed into the find bar aren't the program's.
        if k.modifiers.platform || !self.focus.is_focused(window) {
            return;
        }
        self.last_key = Some(std::time::Instant::now());
        self.blink.restart();
        let alt = cx.global::<OptionAsAlt>().0;
        if let Some(draft) = keys::drafts(k, alt) {
            self.draft = draft;
            if draft || k.key != "enter" {
                self.unsent = draft;
            }
        }
        self.send_key(k, ev.is_held, cx);
        cx.stop_propagation();
    }

    /// Writes a keystroke to the program, encoded the way it asked for keys.
    pub(super) fn send_key(&mut self, k: &Keystroke, held: bool, cx: &mut Context<Self>) {
        let alt = cx.global::<OptionAsAlt>().0;
        let e = &mut self.key_event;
        e.set_action(if held { Action::Repeat } else { Action::Press })
            .set_key(keys::key(&k.key))
            .set_mods(keys::mods(&k.modifiers))
            .set_consumed_mods(keys::consumed(k, alt))
            .set_utf8(keys::text(k, alt))
            .set_unshifted_codepoint(keys::unshifted(&k.key).unwrap_or('\0'));
        self.keys
            .set_options_from_terminal(&self.vt)
            .set_macos_option_as_alt(if alt {
                key::OptionAsAlt::True
            } else {
                key::OptionAsAlt::False
            });
        let mut out = Vec::new();
        if self.keys.encode_to_vec(&self.key_event, &mut out).is_ok() && !out.is_empty() {
            self.write(&out);
            self.scroll_to_bottom(cx);
        }
    }

    /// The cell under `pos`, clamped to the screen.
    pub(super) fn cell_at(&self, pos: Point<Pixels>) -> Option<(u16, u16)> {
        let (origin, cell) = self.grid?;
        let x = ((pos.x - origin.x) / cell.width).floor().max(0.) as u16;
        let y = ((pos.y - origin.y) / cell.height).floor().max(0.) as u16;
        Some((x.min(self.cols - 1), y.min(self.rows - 1)))
    }

    /// Whether mouse events go to the program instead of selecting.
    fn reports_mouse(&self, mods: &Modifiers) -> bool {
        !mods.shift && self.vt.is_mouse_tracking().unwrap_or(false)
    }

    fn send_mouse(
        &mut self,
        action: mouse::Action,
        button: Option<mouse::Button>,
        pos: Point<Pixels>,
        mods: &Modifiers,
    ) {
        let Some((origin, cell)) = self.grid else {
            return;
        };
        // The encoder takes whole-pixel cells, as the vt does, so the position is scaled to
        // land in the same cell it's drawn in.
        let cw = (cell.width.as_f32() as u32).max(1);
        let ch = (cell.height.as_f32() as u32).max(1);
        let size = EncoderSize {
            screen_width: cw * self.cols as u32,
            screen_height: ch * self.rows as u32,
            cell_width: cw,
            cell_height: ch,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        };
        let Ok(mut event) = mouse::Event::new() else {
            return;
        };
        event
            .set_action(action)
            .set_button(button)
            .set_mods(keys::mods(mods))
            .set_position(mouse::Position {
                x: (pos.x - origin.x).as_f32() * cw as f32 / cell.width.as_f32(),
                y: (pos.y - origin.y).as_f32() * ch as f32 / cell.height.as_f32(),
            });
        self.mouse
            .set_options_from_terminal(&self.vt)
            .set_size(size);
        let mut out = Vec::new();
        if self.mouse.encode_to_vec(&event, &mut out).is_ok() && !out.is_empty() {
            self.write(&out);
        }
    }

    /// Shows the pointing hand while ⌘ is held over a link, which a ⌘-click opens.
    pub fn hover_link(&mut self, pos: Point<Pixels>, mods: &Modifiers, cx: &mut Context<Self>) {
        let over = mods.platform && self.inside(pos) && self.link_at(pos).is_some();
        if over != self.link_hover {
            self.link_hover = over;
            cx.notify();
        }
    }

    /// Whether `pos` is on the grid.
    fn inside(&self, pos: Point<Pixels>) -> bool {
        self.grid.is_some_and(|(origin, cell)| {
            let (x, y) = (pos.x - origin.x, pos.y - origin.y);
            x >= px(0.)
                && y >= px(0.)
                && x < cell.width * self.cols as f32
                && y < cell.height * self.rows as f32
        })
    }

    fn link_at(&mut self, pos: Point<Pixels>) -> Option<Link> {
        let (x, y) = self.cell_at(pos)?;
        let frame = self.snap.get_mut().frame(&self.vt).ok()?;
        let (line, at) = frame.line_at(x, y as usize)?;
        self.hyperlink(x, y).or_else(|| links::at(&line, at))
    }

    /// The link the program gave the text at (`x`, `y`), when it's one to a page.
    fn hyperlink(&self, x: u16, y: u16) -> Option<Link> {
        let (x, y) = self.screen_point((x, y));
        let cell = self
            .vt
            .grid_ref(VtPoint::Screen(PointCoordinate { x, y }))
            .ok()?;
        let mut buf = [0; 2048];
        let len = cell.hyperlink_uri(&mut buf).ok()?;
        let uri = std::str::from_utf8(buf.get(..len)?).ok()?;
        links::is_url(uri).then(|| Link::Url(uri.to_owned()))
    }

    pub(super) fn screen_point(&self, (x, y): (u16, u16)) -> (u16, u32) {
        let top = self.vt.scrollbar().map_or(0, |s| s.offset);
        (x, top as u32 + y as u32)
    }

    pub(super) fn mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        if ev.button == MouseButton::Right {
            cx.emit(TermEvent::Menu(ev.position));
            return;
        }
        if ev.modifiers.platform
            && ev.button == MouseButton::Left
            && let Some(link) = self.link_at(ev.position)
        {
            cx.emit(TermEvent::Link(link));
            return;
        }
        if self.reports_mouse(&ev.modifiers) {
            self.pressed = Some((ev.button, true));
            self.send_mouse(
                mouse::Action::Press,
                mouse_button(ev.button),
                ev.position,
                &ev.modifiers,
            );
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        let Some(cell) = self.cell_at(ev.position) else {
            return;
        };
        let at = self.screen_point(cell);
        self.pressed = Some((ev.button, false));
        self.mouse_down = true;
        let shift = ev.modifiers.shift && ev.click_count == 1;
        if shift && let Some(anchor) = self.selection_anchor(at) {
            self.drag_from = Some(anchor);
            self.press_at = None;
            self.select_to(at, ev.modifiers.alt);
            cx.notify();
            return;
        }
        let tracking = self.vt.is_mouse_tracking().unwrap_or(false);
        self.shift_click = (shift && tracking).then_some(ev.modifiers);
        self.drag_from = Some(at);
        self.press_at = Some(ev.position);
        let point = VtPoint::Screen(PointCoordinate { x: at.0, y: at.1 });
        let vt = &self.vt;
        let selection = match ev.click_count {
            1 => None,
            2 => vt
                .grid_ref(point)
                .ok()
                .and_then(|r| vt.select_word(SelectWordOptions::new(r)).ok().flatten()),
            _ => vt
                .grid_ref(point)
                .ok()
                .and_then(|r| vt.select_line(SelectLineOptions::new(r)).ok().flatten()),
        };
        let _ = vt.set_selection(selection.as_ref());
        if ev.click_count > 1 {
            self.drag_from = None;
        }
        cx.notify();
    }

    pub(super) fn mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hover_link(ev.position, &ev.modifiers, cx);
        if self.reports_mouse(&ev.modifiers) {
            let button = ev.pressed_button.and_then(mouse_button);
            self.send_mouse(mouse::Action::Motion, button, ev.position, &ev.modifiers);
            return;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            self.mouse_down = false;
            return;
        }
        let (Some(from), Some(cell), true) =
            (self.drag_from, self.cell_at(ev.position), self.mouse_down)
        else {
            return;
        };
        let to = self.screen_point(cell);
        if let Some(press) = self.press_at {
            if !drag_selects(press, ev.position, from, to) {
                return;
            }
            self.press_at = None;
        }
        self.select_to(to, ev.modifiers.alt);
        cx.notify();
    }

    /// The end of the selection a Shift-click at `at` stretches it from: the start, or the end
    /// for a click before the start.
    fn selection_anchor(&self, at: (u16, u32)) -> Option<(u16, u32)> {
        let vt = &self.vt;
        let sel = vt.selection().ok()??.to_ordered(vt, Order::Forward).ok()?;
        let point = |r| {
            let p = vt.point_from_grid_ref(&r, PointSpace::Screen).ok()??;
            Some((p.x, p.y))
        };
        let (start, end) = (point(sel.start())?, point(sel.end())?);
        Some(if (at.1, at.0) < (start.1, start.0) {
            end
        } else {
            start
        })
    }

    /// Stretches the drag's selection to `to`, a screen point.
    pub(super) fn select_to(&mut self, to: (u16, u32), rect: bool) {
        let Some(from) = self.drag_from else { return };
        let vt = &self.vt;
        let point = |(x, y): (u16, u32)| vt.grid_ref(VtPoint::Screen(PointCoordinate { x, y }));
        if let (Ok(a), Ok(b)) = (point(from), point(to)) {
            let _ = vt.set_selection(Some(&Selection::new(a, b, rect)));
        }
    }

    pub(super) fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pressed = None;
        if let Some(mods) = self.shift_click.take()
            && self.press_at.is_some()
        {
            self.mouse_down = false;
            let button = mouse_button(ev.button);
            self.send_mouse(mouse::Action::Press, button, ev.position, &mods);
            self.send_mouse(mouse::Action::Release, button, ev.position, &mods);
            cx.notify();
            return;
        }
        if self.reports_mouse(&ev.modifiers) {
            self.send_mouse(
                mouse::Action::Release,
                mouse_button(ev.button),
                ev.position,
                &ev.modifiers,
            );
            return;
        }
        self.mouse_down = false;
        cx.notify();
    }

    /// Ends a press that started here but was released elsewhere.
    pub(super) fn mouse_up_out(
        &mut self,
        ev: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((button, reported)) = self.pressed else {
            return;
        };
        if button != ev.button {
            return;
        }
        self.pressed = None;
        self.mouse_down = false;
        self.shift_click = None;
        if reported && let Some((origin, cell)) = self.grid {
            let clamp = |at: Pixels, n: u16, size: Pixels| {
                px(at.as_f32().clamp(0., size.as_f32() * (n as f32 - 0.5)))
            };
            let pos = origin
                + Point {
                    x: clamp(ev.position.x - origin.x, self.cols, cell.width),
                    y: clamp(ev.position.y - origin.y, self.rows, cell.height),
                };
            self.send_mouse(
                mouse::Action::Release,
                mouse_button(ev.button),
                pos,
                &ev.modifiers,
            );
        }
        cx.notify();
    }

    pub(super) fn scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((_, cell)) = self.grid else { return };
        self.scroll_side(ev, cell.width.as_f32());
        self.scroll_rest += ev.delta.pixel_delta(cell.height).y.as_f32();
        let lines = (self.scroll_rest / cell.height.as_f32()).trunc();
        if lines == 0. {
            return;
        }
        self.scroll_rest -= lines * cell.height.as_f32();
        let up = lines > 0.;
        let count = lines.abs() as usize;
        if self.reports_mouse(&ev.modifiers) {
            let button = if up {
                mouse::Button::Four
            } else {
                mouse::Button::Five
            };
            for _ in 0..count {
                self.send_mouse(
                    mouse::Action::Press,
                    Some(button),
                    ev.position,
                    &ev.modifiers,
                );
            }
        } else if self.vt.active_screen().ok() == Some(Screen::Alternate)
            && self.vt.mode(Mode::ALT_SCROLL).unwrap_or(false)
        {
            let arrow = if up {
                key::Key::ArrowUp
            } else {
                key::Key::ArrowDown
            };
            self.key_event
                .set_action(Action::Press)
                .set_key(arrow)
                .set_mods(key::Mods::empty())
                .set_consumed_mods(key::Mods::empty())
                .set_utf8(None::<String>)
                .set_unshifted_codepoint('\0');
            self.keys.set_options_from_terminal(&self.vt);
            let mut out = Vec::new();
            if self.keys.encode_to_vec(&self.key_event, &mut out).is_ok() {
                self.write(&out.repeat(count));
            }
        } else {
            let delta = if up {
                -(count as isize)
            } else {
                count as isize
            };
            self.vt.scroll_viewport(ScrollViewport::Delta(delta));
            cx.notify();
        }
    }

    /// Sends sideways scrolling to a program that reports the mouse, a wheel button press per
    /// column of `cell_width`: six to the left, seven to the right.
    fn scroll_side(&mut self, ev: &ScrollEvent, cell_width: f32) {
        if !self.reports_mouse(&ev.modifiers) {
            self.scroll_side_rest = 0.;
            return;
        }
        self.scroll_side_rest += ev.delta.pixel_delta(px(cell_width)).x.as_f32();
        let cols = (self.scroll_side_rest / cell_width).trunc();
        if cols == 0. {
            return;
        }
        self.scroll_side_rest -= cols * cell_width;
        let button = if cols > 0. {
            mouse::Button::Six
        } else {
            mouse::Button::Seven
        };
        for _ in 0..cols.abs() as usize {
            self.send_mouse(
                mouse::Action::Press,
                Some(button),
                ev.position,
                &ev.modifiers,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn a_drag_selects_once_it_goes_four_points_and_leaves_its_cell() {
        let press = point(px(100.), px(100.));
        assert!(!drag_selects(
            press,
            point(px(102.), px(101.)),
            (3, 1),
            (4, 1)
        ));
        assert!(!drag_selects(
            press,
            point(px(100.), px(110.)),
            (3, 1),
            (3, 1)
        ));
        assert!(drag_selects(
            press,
            point(px(104.), px(100.)),
            (3, 1),
            (4, 1)
        ));
    }
}
