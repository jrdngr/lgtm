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
}

impl Strips {
    /// `split`'s scroll place, moved to show the active tab when another one became active or
    /// tabs came or went.
    pub(super) fn scroll(&self, split: &Split) -> ScrollHandle {
        let now = (split.active, split.tabs.len());
        let mut strips = self.0.borrow_mut();
        let strip = strips.entry(split.id).or_default();
        if strip.drawn.replace(now) != Some(now) {
            strip.handle.scroll_to_item(split.active);
        }
        strip.handle.clone()
    }
}
