//! Finding text in a terminal's scrollback.

use std::time::Duration;

use ghostty_vt::search::Search;
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Styled, Subscription, Task, Window, div, px, rgb,
};

use super::TermView;
use crate::fonts;
use crate::input::{InputEvent, TextInput};
use crate::theme;

pub struct Find {
    query: Entity<TextInput>,
    _typed: Subscription,
    search: Search,
    total: usize,
    index: Option<usize>,
    /// A search for the query as typed, waiting for the typing to pause.
    pending: Option<Task<()>>,
}

/// How long typing pauses before the query is searched for.
const SEARCH_PAUSE: Duration = Duration::from_millis(120);

impl TermView {
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let Ok(search) = Search::new(&self.vt) else {
                return;
            };
            let query = cx.new(|cx| TextInput::new("", cx));
            let typed = cx.subscribe(&query, |t, _, ev, cx| {
                match ev {
                    InputEvent::Changed => t.find_soon(cx),
                    InputEvent::Submit => t.find_older(cx),
                }
                cx.notify();
            });
            self.find = Some(Find {
                query,
                _typed: typed,
                search,
                total: 0,
                index: None,
                pending: None,
            });
        }
        if let Some(f) = &self.find {
            let typing = f.query.focus_handle(cx);
            window.focus(&typing, cx);
        }
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        let _ = self.vt.set_selection(None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Moves to the next older match, or newer with `back`, and selects it.
    fn find_step(&mut self, back: bool) {
        let Some(f) = &mut self.find else { return };
        let vt = &self.vt;
        if f.search.run(vt).is_err() {
            return;
        }
        let moved = if back {
            f.search.select_prev(vt)
        } else {
            f.search.select_next(vt)
        };
        f.total = f.search.total_matches().unwrap_or(0);
        f.index = f.search.selected_index().ok().flatten();
        let selected = match moved {
            Ok(true) => f.search.selected_match(vt).ok().flatten(),
            _ => None,
        };
        let _ = vt.set_selection(selected.as_ref());
    }

    /// Moves to the next older match. A search still waiting runs now, landing on the newest.
    fn find_older(&mut self, cx: &Context<Self>) {
        match self.find.as_ref().is_some_and(|f| f.pending.is_some()) {
            true => self.find_query_changed(cx),
            false => self.find_step(false),
        }
    }

    /// Searches for the query once typing pauses.
    fn find_soon(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        f.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_PAUSE).await;
            let _ = this.update(cx, |t, cx| {
                t.find_query_changed(cx);
                cx.notify();
            });
        }));
    }

    /// Searches again for the current query, from the newest match.
    fn find_query_changed(&mut self, cx: &Context<Self>) {
        let Some(f) = &mut self.find else { return };
        f.pending = None;
        let needle = Some(f.query.read(cx).text()).filter(|q| !q.is_empty());
        let _ = f.search.set_needle(&self.vt, needle);
        f.total = 0;
        f.index = None;
        if needle.is_some() {
            self.find_step(false);
        } else {
            let _ = self.vt.set_selection(None);
        }
    }

    fn find_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        match k.key.as_str() {
            "escape" => self.close_find(window, cx),
            "up" => self.find_older(cx),
            "down" => self.find_step(true),
            "enter" if k.modifiers.shift => self.find_step(true),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.find.as_ref()?;
        let count = match (f.index, f.total) {
            (_, 0) if f.query.read(cx).text().is_empty() => String::new(),
            (Some(i), n) => format!("{}/{n}", i + 1),
            (None, n) => format!("0/{n}"),
        };
        Some(
            div()
                .absolute()
                .top(px(8.))
                .right(px(12.))
                .w(px(260.))
                .h(theme::ui(32.))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .bg(rgb(theme::DIALOG))
                .border_1()
                .border_color(rgb(theme::CARD_BORDER))
                .rounded(px(8.))
                .shadow_md()
                .font_family(fonts::ui())
                .text_size(theme::ui(13.))
                .text_color(rgb(theme::TEXT_STRONG))
                .on_key_down(cx.listener(Self::find_key))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().flex_1().min_w_0().h_full().child(f.query.clone()))
                .child(
                    div()
                        .flex_none()
                        .text_size(theme::ui(11.5))
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child(count),
                )
                .into_any_element(),
        )
    }
}
