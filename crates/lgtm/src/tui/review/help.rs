//! The keys the review shows: on `?`, and in the bar at the bottom.

use super::Review;
use crate::tui::help::Group;
use crate::tui::keybar::Hint;

/// The keys for `?`, in groups.
pub fn help_groups() -> Vec<Group> {
    vec![
        Group::new(
            "Move",
            &[
                ("j k", "line"),
                ("C-d C-u", "half page"),
                ("gg ge", "top, bottom"),
                ("n N  gn gp", "next, previous file"),
                ("m M", "next, previous syntax item"),
                ("]f [f", "next, previous function"),
                ("]t [t", "next, previous type"),
                ("]c [c", "next, previous comment"),
                ("h l", "scroll left, right"),
                ("zz zt zb", "center, top, bottom"),
                ("zj zk", "scroll down, up"),
                ("C-o", "back"),
            ],
        ),
        Group::new(
            "Review",
            &[
                ("r f", "review, flag file or folder"),
                ("R F", "review, flag hunk"),
                ("C-z C-r", "undo, redo"),
                ("space r", "hide reviewed files"),
            ],
        ),
        Group::new(
            "Select",
            &[
                ("J K  x", "lines"),
                ("e E  A-o A-i", "grow, shrink: hunk, file, review"),
                ("v", "text"),
                ("y", "copy"),
                ("/", "search"),
            ],
        ),
        Group::new(
            "Comments",
            &[
                ("c", "comment on the selected lines"),
                ("space a", "send the selected lines to an agent"),
                ("space A", "send every open comment to an agent"),
                ("C", "resolve, reopen"),
                ("d", "delete"),
                ("Enter", "edit"),
                ("p", "pull PR comments"),
                ("P", "hide PR comments"),
            ],
        ),
        Group::new(
            "Files",
            &[
                ("Tab  space f", "file list"),
                ("Enter", "fold file, open folder"),
                ("C-w < >", "file list width"),
                ("t", "side by side"),
            ],
        ),
        Group::new(
            "More",
            &[
                (
                    "space",
                    "files, search, wrap, revisions, agent, notes, mode",
                ),
                (":", "command"),
            ],
        ),
    ]
}

impl Review {
    /// The key bar. With Shift held, r and f become R and F.
    pub fn hints(&self, shift: bool) -> Vec<Hint<'static>> {
        if self.cmd.as_ref().is_some_and(|c| c.search) {
            return vec![("Enter", "search", false), ("Esc", "cancel", false)];
        }
        if self.cmd.is_some() {
            return vec![
                ("Tab", "complete", false),
                ("Enter", "run", false),
                ("Esc", "cancel", false),
            ];
        }
        if self.typing() {
            return vec![
                ("Enter", "save", false),
                ("S-Enter", "new line", false),
                ("Esc", "cancel", false),
            ];
        }
        if self.selecting.is_some() {
            return vec![
                ("y", "copy", false),
                ("/", "search", false),
                ("n N", "match", false),
                ("space", "menu", false),
                ("Esc", "cancel", false),
            ];
        }
        let (review, flag) = if shift {
            (("R", "hunk reviewed", false), ("F", "hunk flagged", false))
        } else {
            (("r", "file reviewed", false), ("f", "file flagged", false))
        };
        if let Some(c) = self.comment_at_cursor().and_then(|n| self.comment(n)) {
            let resolve = if c.done { "reopen" } else { "resolve" };
            let mut hints = vec![("Enter", "edit", false)];
            hints.truncate(usize::from(!c.done));
            hints.extend([
                ("d", "delete", false),
                ("C", resolve, false),
                ("C-z C-r", "undo", false),
                ("]c [c", "comment", false),
                ("?", "keys", false),
            ]);
            return hints;
        }
        let mut hints = vec![
            ("space", "menu", false),
            review,
            flag,
            ("c", "comment", false),
            ("v", "select", false),
        ];
        if self.pr.is_some() {
            hints.push(("P", "hide PR", self.hide_pr));
        }
        hints.push(("?", "keys", false));
        hints
    }
}
