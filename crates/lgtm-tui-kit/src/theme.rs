//! lgtm's dark palette: Solarized Dark.

use ratatui::style::{Color, Modifier, Style};

pub const fn rgb(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// `c` at `pct` percent over the background.
const fn tint(c: (u8, u8, u8), pct: u16) -> Color {
    const fn mix(base: u8, c: u8, pct: u16) -> u8 {
        ((base as u16 * (100 - pct) + c as u16 * pct) / 100) as u8
    }
    Color::Rgb(mix(0, c.0, pct), mix(43, c.1, pct), mix(54, c.2, pct))
}

pub const BG: Color = rgb(0x002b36);
pub const PANEL: Color = rgb(0x073642);
pub const FG: Color = rgb(0x839496);
pub const MUTED: Color = rgb(0x657b83);
pub const FAINT: Color = rgb(0x586e75);
pub const HAIR: Color = rgb(0x073642);
pub const ACCENT: Color = rgb(0x4f8cc9);
pub const GREEN: Color = rgb(0x3fb950);
pub const RED: Color = rgb(0xf85149);
pub const CYAN: Color = rgb(0x39c5cf);
pub const FUCHSIA: Color = rgb(0xd670d6);
pub const AMBER: Color = rgb(0xd29922);
pub const UNIQUE: Color = rgb(0xc586c0);

pub const ADD: Color = tint((46, 160, 67), 15);
pub const DEL: Color = tint((248, 81, 73), 15);
pub const SEL: Color = tint((79, 140, 201), 28);
/// Behind a bracket matching the one at the cursor.
pub const MATCH: Color = tint((212, 212, 212), 18);
/// Behind a comment for the agent.
pub const THREAD: Color = tint((57, 197, 207), 10);
pub const NOTE: Color = tint((79, 140, 201), 12);
/// Behind an agent's comment for the human.
pub const AGENT_NOTE: Color = tint((214, 112, 214), 12);
pub const BLANK: Color = tint((60, 60, 60), 35);
/// Rows in a file list tinted by their review state.
pub const GREEN_ROW: Color = tint((63, 185, 80), 22);
pub const CYAN_ROW: Color = tint((57, 197, 207), 22);
pub const RED_ROW: Color = tint((248, 81, 73), 22);
pub const FUCHSIA_ROW: Color = tint((214, 112, 214), 22);

pub fn fg(c: Color) -> Style {
    Style::default().fg(c)
}

/// A pane's title: the accent when keys go to the pane.
pub fn title(focused: bool) -> Style {
    if focused { bold(ACCENT) } else { fg(MUTED) }
}

pub fn bold(c: Color) -> Style {
    fg(c).add_modifier(Modifier::BOLD)
}

/// The color of a highlight capture, by its name in `syntax::HIGHLIGHT_NAMES`.
pub fn syntax(name: &str) -> Color {
    match name {
        "attribute" | "label" => rgb(0x6c71c4),
        "keyword" | "operator" => rgb(0x859900),
        "comment" => rgb(0x586e75),
        "constant" | "number" => rgb(0xd33682),
        "constructor" | "module" | "type" => rgb(0xb58900),
        "function" | "tag" => rgb(0x268bd2),
        "escape" | "variable.builtin" => rgb(0xcb4b16),
        "property" | "variable.parameter" => rgb(0x93a1a1),
        "string" => rgb(0x2aa198),
        "conflict.marker" => AMBER,
        "diff.minus" => RED,
        "diff.plus" => GREEN,
        _ => FG,
    }
}
