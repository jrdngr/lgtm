//! A vertical scrollbar for a scrolling div: a thumb that shows where the view is and drags.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, ScrollHandle,
    Styled, canvas, div, fill, point, px, rgb, size,
};

/// Width of the track, and its gap from the right edge.
const WIDTH: f32 = 6.;
const INSET: f32 = 8.;
const MIN_THUMB: f32 = 24.;

#[derive(Clone, Default)]
pub struct Scrollbar {
    pub handle: ScrollHandle,
    /// Pointer y and scroll offset when a thumb drag began.
    drag: Rc<Cell<Option<(f32, f32)>>>,
}

/// The thumb's top and height within a track `view` tall, or None when nothing scrolls.
/// `offset` is the scroll handle's y offset: 0 at the top, -`max` at the bottom.
fn thumb(view: f32, max: f32, offset: f32) -> Option<(f32, f32)> {
    if max <= 0. || view <= 0. {
        return None;
    }
    let h = (view * view / (view + max)).max(MIN_THUMB).min(view);
    let top = (-offset / max).clamp(0., 1.) * (view - h);
    Some((top, h))
}

impl Scrollbar {
    fn geometry(&self) -> Option<(Bounds<Pixels>, f32, f32, f32)> {
        let b = self.handle.bounds();
        let max = self.handle.max_offset().y.as_f32();
        let (top, h) = thumb(b.size.height.as_f32(), max, self.handle.offset().y.as_f32())?;
        Some((b, max, top, h))
    }

    /// The track, to sit absolutely over the right edge of the scrolling div's parent.
    pub fn track(&self) -> impl IntoElement {
        let paint = self.clone();
        let press = self.clone();
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(INSET))
            .w(px(WIDTH))
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                let Some((b, max, top, h)) = press.geometry() else {
                    return;
                };
                cx.stop_propagation();
                let y = (ev.position.y - b.origin.y).as_f32();
                if y < top || y > top + h {
                    let at = ((y - h / 2.) / (b.size.height.as_f32() - h)).clamp(0., 1.);
                    press.handle.set_offset(point(px(0.), px(-at * max)));
                    window.refresh();
                }
                let offset = press.handle.offset().y.as_f32();
                press.drag.set(Some((ev.position.y.as_f32(), offset)));
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let Some((_, _, top, h)) = paint.geometry() else {
                            return;
                        };
                        window.paint_quad(fill(bounds, rgb(0x2a2a2a)).corner_radii(px(WIDTH / 2.)));
                        let thumb = Bounds::new(
                            point(bounds.origin.x, bounds.origin.y + px(top)),
                            size(bounds.size.width, px(h)),
                        );
                        window.paint_quad(fill(thumb, rgb(0x5c5c5c)).corner_radii(px(WIDTH / 2.)));
                    },
                )
                .size_full(),
            )
    }

    /// Moves the view to follow a thumb drag. Returns whether it moved.
    pub fn drag_to(&self, y: Pixels) -> bool {
        let Some((y0, offset0)) = self.drag.get() else {
            return false;
        };
        let Some((b, max, _, h)) = self.geometry() else {
            return false;
        };
        let travel = b.size.height.as_f32() - h;
        if travel <= 0. {
            return false;
        }
        let offset = (offset0 - (y.as_f32() - y0) * max / travel).clamp(-max, 0.);
        self.handle.set_offset(point(px(0.), px(offset)));
        true
    }

    pub fn end_drag(&self) {
        self.drag.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::thumb;

    #[test]
    fn no_thumb_when_everything_fits() {
        assert_eq!(thumb(400., 0., 0.), None);
    }

    #[test]
    fn thumb_size_matches_the_visible_share_and_moves_with_the_offset() {
        assert_eq!(thumb(400., 400., 0.), Some((0., 200.)));
        assert_eq!(thumb(400., 400., -200.), Some((100., 200.)));
        assert_eq!(thumb(400., 400., -400.), Some((200., 200.)));
    }

    #[test]
    fn long_content_keeps_the_thumb_grabbable() {
        let (top, h) = thumb(100., 100_000., -100_000.).unwrap();
        assert_eq!(h, 24.);
        assert_eq!(top, 76.);
    }
}
