//! Renaming a layout, group or space in place in the sidebar, or a tab in its tab bar.
//! The badges-only sidebar has no room for names, so there the field floats beside it.

use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Point, Styled, Subscription, Window, anchored, deferred,
    div, point, px, rgb,
};

use super::Workspace;
use super::overlay::Overlay;
use crate::input::{InputEvent, TextInput};
use crate::model::{GroupId, LayoutId, SpaceId, TermId};
use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Layout(LayoutId),
    Group(GroupId),
    Space(SpaceId),
    Term(TermId),
}

pub struct Rename {
    pub target: Target,
    input: Entity<TextInput>,
    /// Where the floating field lines up, in the badges-only sidebar.
    at: Point<Pixels>,
    /// Saves the name when the keyboard goes elsewhere, like on a click off the field.
    _blur: Subscription,
    _submit: Subscription,
}

impl Workspace {
    pub(super) fn start_rename(
        &mut self,
        target: Target,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_rename(true, cx);
        let fit = matches!(target, Target::Term(_));
        let input = cx.new(|cx| {
            let input = TextInput::new(text, cx);
            if fit { input.fit() } else { input }
        });
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
        let blur = cx.on_focus_out(&focus, window, |w, _, window, cx| {
            if window.is_window_active() {
                w.finish_rename(true, cx);
                cx.notify();
            }
        });
        let submit = cx.subscribe_in(&input, window, |w, _, ev, window, cx| {
            if let InputEvent::Submit = ev {
                w.finish_rename(true, cx);
                w.focus_current(window, cx);
            }
        });
        self.overlay = Some(Overlay::Rename(Rename {
            target,
            input,
            at: window.mouse_position(),
            _blur: blur,
            _submit: submit,
        }));
        cx.notify();
    }

    /// Saves the name being typed. An empty space or tab name goes back to the one it follows;
    /// an empty layout or group name keeps the old one.
    pub(super) fn finish_rename(&mut self, save: bool, cx: &mut Context<Self>) {
        if !matches!(self.overlay, Some(Overlay::Rename(_))) {
            return;
        }
        let Some(Overlay::Rename(r)) = self.overlay.take() else {
            return;
        };
        if !save {
            return;
        }
        let name = Some(r.input.read(cx).text().trim().to_owned()).filter(|t| !t.is_empty());
        match r.target {
            Target::Layout(id) => {
                if let Some(l) = self.model.find_layout_mut(id)
                    && name.is_some()
                {
                    l.name = name;
                }
            }
            Target::Group(id) => self.model.rename_group(id, name),
            Target::Space(id) => {
                if let Some(s) = self.model.find_space_mut(id) {
                    s.name = name;
                }
            }
            Target::Term(id) => match name {
                Some(name) => self.model.set_name(id, name),
                None => self.model.clear_name(id),
            },
        }
    }

    /// Adds a layout and puts its name field up, empty: leaving it empty keeps "Layout N".
    /// The badges-only sidebar has no name field.
    pub(super) fn new_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply(window, cx, |m| m.new_layout());
        if !self.sidebar_icons() {
            let id = self.model.layout().id;
            self.start_rename(Target::Layout(id), String::new(), window, cx);
        }
    }

    /// A tab's name, or the field renaming it.
    pub(super) fn tab_name(
        &self,
        term: TermId,
        label: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.renaming().filter(|r| r.target == Target::Term(term)) {
            Some(r) => r.field(cx).into_any_element(),
            None => label.into_any_element(),
        }
    }

    /// Lines the floating field up with `at`, like the spot a menu opened from.
    pub(super) fn rename_at(&mut self, at: Point<Pixels>) {
        if let Some(Overlay::Rename(r)) = &mut self.overlay {
            r.at = at;
        }
    }

    /// The name field beside the badges-only sidebar, for what has no name shown there.
    pub(super) fn render_rename(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.renaming().filter(|r| {
            self.sidebar && self.sidebar_icons() && !matches!(r.target, Target::Term(_))
        })?;
        let height = theme::ui(28.);
        let at = point(px(self.sidebar_width + 6.), r.at.y - height / 2.);
        let field = div()
            .occlude()
            .w(px(220.))
            .h(height)
            .px(px(8.))
            .rounded(px(5.))
            .bg(rgb(theme::DIALOG))
            .border_1()
            .border_color(rgb(theme::FOCUS))
            .shadow_lg()
            .text_size(theme::ui(12.))
            .text_color(rgb(theme::TEXT))
            .child(r.field(cx));
        Some(deferred(anchored().position(at).snap_to_window().child(field)).into_any_element())
    }

    pub(super) fn renaming(&self) -> Option<&Rename> {
        match &self.overlay {
            Some(Overlay::Rename(r)) => Some(r),
            _ => None,
        }
    }

    /// Escape drops the new name.
    fn rename_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key == "escape" {
            self.finish_rename(false, cx);
            self.focus_current(window, cx);
            cx.stop_propagation();
        }
    }
}

impl Rename {
    /// The text box holding the name being typed.
    pub(super) fn field(&self, cx: &mut Context<Workspace>) -> gpui::Div {
        div()
            .h_full()
            .flex()
            .items_center()
            .on_key_down(cx.listener(Workspace::rename_key))
            .child(self.input.clone())
    }
}
