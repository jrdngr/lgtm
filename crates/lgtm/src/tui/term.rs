//! Terminal setup. Where the terminal speaks the kitty keyboard protocol, Shift's own presses
//! and releases come through, so the key bar can show what Shift changes while it's held. The
//! mouse is captured for clicks and the wheel, and pastes come as one event.

use std::io::stdout;
use std::panic;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyModifiers, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::supports_keyboard_enhancement;

pub struct Term {
    pub terminal: DefaultTerminal,
}

/// Whether the kitty keyboard protocol is on.
static ENHANCED: AtomicBool = AtomicBool::new(false);
/// What other threads panicked with while the UI was up, for once it's down.
static PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl Term {
    pub fn start() -> Self {
        let before = panic::take_hook();
        let terminal = ratatui::init();
        // Over ratatui's own hook, which only leaves its screen and raw mode, and does so for
        // panics the UI outlives.
        let ui = std::thread::current().id();
        panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == ui {
                release();
                before(info);
            } else if let Ok(mut panics) = PANICS.lock() {
                panics.push(info.to_string());
            }
        }));
        let _ = execute!(stdout(), EnableMouseCapture, EnableBracketedPaste);
        // The cursor shows only in insert mode, as a blinking bar in the text's color.
        let _ = execute!(stdout(), SetCursorStyle::BlinkingBar);
        print!("\x1b]12;#d4d4d4\x07");
        ENHANCED.store(enhance(), Ordering::Relaxed);
        Self { terminal }
    }

    pub fn stop(self) {
        release();
    }
}

/// Gives the terminal back as it was, then says what went wrong behind the UI.
fn release() {
    let _ = execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
    let _ = execute!(stdout(), SetCursorStyle::DefaultUserShape);
    print!("\x1b]112\x07");
    if ENHANCED.swap(false, Ordering::Relaxed) {
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    ratatui::restore();
    if let Ok(mut panics) = PANICS.lock() {
        for p in panics.drain(..) {
            eprintln!("lgtm: {p}");
        }
    }
}

/// How long to wait for the user before looking at everything else.
const WAIT: Duration = Duration::from_millis(50);
/// The most events taken between two draws.
const BATCH: usize = 256;

/// The events that are in, waiting a moment for the first. Taken together, held keys and
/// fast typing are drawn once however slow a draw is.
pub fn events() -> std::io::Result<Vec<Event>> {
    let mut out = Vec::new();
    let mut wait = WAIT;
    while out.len() < BATCH && event::poll(wait)? {
        out.push(event::read()?);
        wait = Duration::ZERO;
    }
    Ok(out)
}

/// Turns on the kitty keyboard protocol where the terminal has it. Returns whether it did.
fn enhance() -> bool {
    supports_keyboard_enhancement().unwrap_or(false)
        && execute!(
            stdout(),
            PushKeyboardEnhancementFlags(
                KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                    | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
            )
        )
        .is_ok()
}

/// `key` as a terminal without the protocol sends it: a shifted letter as its capital.
pub fn plain(mut key: KeyEvent) -> KeyEvent {
    if let KeyCode::Char(c) = key.code
        && key.modifiers.contains(KeyModifiers::SHIFT)
        && c.is_ascii_lowercase()
    {
        key.code = KeyCode::Char(c.to_ascii_uppercase());
    }
    key
}

/// Whether `key` is Shift itself.
pub fn is_shift(key: &KeyEvent) -> bool {
    matches!(
        key.code,
        KeyCode::Modifier(
            ratatui::crossterm::event::ModifierKeyCode::LeftShift
                | ratatui::crossterm::event::ModifierKeyCode::RightShift
        )
    )
}
