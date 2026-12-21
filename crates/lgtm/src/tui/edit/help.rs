//! The editor's keys for `?`, in groups.

use crate::tui::help::Group;

pub const MOVE: &[(&str, &str)] = &[
    ("h j k l", "move"),
    ("w b e", "word, back, end"),
    ("W B E", "WORD, back, end"),
    ("f t", "find, till char"),
    ("F T", "find, till char back"),
    ("C-d C-u", "half page down, up"),
    ("g g  g e", "file start, end"),
    ("g h  g l", "line start, end"),
    ("g s", "first non-blank"),
    ("m m", "matching bracket"),
];

const JUMPS: &[(&str, &str)] = &[
    ("C-o", "jump back"),
    ("C-i tab", "jump forward"),
    ("C-s", "save selection"),
];

const VIEW: &[(&str, &str)] = &[
    ("C-f C-b", "page down, up"),
    ("pgdn pgup", "page down, up"),
    ("z z  z c", "center"),
    ("z t  z b", "top, bottom"),
    ("z m", "middle"),
    ("z j  z k", "scroll down, up"),
    ("z down  z up", "scroll down, up"),
    ("z C-f  z C-b", "page down, up"),
    ("z pgdn  z pgup", "page down, up"),
    ("z C-d  z C-u", "half page down, up"),
    ("z space  z bs", "half page down, up"),
    ("z /", "search"),
    ("z n  z N", "next, previous match"),
    ("Z", "view, until Esc"),
];

pub const SELECT: &[(&str, &str)] = &[
    ("v", "select mode"),
    ("x", "line"),
    ("%", "all"),
    (";", "collapse"),
    ("m i  m a", "inside, around object"),
    ("A-o A-i", "grow, shrink syntax node"),
];

const JUMP: &[(&str, &str)] = &[
    ("] f  [ f", "next, previous function"),
    ("] t  [ t", "next, previous type"),
    ("] a  [ a", "next, previous argument"),
    ("] c  [ c", "next, previous comment"),
    ("] T  [ T", "next, previous test"),
    ("] e  [ e", "next, previous entry"),
    ("] p  [ p", "next, previous paragraph"),
    ("] g  [ g", "next, previous change"),
    ("] G  [ G", "last, first change"),
];

const CURSORS: &[(&str, &str)] = &[
    ("C A-C", "cursor below, above"),
    ("s S", "select, split on matches"),
    ("A-s", "split into lines"),
    (", A-,", "keep, remove primary"),
    ("( )", "previous, next selection"),
];

pub const SEARCH: &[(&str, &str)] = &[
    ("/", "search"),
    ("n N", "next, previous match"),
    ("* A-*", "search the selection, as is"),
];

const EDIT: &[(&str, &str)] = &[
    ("i a", "insert, append"),
    ("I A", "at line start, end"),
    ("o O", "line below, above"),
    ("d c", "delete, change"),
    ("y", "yank"),
    ("p P", "paste after, before"),
    ("r", "replace with a char"),
    ("> <", "indent, outdent"),
    ("J", "join lines"),
    ("] space  [ space", "blank line below, above"),
    ("~", "toggle case"),
    (".", "repeat last insert"),
    ("C-z C-r", "undo, redo"),
    ("m s", "add surround"),
    ("m d  m r", "delete, replace surround"),
    ("space c", "toggle comment"),
];

const FILES: &[(&str, &str)] = &[
    ("space o", "files"),
    ("g n  g p", "next, previous open file"),
    ("space /", "search files"),
    ("space '", "last list"),
    ("space f", "file tree"),
    ("space b", "toggle file tree"),
    ("space O", "reveal in Finder"),
    ("C-w v  C-w s", "split right, below"),
    ("C-w <  C-w >", "move divider"),
    (":", "command"),
];

const CODE: &[(&str, &str)] = &[
    ("g d", "definition"),
    ("g y", "type definition"),
    ("g i", "implementation"),
    ("g r", "references"),
    ("space k", "hover"),
    ("space d", "problems"),
    ("space .", "code actions"),
    ("space r", "rename symbol"),
    ("=", "format"),
    ("space s", "symbols"),
    ("space S", "symbols in the project"),
    ("] d  [ d", "next, previous problem"),
    ("] D  [ D", "last, first problem"),
    ("C-x", "complete, in insert mode"),
    ("A-n  A-p", "next, previous signature"),
    ("A-c", "close completion, signature"),
];

const NOTES: &[(&str, &str)] = &[
    ("space n", "show, hide"),
    ("space y", "copy the note"),
    ("space A", "send the note to an agent"),
];

const FOLDS: &[(&str, &str)] = &[
    ("space z z", "toggle"),
    ("space z c  space z o", "close, open"),
    ("space z M  space z R", "close, open all"),
    ("space z m  space z r", "close, open a level"),
];

const MORE: &[(&str, &str)] = &[
    ("space m r  space m i", "review, issues"),
    ("space w", "word wrap"),
    ("space i", "indent guides"),
    ("space a", "send to agent"),
    ("space p", "markdown preview"),
    ("space j", "revisions"),
    ("space x", "toggle checkbox"),
    ("S-tab", "markdown table cell, footnote"),
];

/// The keys while the file tree has them.
pub fn tree_group() -> Group {
    Group::new(
        "File tree",
        &[
            ("j k", "move"),
            ("h l", "close, open folder"),
            ("Enter", "open"),
            ("C-d C-u", "page down, up"),
            ("g G", "top, bottom"),
            ("n", "new file"),
            ("r", "move, rename"),
            ("d", "delete"),
            ("C-w < >", "width"),
            ("Esc", "back to the text"),
        ],
    )
}

/// The keys while a markdown file shows rendered.
pub fn preview_groups() -> Vec<Group> {
    vec![Group::new(
        "Preview",
        &[
            ("j k", "scroll"),
            ("C-d C-u", "half page down, up"),
            ("g g  g e", "top, bottom"),
            ("space p  Esc", "back to the text"),
            ("space a", "send selection to agent"),
            ("space m", "mode"),
            ("space j", "revisions"),
            ("space n", "notes"),
            ("space O", "reveal in Finder"),
            ("C-w v  C-w s", "split right, below"),
            ("C-w <  C-w >", "move divider"),
            ("click", "open a link"),
            ("drag", "select"),
            (":", "command"),
        ],
    )]
}

pub fn groups() -> Vec<Group> {
    vec![
        Group::new("Move", MOVE),
        Group::new("Jumps", JUMPS),
        Group::new("View", VIEW),
        Group::new("Select", SELECT),
        Group::new("Jump", JUMP),
        Group::new("Cursors", CURSORS),
        Group::new("Search", SEARCH),
        Group::new("Edit", EDIT),
        Group::new("Files", FILES),
        Group::new("Code", CODE),
        Group::new("Folds", FOLDS),
        Group::new("Notes", NOTES),
        Group::new("More", MORE),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::keymap::{self, BINDS};

    /// Each entry's keys, with two spaces between bindings of more than one key.
    fn bindings(keys: &str) -> Vec<String> {
        if keys.contains("  ") {
            return keys.split("  ").map(str::to_string).collect();
        }
        match keys.split_once(' ') {
            Some(("g" | "z" | "m" | "space" | "C-w", _)) => {
                vec![keys.to_string()]
            }
            _ => keys.split(' ').map(str::to_string).collect(),
        }
    }

    #[test]
    fn every_binding_shows_once_and_every_key_shown_is_bound() {
        let shown: Vec<String> = groups()
            .iter()
            .flat_map(|g| g.keys.iter().flat_map(|(k, _)| bindings(k)))
            .collect();
        for b in BINDS {
            if matches!(
                b.keys,
                "left" | "right" | "up" | "down" | "home" | "end" | "esc"
            ) {
                continue;
            }
            let n = shown.iter().filter(|s| *s == b.keys).count();
            assert_eq!(n, 1, "{} shows {n} times", b.keys);
        }
        let outside_table = ["C-x", "A-n", "A-p", "A-c"];
        for s in shown
            .iter()
            .filter(|s| !outside_table.contains(&s.as_str()))
        {
            let bound = BINDS.iter().any(|b| b.keys == s) || keymap::is_sticky(s);
            assert!(bound, "{s} isn't bound");
        }
    }
}
