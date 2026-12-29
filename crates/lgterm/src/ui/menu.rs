//! Right-click menus: a terminal's, a tab's, a tab bar's, a space's, an empty slot's, a layout's,
//! and a group's. A space's has a submenu of groups to move it to.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, DragMoveEvent, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window,
    anchored, deferred, div, px, rgb,
};

use super::Workspace;
use super::actions::{self, COMMANDS};
use super::branch::Nothing;
use super::overlay::Overlay;
use super::rename::Target;
use crate::agents::Kind;
use crate::ipc::Place;
use crate::model::{GroupId, LayoutId, Model, SlotId, SpaceId, SplitId, Tab, TermId};
use crate::space_colors::{self, ROW, STEPS};
use crate::terminal::{Copy, Paste};
use crate::theme;

/// What a menu is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    Term(TermId),
    Tab(TermId),
    Tabs(SplitId),
    /// A space, and the slot whose title it was opened on.
    Space(SpaceId, Option<SlotId>),
    /// An empty slot.
    Slot(SlotId),
    Layout(LayoutId),
    Group(GroupId),
}

pub struct Menu {
    pub at: Point<Pixels>,
    pub target: For,
    /// The groups submenu is open.
    sub: bool,
    /// The shade the space colors show at.
    shade: i8,
}

#[derive(Clone, Copy)]
enum Item {
    Copy,
    Paste,
    SplitRight,
    SplitDown,
    Find,
    CloseTab,
    NewTerminal,
    NewAgent(Kind),
    NewSpace,
    Messages,
    Rename,
    RemoveFromWindow,
    RemoveSplit,
    Delete,
    LoadGroup,
    NewGroup,
    /// Opens the submenu of groups.
    MoveToGroup,
    JoinGroup(GroupId),
    RemoveFromGroup,
    Ungroup,
    Separator,
}

/// A separator's height, with its margins.
const SEPARATOR: f32 = 9.;
/// The space colors' height: two rows and the shade slider, with padding.
const SWATCHES: f32 = 7. + 16. + 6. + 16. + 8. + SLIDER + 7.;
/// A drag along the shade slider.
struct ShadeDrag;

/// The shade slider's height.
const SLIDER: f32 = 16.;

/// The first key of the palette command named `command`, as the palette shows it.
fn key(command: &str) -> String {
    COMMANDS
        .iter()
        .find(|c| c.name == command)
        .and_then(|c| c.keys.first())
        .map(|k| actions::display(k).concat())
        .unwrap_or_default()
}

impl Workspace {
    pub(super) fn open_menu(
        &mut self,
        target: For,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay_has_keyboard() {
            self.close_overlay(window, cx);
        }
        self.overlay = Some(Overlay::Menu(Menu {
            at,
            target,
            sub: false,
            shade: match target {
                For::Space(id, _) => self
                    .model
                    .find_space(id)
                    .map_or(0, |s| space_colors::parts(s.color).1),
                _ => 0,
            },
        }));
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::Menu(_))) {
            self.overlay = None;
            cx.notify();
        }
    }

    fn show_sub(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(Overlay::Menu(menu)) = &mut self.overlay
            && menu.sub != open
        {
            menu.sub = open;
            cx.notify();
        }
    }

    fn run_menu(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(item, Item::MoveToGroup | Item::Separator) {
            return self.show_sub(matches!(item, Item::MoveToGroup), cx);
        }
        let Some(Overlay::Menu(menu)) = self.overlay.take() else {
            return;
        };
        match (menu.target, item) {
            (For::Term(_), _) => {
                let action: Box<dyn gpui::Action> = match item {
                    Item::Copy => Box::new(Copy),
                    Item::Paste => Box::new(Paste),
                    Item::SplitRight => Box::new(actions::SplitRight),
                    Item::SplitDown => Box::new(actions::SplitDown),
                    Item::Find => Box::new(actions::Find),
                    _ => Box::new(actions::CloseTab),
                };
                self.focus_current(window, cx);
                window.dispatch_action(action, cx);
            }
            (For::Tab(id), Item::Rename) => {
                let text = self.term_label(Tab::Term(id));
                self.start_rename(Target::Term(id), text, window, cx);
            }
            (For::Tab(id), Item::CloseTab) => self.close(Tab::Term(id), window, cx),
            (For::Tabs(split), _) => {
                self.model.focus_split(split);
                let place = match item {
                    Item::NewSpace => Place::SpaceRight,
                    Item::Messages => return self.apply(window, cx, Model::show_messages),
                    Item::NewAgent(kind) => return self.open_agent(kind, window, cx),
                    _ => Place::Tab,
                };
                let _ = self.open(None, place, None, &[], true, window, cx);
            }
            (For::Space(id, _), Item::Rename) => {
                let text = self
                    .model
                    .find_space(id)
                    .map(|s| self.space_label(s))
                    .unwrap_or_default();
                self.start_rename(Target::Space(id), text, window, cx);
                self.rename_at(menu.at);
            }
            (For::Space(id, _), Item::RemoveFromWindow) => {
                self.apply(window, cx, |m| m.unassign(id))
            }
            (For::Space(_, Some(slot)) | For::Slot(slot), Item::RemoveSplit) => {
                self.confirm_remove_split(slot, window, cx)
            }
            (For::Layout(id), Item::Rename) => {
                if let Some(i) = self.model.layouts.iter().position(|l| l.id == id) {
                    self.model.select_layout(i);
                    let text = self.layout_label(i);
                    self.start_rename(Target::Layout(id), text, window, cx);
                    self.rename_at(menu.at);
                }
            }
            (For::Layout(id), Item::Delete) => self.confirm_delete_layout(id, window, cx),
            (For::Space(id, _), Item::Delete) => self.confirm_delete_space(id, window, cx),
            (For::Space(id, _), Item::NewGroup) => {
                if let Some(g) = self.model.new_group(id)
                    && !self.sidebar_icons()
                {
                    self.collapsed.remove(&g.0);
                    self.start_rename(Target::Group(g), String::new(), window, cx);
                } else {
                    self.focus_current(window, cx);
                }
            }
            (For::Space(id, _), Item::JoinGroup(g)) => {
                self.apply(window, cx, |m| m.move_to_group(id, g))
            }
            (For::Space(id, _), Item::RemoveFromGroup) => {
                self.apply(window, cx, |m| m.remove_from_group(id))
            }
            (For::Group(g), Item::LoadGroup) => self.apply(window, cx, |m| m.load_group(g)),
            (For::Group(g), Item::Rename) => {
                let text = self.model.find_group(g).map(|g| g.name.clone());
                self.start_rename(Target::Group(g), text.unwrap_or_default(), window, cx);
                self.rename_at(menu.at);
            }
            (For::Group(g), Item::Ungroup) => self.apply(window, cx, |m| m.ungroup(g)),
            _ => cx.notify(),
        }
    }

    /// Whether a slot can come out of the layout: it isn't the only one, and the terminals that
    /// close with it aren't the last ones.
    pub(super) fn removable(&self, slot: SlotId) -> bool {
        let slots = &self.model.layout().slots;
        let space = slots.find(slot).and_then(|s| s.space);
        slots.leaves().len() > 1 && (space.is_none() || self.model.spaces.len() > 1)
    }

    /// Closes the terminals of the space in a slot, then takes the slot out of the layout.
    pub(super) fn remove_slot(
        &mut self,
        slot: SlotId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let space = self.model.layout().slots.find(slot).and_then(|s| s.space);
        let tabs: Vec<_> = space
            .and_then(|id| self.model.find_space(id))
            .map(|s| s.tabs().collect())
            .unwrap_or_default();
        for tab in tabs {
            self.close(tab, window, cx);
        }
        self.apply(window, cx, |m| {
            m.remove_slot(slot);
        });
    }

    fn set_color(&mut self, space: SpaceId, color: usize, cx: &mut Context<Self>) {
        self.model.set_color(space, color);
        cx.notify();
    }

    fn items(&self, target: For, cx: &App) -> Vec<(Item, String, String)> {
        let named = |item, name: &str, command: &str| (item, name.to_owned(), key(command));
        match target {
            For::Term(id) => {
                let selected = self
                    .terms
                    .get(&id)
                    .is_some_and(|t| t.view.read(cx).can_copy());
                let mut items = Vec::new();
                if selected {
                    items.push((
                        Item::Copy,
                        "Copy".into(),
                        actions::display("cmd-c").concat(),
                    ));
                }
                items.extend([
                    (
                        Item::Paste,
                        "Paste".into(),
                        actions::display("cmd-v").concat(),
                    ),
                    named(Item::SplitRight, "Split right", "Split right"),
                    named(Item::SplitDown, "Split down", "Split down"),
                    named(Item::Find, "Find", "Find"),
                    named(Item::CloseTab, "Close tab", "Close tab"),
                ]);
                items
            }
            For::Tab(_) => vec![
                named(Item::Rename, "Rename", ""),
                named(Item::CloseTab, "Close tab", ""),
            ],
            For::Tabs(_) => vec![
                named(Item::NewTerminal, "New terminal", "New tab"),
                named(Item::NewAgent(Kind::Claude), "New claude", ""),
                named(Item::NewAgent(Kind::Codex), "New codex", ""),
                named(Item::NewSpace, "New space", ""),
                named(Item::Messages, "Messages", "Messages"),
            ],
            For::Space(id, slot) => {
                let mut items = vec![named(Item::Rename, "Rename", "")];
                if self.model.layout().slot_of(id).is_some() {
                    items.push(named(Item::RemoveFromWindow, "Remove from window", ""));
                }
                if slot.is_some_and(|s| self.removable(s)) {
                    items.push(named(Item::RemoveSplit, "Remove split", ""));
                }
                items.push(named(Item::Separator, "", ""));
                if !self.joinable(id).is_empty() {
                    items.push((Item::MoveToGroup, "Move to group".into(), "›".into()));
                }
                items.push(named(Item::NewGroup, "New group", ""));
                if self.model.find_space(id).is_some_and(|s| s.group.is_some()) {
                    items.push(named(Item::RemoveFromGroup, "Remove from group", ""));
                }
                if self.model.spaces.len() > 1 {
                    items.push(named(Item::Separator, "", ""));
                    items.push(named(Item::Delete, "Delete", ""));
                }
                items
            }
            For::Slot(slot) => [named(Item::RemoveSplit, "Remove split", "")]
                .into_iter()
                .filter(|_| self.removable(slot))
                .collect(),
            For::Layout(_) => {
                let mut items = vec![named(Item::Rename, "Rename", "")];
                if self.model.layouts.len() > 1 {
                    items.push(named(Item::Delete, "Delete", ""));
                }
                items
            }
            For::Group(_) => vec![
                named(Item::LoadGroup, "Load into layout", ""),
                named(Item::Rename, "Rename", ""),
                named(Item::Separator, "", ""),
                named(Item::Ungroup, "Ungroup", ""),
            ],
        }
    }

    /// The groups `space` could move to: every one but its own.
    fn joinable(&self, space: SpaceId) -> Vec<(GroupId, String)> {
        let own = self.model.find_space(space).and_then(|s| s.group);
        self.model
            .groups
            .iter()
            .filter(|g| Some(g.id) != own)
            .map(|g| (g.id, g.name.clone()))
            .collect()
    }

    /// A menu's list of rows.
    fn menu_list(
        &self,
        id: &'static str,
        head: Option<AnyElement>,
        items: Vec<(Item, String, String)>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rows = items.into_iter().enumerate().map(|(i, (item, name, key))| {
            if matches!(item, Item::Separator) {
                return div()
                    .h(px(1.))
                    .mx(px(2.))
                    .my(px((SEPARATOR - 1.) / 2.))
                    .bg(rgb(theme::CARD_BORDER))
                    .into_any_element();
            }
            let group = format!("{id}-item-{i}");
            let danger = matches!(item, Item::Delete);
            let opens = matches!(item, Item::MoveToGroup);
            let held = opens && matches!(&self.overlay, Some(Overlay::Menu(m)) if m.sub);
            div()
                .id((id, i))
                .group(group.clone())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(24.))
                .h(theme::ui(26.))
                .px(px(10.))
                .rounded(px(5.))
                .text_color(rgb(if danger { theme::DANGER } else { theme::TEXT }))
                .when(held, |d| {
                    d.bg(rgb(theme::FOCUS)).text_color(rgb(theme::BADGE_TEXT))
                })
                .hover(|s| {
                    s.bg(rgb(if danger { theme::DANGER } else { theme::FOCUS }))
                        .text_color(rgb(theme::BADGE_TEXT))
                })
                .cursor_pointer()
                .child(name)
                .child(
                    div()
                        .text_color(rgb(if held {
                            theme::BADGE_TEXT
                        } else {
                            theme::TEXT_MUTED
                        }))
                        .group_hover(group, |s| s.text_color(rgb(theme::BADGE_TEXT)))
                        .child(key),
                )
                .when(id == "menu-item", |d| {
                    d.on_hover(cx.listener(move |w, hovered: &bool, _, cx| {
                        if *hovered {
                            w.show_sub(opens, cx);
                        }
                    }))
                })
                .on_click(cx.listener(move |w, _, window, cx| w.run_menu(item, window, cx)))
                .into_any_element()
        });
        div()
            .id(id)
            .min_w(px(if id == "menu-item" { 200. } else { 150. }))
            .p(px(4.))
            .flex()
            .flex_col()
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::CARD_BORDER))
            .rounded(px(8.))
            .shadow_lg()
            .text_size(theme::ui(13.))
            .children(head)
            .children(rows)
    }

    pub(super) fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Overlay::Menu(menu)) = &self.overlay else {
            return None;
        };
        let (target, at, sub, shade) = (menu.target, menu.at, menu.sub, menu.shade);
        let items = self.items(target, cx);
        let swatches = match target {
            For::Space(id, _) => Some(self.swatches(id, shade, cx)),
            _ => None,
        };
        // The submenu's top lines up with its row.
        let mut top = if swatches.is_some() { SWATCHES } else { 0. };
        for (item, _, _) in &items {
            match item {
                Item::MoveToGroup => break,
                Item::Separator => top += SEPARATOR,
                _ => top += theme::ui(26.).as_f32(),
            }
        }
        let submenu = match target {
            For::Space(id, _) if sub => {
                let groups = self
                    .joinable(id)
                    .into_iter()
                    .map(|(g, name)| (Item::JoinGroup(g), name, String::new()))
                    .collect();
                Some(
                    self.menu_list("submenu-item", None, groups, cx)
                        .occlude()
                        .mt(px(top))
                        .ml(px(-4.)),
                )
            }
            _ => None,
        };
        let list = self
            .menu_list("menu-item", swatches, items, cx)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let menus = div()
            .flex()
            .items_start()
            .on_mouse_down_out(cx.listener(|w, _, _, cx| w.close_menu(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(list)
            .children(submenu);
        Some(deferred(anchored().position(at).snap_to_window().child(menus)).into_any_element())
    }

    /// The space colors at `shade`, the space's own ringed, and the shade slider under them.
    fn swatches(&self, space: SpaceId, shade: i8, cx: &mut Context<Self>) -> AnyElement {
        let current = self.model.find_space(space).map(|s| s.color);
        let swatch = |hue: usize| {
            let c = space_colors::index(hue, shade);
            div()
                .id(("swatch", c))
                .size(px(16.))
                .rounded(px(4.))
                .bg(rgb(theme::space_color(c)))
                .border_2()
                .border_color(rgb(if current == Some(c) {
                    theme::TEXT_STRONG
                } else {
                    theme::space_color(c)
                }))
                .cursor_pointer()
                .on_click(cx.listener(move |w, _, _, cx| w.set_color(space, c, cx)))
        };
        let rows = (0..space_colors::HUE_COUNT / ROW).map(|r| {
            div()
                .flex()
                .gap(px(6.))
                .children((r * ROW..(r + 1) * ROW).map(swatch))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(10.))
            .py(px(7.))
            .children(rows)
            .child(self.shade_slider(space, shade, cx))
            .into_any_element()
    }

    /// A track from darkest to brightest of the space's hue, with a knob on `shade`. A press
    /// or a drag over a step picks it.
    fn shade_slider(&self, space: SpaceId, shade: i8, cx: &mut Context<Self>) -> AnyElement {
        let hue = self
            .model
            .find_space(space)
            .map_or(0, |s| space_colors::parts(s.color).0);
        let end = |s: i8| {
            gpui::linear_color_stop(rgb(theme::space_color(space_colors::index(hue, s))), 0.)
        };
        let (dark, bright) = (end(STEPS[0]), end(STEPS[STEPS.len() - 1]));
        let track = div()
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .top(px(SLIDER / 2. - 2.))
            .h(px(4.))
            .rounded(px(2.))
            .bg(gpui::linear_gradient(
                90.,
                dark,
                gpui::LinearColorStop {
                    percentage: 1.,
                    ..bright
                },
            ));
        let stops = STEPS.into_iter().map(|step| {
            let knob = (step == shade).then(|| {
                div()
                    .size(px(12.))
                    .rounded_full()
                    .bg(rgb(theme::space_color(space_colors::index(hue, step))))
                    .border_2()
                    .border_color(rgb(theme::TEXT_STRONG))
            });
            div()
                .id(("shade", (step + 2) as usize))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |w, _, _, cx| w.set_shade(space, step, cx)),
                )
                .children(knob)
        });
        div()
            .id("shade-slider")
            .relative()
            .w(px(16. * ROW as f32 + 6. * (ROW - 1) as f32))
            .h(px(SLIDER))
            .mt(px(2.))
            // A drag keeps the pointer here: nothing under the menu or beside it reacts.
            .on_drag(ShadeDrag, |_, _, _, cx| cx.new(|_| Nothing))
            .on_drag_move(cx.listener(move |w, ev: &DragMoveEvent<ShadeDrag>, _, cx| {
                let b = ev.bounds;
                let at = (ev.event.position.x - b.origin.x) / b.size.width;
                let place = (at * STEPS.len() as f32).floor();
                let place = place.clamp(0., (STEPS.len() - 1) as f32) as usize;
                w.set_shade(space, STEPS[place], cx);
            }))
            .child(track)
            .child(div().absolute().inset_0().flex().children(stops))
            .into_any_element()
    }

    /// Shows the colors at `shade` and moves the space's color to it.
    fn set_shade(&mut self, space: SpaceId, shade: i8, cx: &mut Context<Self>) {
        let Some(Overlay::Menu(m)) = &mut self.overlay else {
            return;
        };
        if m.shade == shade {
            return;
        }
        m.shade = shade;
        if let Some(s) = self.model.find_space(space) {
            let hue = space_colors::parts(s.color).0;
            self.model.set_color(space, space_colors::index(hue, shade));
        }
        cx.notify();
    }
}
