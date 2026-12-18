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
    line: Option<WrappedLine>,
    selection: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

fn shape(
    text: &str,
    run: &TextRun,
    font_size: Pixels,
    width: Option<Pixels>,
    window: &Window,
) -> Option<WrappedLine> {
    let text: SharedString = text.to_owned().into();
    let run = TextRun {
        len: text.len(),
        ..run.clone()
    };
    window
        .text_system()
        .shape_text(text, font_size, &[run], width, None)
        .ok()?
        .into_iter()
        .next()
}

/// Where index `at` is, from the box's top left.
pub fn position(line: &WrappedLine, at: usize, line_height: Pixels) -> Point<Pixels> {
    line.position_for_index(at, line_height)
        .unwrap_or_else(|| point(line.width(), line.size(line_height).height - line_height))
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
            let lines = shape(&text, &run, font_size, width, window)
                .map_or(1, |l| l.wrap_boundaries().len() + 1);
            size(width.unwrap_or(px(0.)), line_height * lines as f32)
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
        let line = shape(
            &input.text,
            &run,
            font_size,
            Some(bounds.size.width),
            window,
        );
        let focused = input.focus.is_focused(window);
        let selected = input.selected.clone();
        let origin = bounds.origin;
        let mut selection = Vec::new();
        let mut cursor = None;
        if let Some(line) = &line
            && focused
        {
            let a = position(line, selected.start, lh);
            let b = position(line, selected.end, lh);
            if selected.is_empty() {
                let at = position(line, input.cursor(), lh);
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
            line,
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
        if let Some(line) = &prepaint.line {
            let _ = line.paint(
                bounds.origin,
                window.line_height(),
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
        }
        if let Some(cursor) = prepaint.cursor.take() {
            window.paint_quad(cursor);
        }
        let line = prepaint.line.take();
        let lh = window.line_height();
        self.input.update(cx, |i, _| {
            i.wrapped = line.map(|l| (l, lh));
            i.bounds = Some(bounds);
        });
    }
}
