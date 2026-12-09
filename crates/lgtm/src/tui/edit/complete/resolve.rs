//! Filling in a picked completion with what the server leaves out of its list: docs, and
//! edits elsewhere, like an import.

use std::path::PathBuf;

use lgtm_lsp::{Item, pos};
use ropey::Rope;

use super::super::Editor;
use super::super::actions::edit_buffer;
use crate::edit::repeat::Completed;

/// A pick put in before resolving it came back: the file, and its text just after.
pub struct Late {
    ticket: u64,
    path: PathBuf,
    text: Rope,
    enc: pos::Encoding,
}

impl Editor {
    /// Asks the server to fill in the picked item, once.
    pub(super) fn resolve_pick(&mut self) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let Some((i, item)) = menu.picked() else {
            return;
        };
        if menu.asked.contains(&i) {
            return;
        }
        if let Some(ticket) = self.servers.lsp.resolve_item(&menu.path, item) {
            menu.asked.push(i);
            self.servers.resolve_item.push((ticket, i));
        }
    }

    /// Keeps a pick put in, for `.`. When resolving it is yet to come back, its edits
    /// elsewhere go in once it does.
    pub(super) fn took(&mut self, (i, done): (usize, Completed), enc: pos::Encoding) {
        self.keys.completed(done);
        let asking = &mut self.servers.resolve_item;
        let Some(n) = asking.iter().position(|&(_, j)| j == i) else {
            return;
        };
        let (ticket, _) = asking.remove(n);
        if let Some(o) = self.open.get(self.cur) {
            self.servers.late = Some(Late {
                ticket,
                path: o.real.clone(),
                text: o.buf.text.clone(),
                enc,
            });
        }
    }

    /// Takes an item the server filled in: into the menu, or, for a pick already put in, its
    /// edits elsewhere into the text, when the text up to the last of them is as it was.
    pub(in crate::tui::edit) fn item_resolved(&mut self, ticket: u64, item: Option<Item>) {
        let asking = &mut self.servers.resolve_item;
        if let Some(n) = asking.iter().position(|&(t, _)| t == ticket) {
            let (_, i) = asking.remove(n);
            if let (Some(menu), Some(item)) = (self.menu.as_mut(), item) {
                menu.resolved(i, item);
            }
            return;
        }
        if self
            .servers
            .late
            .as_ref()
            .is_none_or(|l| l.ticket != ticket)
        {
            return;
        }
        let (Some(late), Some(item)) = (self.servers.late.take(), item) else {
            return;
        };
        let Some(o) = self.open.iter_mut().find(|o| o.real == late.path) else {
            return;
        };
        let b = &mut o.buf;
        let end = item
            .more
            .iter()
            .map(|(r, _)| {
                pos::to_char(&late.text, r.start, late.enc)
                    .max(pos::to_char(&late.text, r.end, late.enc))
            })
            .max();
        let Some(end) = end else {
            return;
        };
        if end <= b.text.len_chars() && b.text.slice(..end) == late.text.slice(..end) {
            edit_buffer(b, &item.more, late.enc);
        }
    }
}
