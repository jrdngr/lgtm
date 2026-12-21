//! Where each split's tab strip is scrolled to.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::ScrollHandle;

use crate::model::{Split, SplitId};

#[derive(Default)]
pub(super) struct Strips(RefCell<HashMap<SplitId, Strip>>);

#[derive(Default)]
struct Strip {
    handle: ScrollHandle,
    /// The active tab and the number of tabs it was last drawn for.
    drawn: Option<(usize, usize)>,
    /// It was scrolled by hand since.
    loose: bool,
}

impl Strips {
    /// `split`'s scroll place, kept on the active tab until it's scrolled by hand, and again
    /// once another tab becomes active or tabs come or go.
    pub(super) fn scroll(&self, split: &Split) -> ScrollHandle {
        let now = Some((split.active, split.tabs.len()));
        let mut strips = self.0.borrow_mut();
        let strip = strips.entry(split.id).or_default();
        if strip.drawn != now {
            strip.drawn = now;
            strip.loose = false;
        }
        if !strip.loose {
            strip.handle.scroll_to_item(split.active);
        }
        strip.handle.clone()
    }

    /// Notes that `split`'s tabs were scrolled by hand.
    pub(super) fn loosen(&self, split: SplitId) {
        if let Some(strip) = self.0.borrow_mut().get_mut(&split) {
            strip.loose = true;
        }
    }
}
