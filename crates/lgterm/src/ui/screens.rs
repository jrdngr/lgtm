//! Showing each set of displays the layout last shown on it. Displays are checked every
//! second, and a new set counts once it's the same on two checks running, since plugging in
//! or out passes through sets in between.

use std::time::Duration;

use gpui::{App, Context, Window};

use super::Workspace;
use crate::model::screens_key;

const CHECK_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Screens {
    /// The set of displays the shown layout is for.
    current: Option<String>,
    /// A new set seen on the last check.
    seen: Option<String>,
}

fn displays_now(cx: &App) -> Option<String> {
    let sizes: Vec<(f32, f32)> = cx
        .displays()
        .iter()
        .map(|d| {
            let s = d.bounds().size;
            (s.width.as_f32(), s.height.as_f32())
        })
        .collect();
    (!sizes.is_empty()).then(|| screens_key(&sizes))
}

impl Workspace {
    pub(super) fn watch_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                if this
                    .update_in(cx, |w, window, cx| w.check_screens(window, cx))
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
        .detach();
    }

    fn check_screens(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(now) = displays_now(cx) else { return };
        let first = self.screens.current.is_none();
        if self.screens.current.as_ref() != Some(&now) {
            if !first && self.screens.seen.as_ref() != Some(&now) {
                self.screens.seen = Some(now);
                return;
            }
            self.screens.current = Some(now.clone());
            if self.settings.layout_per_screens && self.model.show_for_screens(&now) {
                self.apply(window, cx, |_| {});
                self.dirty = true;
                cx.notify();
            }
        }
        self.screens.seen = None;
        if self.model.note_screens(&now) {
            self.dirty = true;
        }
    }
}
