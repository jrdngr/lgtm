//! Keys that wait for a second, as in the editor: `g` goes to the top, the bottom or another
//! file, `]` and `[` to the next or previous function, type or comment, and `z` scrolls the
//! view around the cursor.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::Review;

/// What follows each first key, for the menu.
const MENUS: &[(char, &[(&str, &str)])] = &[
    (
        'g',
        &[
            ("g", "top"),
            ("e", "bottom"),
            ("n", "next file"),
            ("p", "previous file"),
        ],
    ),
    (']', &[("f", "function"), ("t", "type"), ("c", "comment")]),
    ('[', &[("f", "function"), ("t", "type"), ("c", "comment")]),
    (
        'z',
        &[
            ("z", "center"),
            ("t", "top"),
            ("b", "bottom"),
            ("j", "scroll down"),
            ("k", "scroll up"),
        ],
    ),
];

impl Review {
    /// Whether `c` starts a key that waits for a second.
    pub(super) fn is_prefix(c: char) -> bool {
        MENUS.iter().any(|(p, _)| *p == c)
    }

    /// The keys that can follow the pending first key.
    pub(super) fn prefix_menu(&self) -> Vec<(String, &'static str)> {
        let Some(p) = self.prefix else {
            return vec![];
        };
        MENUS
            .iter()
            .filter(|(c, _)| *c == p)
            .flat_map(|(_, keys)| keys.iter().map(|&(k, l)| (k.to_string(), l)))
            .collect()
    }

    /// Runs first key `p` with `key`. Any other key does nothing.
    pub(super) fn prefix_key(&mut self, p: char, key: KeyEvent) {
        let KeyCode::Char(c) = key.code else {
            return;
        };
        self.anchor = None;
        self.grown.clear();
        let half = self.height / 2;
        match (p, c) {
            ('g', 'g') => self.cursor = 0,
            ('g', 'e') => self.by(isize::MAX / 2),
            ('g', 'n') => self.jump_file(true),
            ('g', 'p') => self.jump_file(false),
            (']' | '[', 'f' | 't') => self.jump_start(p == ']', c == 't'),
            (']' | '[', 'c') => self.next_comment(p == ']'),
            ('z', 'z' | 'c') => self.snap = Some(self.cursor.saturating_sub(half)),
            ('z', 't') => self.snap = Some(self.cursor),
            ('z', 'b') => self.snap = Some((self.cursor + 1).saturating_sub(self.height)),
            ('z', 'j') => self.scroll(1),
            ('z', 'k') => self.scroll(-1),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::super::rows::Line;
    use super::super::tests::{press, review};

    fn keys(r: &mut super::Review, keys: &str) {
        for c in keys.chars() {
            press(r, KeyCode::Char(c));
        }
    }

    #[test]
    fn g_goes_to_the_bottom_the_top_and_from_file_to_file() {
        let mut r = review();
        keys(&mut r, "ge");
        assert_eq!(r.cursor, r.lines.len() - 1);
        keys(&mut r, "gg");
        assert_eq!(r.cursor, 0);
        keys(&mut r, "gn");
        assert_eq!(r.lines[r.cursor], Line::File(1));
        keys(&mut r, "gp");
        assert_eq!(r.lines[r.cursor], Line::File(0));
    }

    #[test]
    fn a_first_key_waits_and_shows_what_can_follow() {
        let mut r = review();
        keys(&mut r, "]");
        let menu: Vec<String> = r.space_menu().into_iter().map(|(k, _)| k).collect();
        assert_eq!(menu, ["f", "t", "c"]);
        keys(&mut r, "x");
        assert!(r.space_menu().is_empty());
    }
}
