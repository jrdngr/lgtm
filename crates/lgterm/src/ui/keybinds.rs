//! The Keybinds dialog: every shortcut, read only.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, rgb,
};

use super::Workspace;
use super::actions::{COMMANDS, display};
use super::overlay::{Overlay, backdrop};
use super::palette::chip;
use crate::theme;

/// Each section's commands, by palette name.
const SECTIONS: &[(&str, &[&str])] = &[
    (
        "TABS",
        &["New tab", "Close tab", "Next tab", "Previous tab"],
    ),
    (
        "SPLITS",
        &[
            "Split right",
            "Split down",
            "Close split",
            "Zoom split",
            "Fold split",
            "Next split",
            "Previous split",
            "Focus left",
            "Focus right",
            "Focus up",
            "Focus down",
        ],
    ),
    (
        "SPACES",
        &[
            "Split window right",
            "Split window down",
            "Next space",
            "Previous space",
        ],
    ),
    ("LAYOUTS", &["Next layout", "Previous layout"]),
    (
        "WINDOW",
        &[
            "Next waiting agent",
            "Messages",
            "Toggle sidebar",
            "Command palette",
            "Settings",
            "Find",
            "Bigger text",
            "Smaller text",
            "Reset text size",
            "Quit",
        ],
    ),
];

/// Shortcuts that aren't commands, added to the end of their section.
const EXTRAS: &[(&str, &str, &[&[&str]])] = &[
    ("TABS", "Go to tab", &[&["⌃", "1–9"]]),
    ("TABS", "Pick tab", &[&["⌘", "Click"]]),
    ("SPACES", "Go to space", &[&["⌘", "1–9"]]),
    ("SPACES", "Pick space", &[&["⌘", "Click"]]),
    ("SPACES", "Drop picked spaces", &[&["Esc"]]),
    ("LAYOUTS", "Go to layout", &[&["⌃", "⌘", "1–9"]]),
    ("TERMINAL", "Copy", &[&["⌘", "C"]]),
    ("TERMINAL", "Paste", &[&["⌘", "V"]]),
    ("TERMINAL", "Open link", &[&["⌘", "Click"]]),
];

/// A shortcut row: its name and each of its keys, as keycaps.
type Row = (&'static str, Vec<Vec<String>>);

/// Every section and its rows, in order.
fn sections() -> Vec<(&'static str, Vec<Row>)> {
    let mut out: Vec<(&'static str, Vec<Row>)> = SECTIONS
        .iter()
        .map(|(title, names)| {
            let rows = names
                .iter()
                .filter_map(|n| COMMANDS.iter().find(|c| c.name == *n))
                .map(|c| (c.name, c.keys.iter().map(|k| display(k)).collect()))
                .collect();
            (*title, rows)
        })
        .collect();
    for (title, name, keys) in EXTRAS {
        let row = (
            *name,
            keys.iter()
                .map(|k| k.iter().map(|s| s.to_string()).collect())
                .collect(),
        );
        match out.iter_mut().find(|(t, _)| t == title) {
            Some((_, rows)) => rows.push(row),
            None => out.push((title, vec![row])),
        }
    }
    out
}

impl Workspace {
    pub(super) fn open_keybinds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::Keybinds { .. })) {
            self.close_overlay(window, cx);
        } else {
            self.show_overlay(window, cx, |focus, _blur| Overlay::Keybinds {
                focus,
                _blur,
            });
        }
    }

    fn keybinds_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            self.close_overlay(window, cx);
            cx.stop_propagation();
        }
    }

    pub(super) fn render_keybinds(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Overlay::Keybinds { focus, .. }) = &self.overlay else {
            return None;
        };
        let section = |title: &'static str| {
            div()
                .pt(px(18.))
                .pb(px(6.))
                .text_size(theme::ui(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::TEXT_MUTED))
                .child(title)
        };
        let row = |(name, keys): Row| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(theme::ui(32.))
                .text_size(theme::ui(13.))
                .text_color(rgb(theme::TEXT))
                .border_b_1()
                .border_color(rgb(0x333333))
                .child(name)
                .child(
                    div().flex().items_center().gap(px(18.)).children(
                        keys.into_iter()
                            .map(|k| div().flex().gap(px(4.)).children(k.into_iter().map(chip))),
                    ),
                )
        };
        let body = sections().into_iter().flat_map(|(title, rows)| {
            std::iter::once(section(title)).chain(rows.into_iter().map(row))
        });
        let list_h = (window.viewport_size().height - px(220.)).max(px(120.));
        let dialog = div()
            .id("keybinds")
            .w(px(520.))
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .rounded(px(12.))
            .pt(px(18.))
            .pb(px(18.))
            .track_focus(focus)
            .on_key_down(cx.listener(Self::keybinds_key))
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                move |_, window, cx| {
                    window.focus(&focus, cx);
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .px(px(24.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(theme::ui(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::TEXT_STRONG))
                            .child("Keybinds"),
                    )
                    .child(
                        div()
                            .id("close-keybinds")
                            .text_size(theme::ui(18.))
                            .text_color(rgb(theme::TEXT_MUTED))
                            .cursor_pointer()
                            .child("×")
                            .on_click(cx.listener(|w, _, window, cx| w.close_overlay(window, cx))),
                    ),
            )
            .child(
                div()
                    .id("keybinds-list")
                    .max_h(list_h)
                    .overflow_y_scroll()
                    .child(div().px(px(24.)).children(body)),
            );
        Some(backdrop("keybinds-overlay", dialog.into_any_element(), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{EXTRAS, SECTIONS, sections};
    use crate::ui::actions::COMMANDS;

    #[test]
    fn every_command_with_a_key_is_listed_once() {
        for c in COMMANDS.iter().filter(|c| !c.keys.is_empty()) {
            let found = SECTIONS
                .iter()
                .flat_map(|(_, names)| names.iter())
                .filter(|n| **n == c.name)
                .count();
            assert_eq!(found, 1, "{} is listed {found} times", c.name);
        }
    }

    #[test]
    fn every_listed_name_is_a_command() {
        for name in SECTIONS.iter().flat_map(|(_, names)| names.iter()) {
            assert!(
                COMMANDS.iter().any(|c| c.name == *name),
                "no command {name}"
            );
        }
    }

    #[test]
    fn extras_join_their_section_or_start_one_at_the_end() {
        let s = sections();
        let titles: Vec<_> = s.iter().map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            ["TABS", "SPLITS", "SPACES", "LAYOUTS", "WINDOW", "TERMINAL"]
        );
        let tabs = &s[0].1;
        assert_eq!(tabs.last().unwrap().0, "Pick tab");
        let palette = s[4].1.iter().find(|r| r.0 == "Command palette").unwrap();
        assert_eq!(palette.1, [vec!["⇧", "⌘", "P"], vec!["⌘", "K"]]);
        assert_eq!(
            s[5].1.len(),
            EXTRAS.iter().filter(|e| e.0 == "TERMINAL").count()
        );
    }
}
