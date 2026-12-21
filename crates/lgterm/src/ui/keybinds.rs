//! The Keybinds dialog: every shortcut, read only.

use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, ParentElement,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, rgb,
};

use super::Workspace;
use super::actions::{COMMANDS, display};
use super::overlay::{Overlay, backdrop};
use super::palette::{chip, magnifier};
use super::scrollbar::Scrollbar;
use crate::input::TextInput;
use crate::theme;

/// Each section's commands, by palette name.
const SECTIONS: &[(&str, &[&str])] = &[
    (
        "TABS",
        &[
            "New tab",
            "Close tab",
            "Reopen closed tab",
            "Next tab",
            "Previous tab",
        ],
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

/// Dialog widths, and the window width from which the dialog shows two columns.
const ONE_COLUMN: f32 = 520.;
const TWO_COLUMNS: f32 = 980.;
const TWO_COLUMNS_FROM: f32 = 1100.;

/// Splits the sections, in order, where the two columns come out closest in height.
fn halves(sections: Vec<(&'static str, Vec<Row>)>) -> [Vec<(&'static str, Vec<Row>)>; 2] {
    let weights: Vec<usize> = sections.iter().map(|(_, rows)| rows.len() + 2).collect();
    let total: usize = weights.iter().sum();
    let at = (0..=weights.len())
        .min_by_key(|&k| {
            let left: usize = weights[..k].iter().sum();
            // On a tie, the left column is the taller.
            (left.max(total - left), std::cmp::Reverse(k))
        })
        .unwrap_or(0);
    let mut left = sections;
    let right = left.split_off(at);
    [left, right]
}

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

/// The rows whose name, section or keys hold every word of `query`, under their sections.
fn matching(sections: Vec<(&'static str, Vec<Row>)>, query: &str) -> Vec<(&'static str, Vec<Row>)> {
    let query = query.to_lowercase();
    let mut out = sections;
    for (title, rows) in &mut out {
        rows.retain(|(name, keys)| {
            let keys: Vec<String> = keys.iter().map(|k| k.concat()).collect();
            let row = format!("{title} {name} {}", keys.join(" ")).to_lowercase();
            query.split_whitespace().all(|word| row.contains(word))
        });
    }
    out.retain(|(_, rows)| !rows.is_empty());
    out
}

/// The dialog while it's up.
pub struct Keybinds {
    query: Entity<TextInput>,
    focus: FocusHandle,
    bar: Scrollbar,
    _blur: Subscription,
    _query: Subscription,
}

impl Workspace {
    pub(super) fn open_keybinds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::Keybinds(_))) {
            self.close_overlay(window, cx);
            return;
        }
        let query = cx.new(|cx| TextInput::new("", cx));
        let changes = cx.subscribe(&query, |_, _, _, cx| cx.notify());
        let typing = query.focus_handle(cx);
        self.show_overlay(window, cx, |focus, blur| {
            Overlay::Keybinds(Keybinds {
                query,
                focus,
                bar: Scrollbar::default(),
                _blur: blur,
                _query: changes,
            })
        });
        window.focus(&typing, cx);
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
        let Some(Overlay::Keybinds(Keybinds {
            query, focus, bar, ..
        })) = &self.overlay
        else {
            return None;
        };
        let shown = matching(sections(), query.read(cx).text());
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
        let column = |sections: Vec<(&'static str, Vec<Row>)>| {
            div()
                .flex_1()
                .min_w_0()
                .children(sections.into_iter().flat_map(|(title, rows)| {
                    std::iter::once(section(title)).chain(rows.into_iter().map(row))
                }))
        };
        let viewport = window.viewport_size();
        let two = viewport.width >= px(TWO_COLUMNS_FROM);
        let body = div().flex().gap(px(36.)).px(px(24.));
        let body = if two {
            body.children(halves(shown).map(column))
        } else {
            body.child(column(shown))
        };
        let list_h = (viewport.height - px(220.)).max(px(120.));
        let dialog = div()
            .id("keybinds")
            .w(px(if two { TWO_COLUMNS } else { ONE_COLUMN }))
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .rounded(px(12.))
            .pt(px(18.))
            .pb(px(18.))
            .track_focus(focus)
            .on_key_down(cx.listener(Self::keybinds_key))
            .on_mouse_move({
                let bar = bar.clone();
                move |ev: &MouseMoveEvent, window, _| {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        bar.end_drag();
                    } else if bar.drag_to(ev.position.y) {
                        window.refresh();
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, {
                let bar = bar.clone();
                move |_, _, _| bar.end_drag()
            })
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
                            .ml_auto()
                            .mr(px(16.))
                            .w(px(240.))
                            .h(theme::ui(28.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(theme::CARD_BORDER))
                            .bg(rgb(theme::CARD))
                            .text_size(theme::ui(13.))
                            .text_color(rgb(theme::TEXT_STRONG))
                            .child(magnifier())
                            .child(div().flex_1().min_w_0().h_full().child(query.clone())),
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
                    .relative()
                    .child(
                        div()
                            .id("keybinds-list")
                            .max_h(list_h)
                            .overflow_y_scroll()
                            .track_scroll(&bar.handle)
                            .child(body),
                    )
                    .child(bar.track()),
            );
        Some(backdrop("keybinds-overlay", dialog.into_any_element(), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{EXTRAS, SECTIONS, halves, matching, sections};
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

    #[test]
    fn a_search_keeps_rows_holding_every_word_in_their_name_section_or_keys() {
        let names = |q: &str| -> Vec<&str> {
            matching(sections(), q)
                .iter()
                .flat_map(|(_, rows)| rows.iter().map(|r| r.0))
                .collect()
        };
        assert_eq!(names("tab close"), ["Close tab", "Reopen closed tab"]);
        assert!(names("⌘k").contains(&"Command palette"));
        assert_eq!(names("layouts next"), ["Next layout"]);
        assert!(names("zzz").is_empty());
    }

    #[test]
    fn halves_keep_section_order_and_balance_rows() {
        let [left, right] = halves(sections());
        let titles: Vec<_> = left.iter().chain(&right).map(|(t, _)| *t).collect();
        assert_eq!(
            titles,
            ["TABS", "SPLITS", "SPACES", "LAYOUTS", "WINDOW", "TERMINAL"]
        );
        let height =
            |c: &[(&str, Vec<super::Row>)]| -> usize { c.iter().map(|(_, r)| r.len() + 2).sum() };
        assert_eq!(left.last().unwrap().0, "SPACES");
        assert_eq!((height(&left), height(&right)), (31, 22));
    }
}
