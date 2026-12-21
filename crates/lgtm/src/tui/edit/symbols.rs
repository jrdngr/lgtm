//! Lists of symbols to go to: the file's, and the project's as its server finds them.

use lgtm_lsp::{Symbol, pos};

use super::Editor;
use super::finder::{self, Finder};
use crate::edit::keymap::Pick;

impl Editor {
    /// Lists the symbols of the file in view.
    pub(super) fn list_symbols(&mut self) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        self.servers.symbols = self
            .servers
            .lsp
            .symbols(&o.real, &o.buf.text, o.buf.version);
    }

    /// Opens a list of the project's symbols, which typing finds.
    pub(super) fn find_symbols(&mut self) {
        self.finder = Some(Finder::new(Pick::ProjectSymbols, &self.root, vec![]));
        self.query_symbols();
    }

    /// Asks for the project's symbols matching what's typed, when that's what the list up is
    /// of.
    pub(super) fn query_symbols(&mut self) {
        let Some(f) = self.finder.as_mut() else {
            return;
        };
        if let Some(query) = f.asks()
            && let Some(o) = self.open.get(self.cur)
        {
            self.servers.symbols = self.servers.lsp.find_symbols(&o.real, &query);
        }
    }

    /// Takes the symbols found: a file's in a list on the one the cursor is in, or the
    /// project's in the list that's up.
    pub(super) fn symbols_came(&mut self, found: &[Symbol], enc: pos::Encoding) {
        let root = std::fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let in_project = |s: &Symbol| s.at.path.starts_with(&root);
        let project = self
            .finder
            .as_ref()
            .is_some_and(|f| f.kind == Pick::ProjectSymbols);
        let items: Vec<finder::Item> = found
            .iter()
            .filter(|s| !project || in_project(s))
            .filter_map(|s| {
                let name = self.name_for(&s.at.path);
                let line = s.at.range.start.line as usize;
                // A file in the project's list isn't read to turn the column into chars: the
                // line starts with it mostly, and a few chars off is still on the symbol.
                let col = match self.open.iter().find(|o| o.real == s.at.path) {
                    Some(o) => {
                        let at = pos::to_char(&o.buf.text, s.at.range.start, enc);
                        at - o.buf.text.line_to_char(o.buf.text.char_to_line(at))
                    }
                    None if project => s.at.range.start.col as usize,
                    None => return None,
                };
                let item = finder::place(&name, line, col, s.name.clone(), None);
                Some(item.symbol(s.kind, s.depth))
            })
            .collect();
        if project {
            if let Some(f) = self.finder.as_mut() {
                f.set_found(items);
            }
            return;
        }
        let Some(b) = self.current() else {
            return;
        };
        if items.is_empty() {
            self.notice = Some("no symbols".into());
            return;
        }
        let here = b.line_of(b.sel.head) as u32 + 1;
        let within = items.iter().rposition(|it| it.line <= Some(here));
        let mut f = Finder::symbols(&self.root, items);
        f.select(within.unwrap_or(0));
        self.finder = Some(f);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{editor_on, press};
    use super::*;
    use lgtm_lsp::{Location, Pos, Range};

    #[test]
    fn a_files_symbols_open_on_the_one_the_cursor_is_in_and_enter_goes_to_one() {
        let (dir, mut e) = editor_on("fn one() {\n}\nfn two() {\n    2\n}\nfn three() {}\n");
        let path = dir.path().canonicalize().unwrap().join("a.txt");
        let found: Vec<Symbol> = [("one", 0), ("two", 2), ("three", 5)]
            .map(|(name, line)| Symbol {
                name: name.into(),
                kind: "fn",
                depth: 0,
                at: Location {
                    path: path.clone(),
                    range: Range {
                        start: Pos { line, col: 3 },
                        end: Pos { line, col: 6 },
                    },
                },
            })
            .into();
        press(&mut e, "jjj");
        e.symbols_came(&found, pos::Encoding::default());
        press(&mut e, "<ret>");
        let at = |e: &Editor| {
            let b = e.current().unwrap();
            let line = b.line_of(b.sel.head);
            (line, b.sel.head - b.line_start(line))
        };
        assert_eq!(at(&e), (2, 3));
        e.symbols_came(&found, pos::Encoding::default());
        press(&mut e, "thr<ret>");
        assert_eq!(at(&e), (5, 3));
    }
}
