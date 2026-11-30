//! Colors and sizes from the approved mockups.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{Pixels, px};

pub const WINDOW: u32 = 0x191919;
pub const SIDEBAR: u32 = 0x141414;
pub const SIDEBAR_BORDER: u32 = 0x2a2a2a;
pub const ROW_SELECTED: u32 = 0x262626;
pub const ROW_HOVER: u32 = 0x1f1f1f;
pub const CARD: u32 = 0x1e1e1e;
pub const CARD_BORDER: u32 = 0x3a3a3a;
pub const FOCUS: u32 = 0x4f8cc9;
pub const TAB_STRIP_BORDER: u32 = 0x2e2e2e;
pub const TAB_ACTIVE: u32 = 0x313131;
pub const GROUP: u32 = 0x1a1a1a;
pub const GROUP_BORDER: u32 = 0x2c2c2c;

pub const TEXT: u32 = 0xd9d9da;
pub const TEXT_STRONG: u32 = 0xeeeeef;
pub const TEXT_MUTED: u32 = 0x9b9b9b;
pub const TEXT_SPACE: u32 = 0xb8b8b8;
pub const ICON: u32 = 0x8f8f8f;
pub const ICON_ON: u32 = 0xffffff;
pub const DANGER: u32 = 0xe5534b;
pub const UPDATE: u32 = 0x2f9e44;
pub const BADGE_TEXT: u32 = 0xffffff;
pub const CLAUDE: u32 = 0xd97757;

pub const TERM_FG: u32 = 0xd4d4d4;
pub const TERM_BG: u32 = CARD;
pub const SELECTION: u32 = 0x3a5a7a;

pub const SIDEBAR_WIDTH: f32 = 264.;
/// The sidebar with only space badges: room for the traffic lights and the sidebar button.
pub const SIDEBAR_ICONS: f32 = 108.;
pub const SIDEBAR_MIN: f32 = 150.;
pub const SIDEBAR_MAX: f32 = 420.;
pub const GAP: f32 = 8.;
pub const TITLEBAR: f32 = 46.;
pub const TERM_PAD_X: f32 = 14.;
pub const TERM_PAD_Y: f32 = 12.;

pub const UI_FONT: &str = if cfg!(target_os = "macos") {
    ".SystemUIFont"
} else {
    "DejaVu Sans"
};
pub const MONO_FONT: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};
pub const DEFAULT_FONT_SIZE: f32 = 13.;

/// How much bigger than the default the font size is, as f32 bits.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// Sizes the window's text and the rows that hold it to follow the font size.
pub fn set_font_size(size: f32) {
    SCALE.store((size / DEFAULT_FONT_SIZE).to_bits(), Ordering::Relaxed);
}

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// `n` pixels at the default font size, scaled to the current one.
pub fn ui(n: f32) -> Pixels {
    px(n * scale())
}

pub const BLOCKED: u32 = 0xe3b341;
pub const DONE: u32 = 0x3fb950;
pub const WORKING: u32 = 0x58a6ff;
pub const SUBAGENTS: u32 = 0x9b9b9b;
/// Claude Code's color for its background shells.
pub const SHELLS: u32 = 0x00cccc;
pub const IDLE: u32 = 0x7a7a7a;
pub const DIALOG: u32 = 0x272727;
pub const CHIP: u32 = 0x3a3a3a;
pub const CHIP_BORDER: u32 = 0x4a4a4a;
pub const MATCH: u32 = 0x79b8ff;
pub const CODE: u32 = 0x39c5cf;
pub const ROW_RULE: u32 = 0x2a2a2a;
pub const UNREAD: u32 = 0x2a4a6e;
pub const UNREAD_TEXT: u32 = 0xd8e9fb;
/// The mark on an agent with messages waiting to go in.
pub const WAITING: u32 = 0x8fb8e6;
pub const MESSAGE: u32 = 0x252525;

/// The space colors, also the sidebar badges'.
const SPACE_COLORS: [u32; 8] = [
    0x3f9e98, 0x5a9a52, 0xd27a45, 0x5b86e5, 0xa066d3, 0xc95a7a, 0xb59a3c, 0x4f9ac9,
];

pub fn space_color(index: usize) -> u32 {
    SPACE_COLORS[index % SPACE_COLORS.len()]
}

/// `color` with `alpha` (0 to 255), for gpui's `rgba`.
pub fn tint(color: u32, alpha: u8) -> u32 {
    (color << 8) | alpha as u32
}
