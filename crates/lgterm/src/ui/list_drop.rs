//! Where a dragged space or group lands in the sidebar list: in or out of a group, and the
//! line that shows it.

use gpui::{Bounds, Pixels, Point, px};

use super::Workspace;
use super::space_drag::Target;
use crate::model::{GroupId, Space, SpaceId};

impl Workspace {
    /// A space's place in the sidebar: its row, or its group's card when the group is folded.
    pub(super) fn row_bounds(&self, id: SpaceId) -> Option<Bounds<Pixels>> {
        let d = &self.space_drop;
        let group = self.model.find_space(id)?.group;
        match group.filter(|g| self.collapsed.contains(&g.0)) {
            Some(g) => d.cards.get(&g).copied(),
            None => d.rows.get(&id).copied(),
        }
    }

    /// The place in the sidebar list `p` is above: before the first space whose row's middle
    /// is below it, or last.
    pub(super) fn list_index(&self, p: Point<Pixels>) -> usize {
        let spaces = &self.model.spaces;
        spaces
            .iter()
            .position(|s| {
                self.row_bounds(s.id)
                    .is_some_and(|b| p.y < b.origin.y + b.size.height / 2.)
            })
            .unwrap_or(spaces.len())
    }

    /// The group whose card is under `p`.
    pub(super) fn card_at(&self, p: Point<Pixels>) -> Option<GroupId> {
        self.space_drop
            .cards
            .iter()
            .find(|(g, b)| b.contains(&p) && self.model.find_group(**g).is_some())
            .map(|(g, _)| *g)
    }

    pub(super) fn group_target(&self, group: GroupId, p: Point<Pixels>) -> Option<Target> {
        if !self.space_drop.sidebar.is_some_and(|b| b.contains(&p)) {
            return None;
        }
        let spaces = &self.model.spaces;
        let mut index = self.list_index(p);
        // Inside another group, it goes before that group.
        if let Some(g) = spaces.get(index).and_then(|s| s.group)
            && index > 0
            && spaces[index - 1].group == Some(g)
        {
            index = spaces.iter().position(|s| s.group == Some(g))?;
        }
        let own = self.model.group_spaces(group);
        let first = spaces.iter().position(|s| s.group == Some(group))?;
        (index < first || index > first + own.len()).then_some(Target::Group(index))
    }

    /// The line in the sidebar where a space or group dropped before the space at `index`, in
    /// `group`, would land: inside a card when it joins that group, else outside cards.
    pub(super) fn drop_line(&self, index: usize, group: Option<GroupId>) -> Option<Bounds<Pixels>> {
        let d = &self.space_drop;
        let side = d.sidebar?;
        let spaces = &self.model.spaces;
        let bounds = |s: &Space| match s.group {
            Some(g) if s.group != group => d.cards.get(&g).copied(),
            _ => self.row_bounds(s.id),
        };
        let before = index.checked_sub(1).and_then(|i| spaces.get(i));
        let after = spaces.get(index);
        let ends_group = group.is_some()
            && before.is_some_and(|s| s.group == group)
            && after.is_none_or(|s| s.group != group);
        let y = match (after, before) {
            (Some(s), _) if !ends_group => bounds(s)?.origin.y - px(4.),
            (_, Some(s)) => bounds(s)?.bottom() + px(3.),
            _ => return None,
        };
        Some(Bounds::new(
            gpui::point(side.origin.x + px(8.), y),
            gpui::size(side.size.width - px(16.), px(2.)),
        ))
    }
}
