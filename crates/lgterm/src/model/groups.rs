//! Groups of spaces: making them, moving spaces in and out, and loading one into the shown
//! layout. A group's spaces stay next to each other in the sidebar list, and a group with no
//! spaces left goes away.

use super::{Group, GroupId, Model, SpaceId};

impl Model {
    pub fn find_group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// A group's spaces, top to bottom.
    pub fn group_spaces(&self, id: GroupId) -> Vec<SpaceId> {
        self.spaces
            .iter()
            .filter(|s| s.group == Some(id))
            .map(|s| s.id)
            .collect()
    }

    fn group_of(&self, space: SpaceId) -> Option<GroupId> {
        self.find_space(space).and_then(|s| s.group)
    }

    /// Puts `space` in a new group named "Group N", with the lowest N no group has.
    pub fn new_group(&mut self, space: SpaceId) -> Option<GroupId> {
        self.find_space(space)?;
        let n = (1..)
            .find(|n| {
                let name = format!("Group {n}");
                self.groups.iter().all(|g| g.name != name)
            })
            .expect("a free number");
        let id = GroupId(self.id());
        self.groups.push(Group {
            id,
            name: format!("Group {n}"),
        });
        self.set_group(space, Some(id));
        self.tidy_groups();
        Some(id)
    }

    /// Puts `space` last in `group`.
    pub fn move_to_group(&mut self, space: SpaceId, group: GroupId) {
        if self.find_group(group).is_none() || self.group_of(space) == Some(group) {
            return;
        }
        let after = self
            .spaces
            .iter()
            .rposition(|s| s.group == Some(group))
            .map_or(self.spaces.len(), |i| i + 1);
        self.set_group(space, Some(group));
        self.move_space(space, after);
        self.tidy_groups();
    }

    /// Takes `space` out of its group, to just below it.
    pub fn remove_from_group(&mut self, space: SpaceId) {
        let Some(group) = self.group_of(space) else {
            return;
        };
        let after = self
            .spaces
            .iter()
            .rposition(|s| s.group == Some(group))
            .map_or(self.spaces.len(), |i| i + 1);
        self.move_space(space, after);
        self.set_group(space, None);
        self.tidy_groups();
    }

    /// Ends a group, leaving its spaces where they are.
    pub fn ungroup(&mut self, group: GroupId) {
        for s in &mut self.spaces {
            if s.group == Some(group) {
                s.group = None;
            }
        }
        self.tidy_groups();
    }

    /// Renames a group. An empty name keeps the old one.
    pub fn rename_group(&mut self, group: GroupId, name: Option<String>) {
        if let (Some(g), Some(name)) = (self.groups.iter_mut().find(|g| g.id == group), name) {
            g.name = name;
        }
    }

    /// Moves a space to before the space now at `to` in the sidebar list (or last), in
    /// `group` or in none.
    pub fn place_space(&mut self, space: SpaceId, to: usize, group: Option<GroupId>) {
        if group.is_some_and(|g| self.find_group(g).is_none()) {
            return;
        }
        self.set_group(space, group);
        self.move_space(space, to);
        self.tidy_groups();
    }

    /// Moves a group's spaces, together, to before the space now at `to` (or last).
    pub fn move_group(&mut self, group: GroupId, to: usize) {
        let before = self.spaces.get(to).map(|s| s.id);
        if before.is_some_and(|b| self.group_of(b) == Some(group)) {
            return;
        }
        let (moving, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.spaces)
            .into_iter()
            .partition(|s| s.group == Some(group));
        let at = before
            .and_then(|b| rest.iter().position(|s| s.id == b))
            .unwrap_or(rest.len());
        rest.splice(at..at, moving);
        self.spaces = rest;
        self.tidy_groups();
    }

    /// Puts a group's spaces, top to bottom, in the shown layout's slots in reading order, and
    /// focuses the first. Spaces past the last slot stay out; slots past the last space keep
    /// what they show.
    pub fn load_group(&mut self, group: GroupId) {
        let slots = self.slots_in_order();
        let spaces = self.group_spaces(group);
        for (&slot, &space) in slots.iter().zip(&spaces) {
            self.assign(slot, space);
        }
        if let Some(&first) = slots.first().filter(|_| !spaces.is_empty()) {
            self.focus_slot(first);
        }
    }

    fn set_group(&mut self, space: SpaceId, group: Option<GroupId>) {
        if let Some(s) = self.find_space_mut(space) {
            s.group = group;
        }
    }

    /// Drops groups with no spaces and spaces' groups that don't exist, and gathers each
    /// group's spaces at its first one.
    pub fn tidy_groups(&mut self) {
        let groups = &self.groups;
        for s in &mut self.spaces {
            if s.group.is_some_and(|g| groups.iter().all(|x| x.id != g)) {
                s.group = None;
            }
        }
        let spaces = &self.spaces;
        self.groups
            .retain(|g| spaces.iter().any(|s| s.group == Some(g.id)));
        let mut order: Vec<usize> = Vec::with_capacity(self.spaces.len());
        for (i, s) in self.spaces.iter().enumerate() {
            match s.group {
                None => order.push(i),
                Some(g) if !order.iter().any(|&j| self.spaces[j].group == Some(g)) => order
                    .extend((i..self.spaces.len()).filter(|&j| self.spaces[j].group == Some(g))),
                Some(_) => {}
            }
        }
        let mut old: Vec<Option<_>> = std::mem::take(&mut self.spaces)
            .into_iter()
            .map(Some)
            .collect();
        self.spaces = order.into_iter().filter_map(|i| old[i].take()).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Axis, TermId};

    fn space_of(m: &Model, t: TermId) -> SpaceId {
        m.space_of(t.into()).unwrap().id
    }

    fn add(m: &mut Model) -> SpaceId {
        let t = m.add_space_behind();
        space_of(m, t)
    }

    fn order(m: &Model) -> Vec<SpaceId> {
        m.spaces.iter().map(|s| s.id).collect()
    }

    fn shown_in_order(m: &Model) -> Vec<Option<SpaceId>> {
        let layout = m.layout();
        m.slots_in_order()
            .into_iter()
            .map(|s| layout.slots.find(s).unwrap().space)
            .collect()
    }

    #[test]
    fn loading_fills_slots_in_reading_order_and_leaves_the_rest() {
        // a and d stacked on the left, b tall on the right: reading order is a, b, d.
        let (mut m, a) = Model::new();
        let b = m.split_slot_with_space(Axis::Row);
        m.focus_term(a);
        m.split_slot(Axis::Column);
        let d = m.new_tab();
        let d = space_of(&m, d);
        let x = add(&mut m);
        let y = add(&mut m);
        let g = m.new_group(x).unwrap();
        m.move_to_group(y, g);

        m.load_group(g);
        assert_eq!(shown_in_order(&m), [Some(x), Some(y), Some(d)]);
        assert_eq!(m.layout().slot().space, Some(x));

        let (a, b) = (space_of(&m, a), space_of(&m, b));
        m.move_to_group(a, g);
        m.move_to_group(b, g);
        m.load_group(g);
        assert_eq!(shown_in_order(&m), [Some(x), Some(y), Some(a)]);
        assert!(m.is_valid());
    }

    #[test]
    fn a_groups_spaces_stay_together_and_it_ends_with_its_last_space() {
        let (mut m, t) = Model::new();
        let s1 = space_of(&m, t);
        let s2 = add(&mut m);
        let s3 = add(&mut m);
        let g = m.new_group(s1).unwrap();
        m.move_to_group(s3, g);
        assert_eq!(order(&m), [s1, s3, s2]);
        assert_eq!(m.group_spaces(g), [s1, s3]);

        m.remove_from_group(s1);
        assert_eq!(order(&m), [s3, s1, s2]);
        m.remove_from_group(s3);
        assert!(m.groups.is_empty());
        assert!(m.is_valid());
    }

    #[test]
    fn dropping_in_the_list_joins_or_leaves_groups_and_groups_move_whole() {
        let (mut m, t) = Model::new();
        let s1 = space_of(&m, t);
        let s2 = add(&mut m);
        let s3 = add(&mut m);
        let s4 = add(&mut m);
        let g = m.new_group(s2).unwrap();
        m.move_to_group(s3, g);
        assert_eq!(m.find_group(g).unwrap().name, "Group 1");

        m.place_space(s4, 1, Some(g));
        assert_eq!(order(&m), [s1, s4, s2, s3]);
        assert_eq!(m.group_spaces(g), [s4, s2, s3]);

        m.place_space(s2, 0, None);
        assert_eq!(order(&m), [s2, s1, s4, s3]);
        assert_eq!(m.group_spaces(g), [s4, s3]);

        m.move_group(g, 0);
        assert_eq!(order(&m), [s4, s3, s2, s1]);
        m.move_group(g, 4);
        assert_eq!(order(&m), [s2, s1, s4, s3]);
    }
}
