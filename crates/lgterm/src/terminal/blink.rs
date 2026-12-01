//! A blinking cursor: shown and hidden in turn while the terminal has focus, and shown from
//! the start of each half when a key goes in.

use std::time::{Duration, Instant};

use gpui::{Context, WeakEntity};

use super::TermView;

/// How long the cursor stays shown, then hidden.
const HALF: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Blink {
    /// When the shown half last started.
    from: Option<Instant>,
    /// A repaint is set for the next half.
    ticking: bool,
}

impl Blink {
    /// Shows the cursor and starts the blink over, as on a key.
    pub fn restart(&mut self) {
        self.from = Some(Instant::now());
    }

    /// Whether a blinking cursor shows now. Sets a repaint for when that changes.
    pub fn on(&mut self, cx: &mut Context<TermView>) -> bool {
        let from = *self.from.get_or_insert_with(Instant::now);
        let since = from.elapsed();
        let half = since.as_millis() / HALF.as_millis();
        if !self.ticking {
            self.ticking = true;
            let wait = HALF * (half as u32 + 1) - since;
            cx.spawn(async move |this: WeakEntity<TermView>, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |t, cx| {
                    t.blink.ticking = false;
                    cx.notify();
                });
            })
            .detach();
        }
        half.is_multiple_of(2)
    }
}
