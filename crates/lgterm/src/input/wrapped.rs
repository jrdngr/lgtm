//! Paints a text box that wraps its text onto as many lines as it needs, with the selection
//! and cursor.

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    InspectorElementId, LayoutId, PaintQuad, Pixels, Point, SharedString, Style, TextAlign,
    TextRun, Window, WrappedLine, fill, point, px, rgb, size,
};

use super::TextInput;
use crate::theme;

pub struct WrappedElement {
    pub input: Entity<TextInput>,
}

pub struct Prepaint {
    lines: Option<Lines>,
    selection: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

/// The text's lines as last drawn: one per line of text, each wrapped to the box's width.
pub struct Lines {
    /// Each line with the byte offset it starts at.
    rows: Vec<(usize, WrappedLine)>,
    lh: Pixels,
}

impl Lines {
    fn shape(
        text: &str,
        run: &TextRun,
        font_size: Pixels,
        width: Option<Pixels>,
        lh: Pixels,
        window: &Window,
    ) -> Lines {
        let text: SharedString = text.to_owned().into();
        let run = TextRun {
            len: text.len(),
            ..run.clone()
        };
        let shaped = window
            .text_system()
            .shape_text(text, font_size, &[run], width, None)
            .unwrap_or_default();
        let mut start = 0;
        let rows = shaped
            .into_iter()
            .map(|line| {
                let at = start;
                start += line.len() + 1;
                (at, line)
            })
            .collect();
        Lines { rows, lh }
    }

    fn height(&self) -> Pixels {
        let rows: usize = self
            .rows
            .iter()
            .map(|(_, l)| l.wrap_boundaries().len() + 1)
            .sum();
        self.lh * rows.max(1) as f32
    }

    /// Each line with its start and how far down the box it is.
    fn placed(&self) -> impl Iterator<Item = (usize, Pixels, &WrappedLine)> {
        let mut y = px(0.);
        self.rows.iter().map(move |(start, line)| {
            let top = y;
            y += line.size(self.lh).height;
            (*start, top, line)
        })
    }

    /// Where index `at` is, from the box's top left.
    pub fn position(&self, at: usize) -> Point<Pixels> {
        let Some((start, top, line)) = self.placed().take_while(|(s, ..)| *s <= at).last() else {
            return point(px(0.), px(0.));
        };
        let p = line
            .position_for_index(at - start, self.lh)
            .unwrap_or_else(|| point(line.width(), line.size(self.lh).height - self.lh));
        p + point(px(0.), top)
    }

    /// The index closest to `p`, from the box's top left.
    pub fn index_at(&self, p: Point<Pixels>) -> usize {
        let Some((start, top, line)) = self
            .placed()
            .take_while(|(_, top, _)| *top <= p.y)
            .last()
            .or_else(|| self.placed().next())
        else {
            return 0;
        };
        let local = point(p.x, p.y - top);
        start
            + line
                .closest_index_for_position(local, self.lh)
                .unwrap_or_else(|i| i)
    }
}

impl Element for WrappedElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let text = self.input.read(cx).text.clone();
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = style.to_run(text.len());
        let line_height = window.line_height();
        let mut layout = Style::default();
        layout.size.width = gpui::relative(1.).into();
        let id = window.request_measured_layout(layout, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let lines = Lines::shape(&text, &run, font_size, width, line_height, window);
            size(width.unwrap_or(px(0.)), lines.height())
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let input = self.input.read(cx);
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = style.to_run(input.text.len());
        let lh = window.line_height();
        let lines = Lines::shape(
            &input.text,
            &run,
            font_size,
            Some(bounds.size.width),
            lh,
            window,
        );
        let focused = input.focus.is_focused(window);
        let selected = input.selected.clone();
        let origin = bounds.origin;
        let mut selection = Vec::new();
        let mut cursor = None;
        if focused {
            let a = lines.position(selected.start);
            let b = lines.position(selected.end);
            if selected.is_empty() {
                let at = lines.position(input.cursor());
                cursor = Some(fill(
                    Bounds::new(origin + at, size(px(1.5), lh)),
                    rgb(theme::TEXT),
                ));
            } else {
                let mut y = a.y;
                while y <= b.y {
                    let left = if y == a.y { a.x } else { px(0.) };
                    let right = if y == b.y { b.x } else { bounds.size.width };
                    selection.push(fill(
                        Bounds::from_corners(
                            origin + point(left, y),
                            origin + point(right, y + lh),
                        ),
                        rgb(theme::SELECTION),
                    ));
                    y += lh;
                }
            }
        }
        Prepaint {
            lines: Some(lines),
            selection,
            cursor,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.input.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for quad in prepaint.selection.drain(..) {
            window.paint_quad(quad);
        }
        if let Some(lines) = &prepaint.lines {
            for (_, top, line) in lines.placed() {
                let _ = line.paint(
                    bounds.origin + point(px(0.), top),
                    lines.lh,
                    TextAlign::Left,
                    Some(bounds),
                    window,
                    cx,
                );
            }
        }
        if let Some(cursor) = prepaint.cursor.take() {
            window.paint_quad(cursor);
        }
        let lines = prepaint.lines.take();
        self.input.update(cx, |i, _| {
            i.wrapped = lines;
            i.bounds = Some(bounds);
        });
    }
}
