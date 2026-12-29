//! The window: sidebar of layouts, and the active layout's spaces, splits and tabs.

pub mod actions;
mod agents;
mod badge;
mod branch;
mod confirm;
mod control;
mod dispatch;
mod expand;
mod folded;
mod groups;
mod header;
mod keybinds;
mod layout_box;
mod lgtm_pane;
mod list_drop;
mod listing;
mod marks;
mod menu;
mod message_body;
mod messages;
mod overlay;
mod palette;
mod panes;
mod peek;
mod procs;
mod question_layers;
mod question_view;
pub mod questions;
mod rename;
mod reopen;
mod restore;
mod screens;
mod scrollbar;
mod select;
mod settings_commands;
mod settings_view;
mod sidebar;
mod space_drag;
mod tab_drag;
mod tab_strip;
mod terms;
mod tip;
mod toasts;
mod update;
mod waiting;

pub use reopen::Launch;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use gpui::{Context, FocusHandle, Focusable, KeyDownEvent, Window};

use crate::agents::Agents;
use crate::fonts::{self, Fonts};
use crate::ipc::{self, Place};
use crate::model::{Model, SpaceId, Tab, TermId};
use crate::procinfo;
use crate::settings::Settings;
use crate::state::State;
use crate::terminal::links::Link;
use crate::terminal::{FontSize, OptionAsAlt, SpawnEnv};
use crate::theme;
use overlay::Overlay;
use terms::Term;

/// How often terminals are checked for what they run.
const POLL: Duration = Duration::from_secs(1);
/// How often a spinner turns.
const SPIN: Duration = Duration::from_millis(80);

pub struct Workspace {
    model: Model,
    terms: HashMap<TermId, Term>,
    agents: Agents,
    sidebar: bool,
    sidebar_width: f32,
    /// Layouts and spaces folded in the sidebar, by id.
    collapsed: HashSet<u64>,
    overlay: Option<Overlay>,
    toasts: Vec<toasts::Toast>,
    /// Answers being written, by question.
    drafts: HashMap<u64, questions::Draft>,
    marks: questions::Marks,
    toast_id: u64,
    space_drop: space_drag::SpaceDrop,
    /// The space whose agents show beside its hovered badge.
    peek: peek::Peek,
    layout_drop: layout_box::LayoutDrop,
    tab_drop: tab_drag::TabDrop,
    /// Spaces picked with ⌘-click on their titles, for commands like distribute.
    selected: Vec<SpaceId>,
    /// Tabs picked with ⌘-click, which drag together.
    picked: Vec<Tab>,
    /// Tabs closed lately, the last at the end, to reopen.
    closed: Vec<reopen::Closed>,
    home: Option<PathBuf>,
    /// What an unnamed space with no terminal is called.
    home_name: String,
    settings: Settings,
    messages_focus: FocusHandle,
    messages_view: messages::View,
    strips: tab_strip::Strips,
    /// Has the keyboard while an empty slot is focused.
    root_focus: FocusHandle,
    /// The terminal last given focus, told when it loses it.
    focused: Option<TermId>,
    /// The modifier held on its own, showing number chips.
    held: Held,
    /// Agents on the Dock badge.
    badge: usize,
    spawn_env: SpawnEnv,
    /// The last frame drew a spinner.
    spinning: Cell<bool>,
    /// Something changed since the state was last saved.
    dirty: bool,
    /// The state last written to disk.
    saved: Option<Vec<u8>>,
    screens: screens::Screens,
    update: update::Update,
    _server: Option<ipc::Server>,
}

impl Workspace {
    pub fn new(cwd: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let loaded = Settings::load();
        let settings = loaded.value.unwrap_or_default();
        cx.set_global(FontSize(settings.font_size));
        cx.set_global(OptionAsAlt(settings.option_as_alt));
        theme::set_font_size(settings.font_size);
        fonts::set(settings.fonts);
        let (model, first) = Model::new();
        let home = dirs::home_dir();
        let home_name =
            procinfo::space_name(home.as_deref().unwrap_or("/".as_ref()), home.as_deref());
        let mut this = Workspace {
            model,
            terms: HashMap::new(),
            agents: Agents::default(),
            sidebar: true,
            sidebar_width: theme::SIDEBAR_WIDTH,
            collapsed: HashSet::new(),
            overlay: None,
            toasts: Vec::new(),
            drafts: HashMap::new(),
            marks: Default::default(),
            toast_id: 0,
            space_drop: Default::default(),
            peek: Default::default(),
            layout_drop: Default::default(),
            tab_drop: Default::default(),
            selected: Vec::new(),
            picked: Vec::new(),
            closed: Vec::new(),
            home,
            home_name,
            settings,
            messages_focus: cx.focus_handle(),
            messages_view: Default::default(),
            strips: Default::default(),
            root_focus: cx.focus_handle(),
            focused: None,
            held: Held::None,
            badge: 0,
            spawn_env: SpawnEnv {
                socket: None,
                bin: std::env::current_exe().ok(),
            },
            spinning: Cell::new(false),
            dirty: false,
            saved: None,
            screens: Default::default(),
            update: update::Update::new(),
            _server: None,
        };
        this.listen(window, cx);
        let state = State::load();
        for kept in [loaded.set_aside, state.set_aside].into_iter().flatten() {
            this.toast_unreadable(&kept, cx);
        }
        match state.value.filter(|_| this.settings.restore) {
            Some(state) => this.restore(state, window, cx),
            None => {
                let _ = this.spawn(first, &cwd, &[], window, cx);
            }
        }
        this.focus_current(window, cx);
        this.start_timers(window, cx);
        this.start_saving(window, cx);
        this.watch_screens(window, cx);
        this.keep_running_on_close(window, cx);
        // A modifier let go in another app never reaches this window.
        cx.observe_window_activation(window, |w, window, cx| {
            if !window.is_window_active() {
                w.set_held(Held::None, cx);
            }
        })
        .detach();
        this
    }

    /// Closing the window hides the app on macOS, so terminals keep running until Quit. The
    /// window's place is saved on close, on quit, and as it moves.
    fn keep_running_on_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |_, window, cx| {
            crate::window_place::save(window, cx)
        })
        .detach();
        cx.observe_window_display(window, |_, window, cx| {
            crate::window_place::save(window, cx)
        })
        .detach();
        window.on_window_should_close(cx, |window, cx| {
            crate::window_place::save(window, cx);
            if cfg!(target_os = "macos") {
                cx.hide();
                false
            } else {
                true
            }
        });
    }

    /// Serves the control socket and answers notification clicks.
    fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = ipc::socket_path();
        match ipc::serve(&path) {
            Ok((server, requests)) => {
                self.spawn_env.socket = Some(path);
                self._server = Some(server);
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(inc) = requests.recv().await {
                        if this
                            .update_in(cx, |w, window, cx| w.handle(inc, window, cx))
                            .is_err()
                        {
                            return;
                        }
                    }
                })
                .detach();
            }
            Err(err) => eprintln!("lgterm: no control socket: {err:#}"),
        }
        let this = cx.entity().downgrade();
        let handle = window.window_handle();
        cx.on_system_notification_response(move |response, cx| {
            let Some(term) = TermId::parse(&response.tag) else {
                return;
            };
            let this = this.clone();
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                let _ = this.update(cx, |w, cx| {
                    w.model.focus_term(term);
                    w.focus_current(window, cx);
                });
            });
            cx.activate(true);
        });
    }

    /// Polls terminals every second, and turns spinners while one shows.
    fn start_timers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this
                    .update_in(cx, |w, window, cx| w.poll(window, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SPIN).await;
                let alive = this.update(cx, |w, cx| {
                    if w.spinning.get() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn focus_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_rename(true, cx);
        let now = self.model.term();
        if now != self.focused {
            // Terminal views draw again only when told, and both show focus in their cursor.
            for t in [self.focused, now].into_iter().flatten() {
                if let Some(t) = self.terms.get(&t) {
                    t.view.update(cx, |_, cx| cx.notify());
                }
            }
            self.focused = now;
        }
        match now.and_then(|t| self.terms.get(&t)) {
            Some(t) => {
                let handle = t.view.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
            None if self.model.tab().is_some() => window.focus(&self.messages_focus, cx),
            None => window.focus(&self.root_focus, cx),
        }
        self.with_agents(window, cx, |a, env| a.settle(env));
        cx.notify();
    }

    /// Runs a model change, then focuses whatever is focused now.
    fn apply(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Model),
    ) {
        change(&mut self.model);
        self.focus_current(window, cx);
    }

    fn close(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if let Tab::Term(term) = tab {
            self.remember_closed(term);
            self.terms.remove(&term);
            self.agents.closed(term);
            self.drop_questions(term);
            self.run_effects(cx);
        }
        self.picked.retain(|t| *t != tab);
        let was_focused = self.model.tab() == Some(tab);
        if !self.model.remove_tab(tab) {
            cx.quit();
            return;
        }
        if let Tab::Term(term) = tab {
            self.model.forget(term);
        }
        if was_focused && !self.overlay_has_keyboard() {
            self.focus_current(window, cx);
        } else {
            cx.notify();
        }
    }

    /// Closes the focused split's tabs, or the focused slot when it's empty.
    fn close_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.tab().is_none() {
            self.apply(window, cx, |m| {
                m.close_slot();
            });
            return;
        }
        for tab in self.model.split_tabs() {
            self.close(tab, window, cx);
        }
    }

    /// Opens a URL in the browser, or a file at its line in `lgtm` in a split beside `term`.
    fn open_link(
        &mut self,
        term: TermId,
        link: &Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match link {
            Link::Url(url) => cx.open_url(url),
            Link::File(path, line) => {
                let cwd = self.cwd_of(Tab::Term(term));
                let path = match (path.strip_prefix("~/"), &self.home) {
                    (Some(rest), Some(home)) => home.join(rest),
                    _ => cwd.join(path),
                };
                if !path.is_file() {
                    return;
                }
                let line = line.unwrap_or(1);
                if let Some(lgtm) = self.lgtm_beside(term, &cwd, &path, line) {
                    self.model.focus_term(lgtm);
                    self.focus_current(window, cx);
                    return;
                }
                // Through the interactive shell, which puts ~/.local/bin on the PATH when
                // only the user's .zshrc does.
                let shell = std::env::var("SHELL").unwrap_or_default();
                let args = ["--split".to_owned(), format!("{}:{line}", path.display())];
                let argv = crate::agents::launch::argv("lgtm", &args, &shell);
                let from = Some(Tab::Term(term));
                let _ = self.open(from, Place::Right, Some(cwd), &argv, true, window, cx);
            }
        }
    }

    fn set_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = size.clamp(8., 32.);
        cx.set_global(FontSize(size));
        theme::set_font_size(size);
        self.settings.font_size = size;
        self.settings.save();
        for t in self.terms.values() {
            t.view.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    fn set_fonts(&mut self, fonts: Fonts, cx: &mut Context<Self>) {
        fonts::set(fonts);
        self.settings.fonts = fonts;
        self.settings.save();
        for t in self.terms.values() {
            t.view.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// ⌘1-9 focus a space by its place in the window, ⌃1-9 a tab in the focused split, and
    /// ⌃⌘1-9 a layout.
    /// Runs before the terminal sees the key.
    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if k.key == "escape" && self.deselect(cx) {
            cx.stop_propagation();
            return;
        }
        let Some(d) = k.key.parse::<usize>().ok().filter(|d| (1..=9).contains(d)) else {
            return;
        };
        match Held::from(k.modifiers) {
            Held::Cmd => self.apply(window, cx, |m| m.select_slot(d - 1)),
            Held::Ctrl => self.apply(window, cx, |m| m.select_tab(d - 1)),
            Held::CmdCtrl => self.apply(window, cx, |m| m.select_layout(d - 1)),
            Held::None => return,
        }
        cx.stop_propagation();
    }

    /// Drops the picked spaces, unless the palette is up to act on them. Returns whether there
    /// were any.
    fn deselect(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selected.is_empty() || matches!(self.overlay, Some(Overlay::Palette(_))) {
            return false;
        }
        self.selected.clear();
        cx.notify();
        true
    }

    fn set_held(&mut self, held: Held, cx: &mut Context<Self>) {
        if held != self.held {
            self.held = held;
            cx.notify();
        }
    }

    /// The number ⌘ plus it focuses `space` with, while ⌘ is held.
    fn space_number(&self, space: SpaceId) -> Option<usize> {
        if self.held != Held::Cmd {
            return None;
        }
        let slot = self.model.layout().slot_of(space)?;
        let i = self
            .model
            .slots_in_order()
            .iter()
            .position(|&s| s == slot)?;
        (i < 9).then_some(i + 1)
    }
}

/// The modifier held on its own, which shows the numbers its digit keys pick.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Held {
    #[default]
    None,
    /// Spaces.
    Cmd,
    /// Tabs in the focused split.
    Ctrl,
    /// Layouts.
    CmdCtrl,
}

impl From<gpui::Modifiers> for Held {
    fn from(m: gpui::Modifiers) -> Self {
        match (m.platform, m.control, m.alt || m.shift || m.function) {
            (true, false, false) => Held::Cmd,
            (false, true, false) => Held::Ctrl,
            (true, true, false) => Held::CmdCtrl,
            _ => Held::None,
        }
    }
}

/// Empty titlebar space: dragging it moves the window, and a double click does what the
/// system's titlebar double click setting says.
trait MovesWindow {
    fn moves_window(self) -> Self;
}

impl MovesWindow for gpui::Stateful<gpui::Div> {
    fn moves_window(self) -> Self {
        use gpui::InteractiveElement;
        self.on_mouse_down(gpui::MouseButton::Left, |ev, window, _| {
            if ev.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
    }
}
