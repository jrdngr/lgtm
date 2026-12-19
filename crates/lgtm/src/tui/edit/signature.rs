//! Signature help in insert mode: the signatures of the call the cursor is in, over the
//! cursor, with the parameter it's on marked.

use lgtm_lsp::{At, Signature, Signatures};
use lgtm_tui_kit::highlight;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::Editor;
use super::popup::{HOVER_ROWS, HOVER_WIDTH, draw_lines, fit, frame, on_panel};
use crate::edit::buffer::Buffer;
use crate::edit::keys::Mode;
use crate::tui::paint::Canvas;
use crate::tui::theme::{self, HAIR, MUTED, PANEL, SEL};

pub struct SigHelp {
    found: Signatures,
    /// The one shown.
    shown: usize,
    /// Where it lines up: the cursor when it first showed.
    at: usize,
}

impl Editor {
    /// Asks for the signatures of the call at the cursor.
    pub(super) fn ask_signature(&mut self) {
        if self.keys.mode != Mode::Insert {
            return;
        }
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let at = At {
            path: &o.real,
            text: &o.buf.text,
            version: o.buf.version,
            at: o.buf.sel.head,
        };
        if let Some(t) = self.servers.lsp.signature_help(at) {
            self.servers.signature = Some(t);
        }
    }

    pub(super) fn close_signature(&mut self) {
        self.signature = None;
        self.servers.signature = None;
    }

    /// After a key in insert mode: asks for signature help when the char typed asks for it,
    /// and again after any key while it shows or is asked for.
    pub(super) fn signature_after(&mut self, key: &KeyEvent) {
        let Some(o) = self.open.get(self.cur) else {
            return;
        };
        let open = self.signature.is_some() || self.servers.signature.is_some();
        let asks = match key.code {
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                let showing = self.signature.is_some();
                self.servers.lsp.sig_triggers(&o.real, c, showing)
            }
            _ => false,
        };
        if asks || open {
            self.ask_signature();
        }
    }

    /// Shows the signatures that came, keeping the one shown unless the server's pick changed.
    pub(super) fn signatures(&mut self, found: Option<Signatures>) {
        if self.keys.mode != Mode::Insert {
            return;
        }
        let Some(found) = found else {
            self.signature = None;
            return;
        };
        let Some(head) = self.current().map(|b| b.sel.head) else {
            return;
        };
        let last = found.list.len() - 1;
        let (shown, at) = match self.signature.as_ref() {
            Some(old) if old.found.active == found.active => (old.shown.min(last), old.at),
            Some(old) => (found.active.unwrap_or(old.shown.min(last)), old.at),
            None => (found.active.unwrap_or(0), head),
        };
        self.signature = Some(SigHelp { found, shown, at });
    }

    /// Takes the keys signature help answers: `A-n` and `A-p` go through the signatures and
    /// `C-c` closes it. Returns whether the key was its.
    pub(super) fn signature_key(&mut self, key: &KeyEvent) -> bool {
        let Some(s) = self.signature.as_mut() else {
            return false;
        };
        let n = s.found.list.len();
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.close_signature()
            }
            KeyCode::Char('n') if alt && n > 1 => s.shown = (s.shown + 1) % n,
            KeyCode::Char('p') if alt && n > 1 => s.shown = (s.shown + n - 1) % n,
            _ => return false,
        }
        true
    }

    /// Draws signature help over the cursor, or under it when there's no room, unless it
    /// would cover the completion menu at `menu`.
    pub(super) fn draw_signature(&mut self, c: &mut Canvas, body: Rect, menu: Option<Rect>) {
        if self.keys.mode != Mode::Insert {
            return;
        }
        let Some(s) = self.signature.as_ref() else {
            return;
        };
        let Some(head) = self.current().map(|b| b.sel.head) else {
            return;
        };
        let Some(cursor) = self.cell_of(head) else {
            return;
        };
        // Lined up with where it first showed while that's on the cursor's row and not past
        // it, so it never covers the row being typed on.
        let (cx, cy) = match self.cell_of(s.at) {
            Some(a) if s.at <= head && a.1 == cursor.1 => a,
            _ => cursor,
        };
        // Over the row the call or literal opens on, so it never covers the arguments or
        // fields above the cursor; the view's top when that row is scrolled off.
        let top = match self.current().and_then(|b| opener(b, head)) {
            Some(o) => self.cell_of(o).map_or(body.y, |a| a.1.min(cy)),
            None => cy,
        };
        let most = HOVER_WIDTH.min(body.width);
        if most < 12 {
            return;
        }
        let sig = &s.found.list[s.shown.min(s.found.list.len() - 1)];
        let count =
            (s.found.list.len() > 1).then(|| format!("{}/{}", s.shown + 1, s.found.list.len()));
        let count_w = count.as_ref().map_or(0, |c| c.chars().count() + 1);
        let name = self.current().map(|b| b.name.clone()).unwrap_or_default();
        let inner = (most - 4) as usize - count_w;
        let label = label_rows(&name, sig, inner);
        let label_w = label.iter().map(|r| r.len()).max().unwrap_or(0) + count_w;
        let docs = sig.docs.as_deref().map(|d| fit(d, most));
        let docs_w = docs.as_ref().map_or(0, |d| d.0 as usize - 4);
        let docs = docs.map(|d| d.1);
        let w = (label_w.max(docs_w) as u16 + 4).clamp(12, most);
        let docs_rows = docs.as_ref().map_or(0, |d| {
            d.len().min(HOVER_ROWS.saturating_sub(label.len() + 1)) + 1
        });
        let want = (label.len() + docs_rows) as u16 + 2;
        // Over the cursor when it fits or there's more room there, cut to the room.
        let above = top.saturating_sub(body.y);
        let below = body.bottom().saturating_sub(cy + 1);
        let up = above >= want || above >= below;
        let h = want.min(if up { above } else { below });
        if h < label.len() as u16 + 2 {
            return;
        }
        // Docs need a rule and a line under the label, else they're left out.
        let docs = docs.filter(|_| h >= label.len() as u16 + 4);
        let h = if docs.is_some() {
            h
        } else {
            label.len() as u16 + 2
        };
        let x = cx.min(body.right().saturating_sub(w)).max(body.x);
        let y = if up { top - h } else { cy + 1 };
        let r = Rect::new(x, y, w, h);
        if menu.is_some_and(|m| m.intersects(r)) {
            return;
        }
        match &docs {
            Some(lines) => {
                // The rule under the label, its row from the top.
                let rule = label.len() as u16 + 1;
                frame(c, x, y, w, rule + 1);
                draw_lines(c, Rect::new(x, y + rule, w, h - rule), lines, 0);
                let line = "─".repeat(w as usize - 2);
                c.put(x, y + rule, &format!("├{line}┤"), theme::fg(HAIR).bg(PANEL));
            }
            None => frame(c, x, y, w, h),
        }
        for (n, row) in label.iter().enumerate() {
            let ly = y + 1 + n as u16;
            let mut lx = x + 2;
            for &(ch, style) in row {
                lx = c.put(lx, ly, ch.encode_utf8(&mut [0; 4]), on_panel(style));
            }
        }
        if let Some(count) = count {
            let cw = count.chars().count() as u16;
            c.put(x + w - 2 - cw, y + 1, &count, theme::fg(MUTED).bg(PANEL));
        }
    }
}

/// How far back `opener` looks for the bracket the cursor is in.
const OPENER_REACH: usize = 20_000;

/// The unclosed `(`, `[` or `{` nearest before `head`.
fn opener(b: &Buffer, head: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = head;
    for _ in 0..OPENER_REACH {
        i = i.checked_sub(1)?;
        match b.char(i)? {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth == 0 => return Some(i),
            '(' | '[' | '{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// A signature's label colored like code in the file `name`, its active parameter on the
/// selection's color, cut into rows `width` chars wide.
fn label_rows(name: &str, sig: &Signature, width: usize) -> Vec<Vec<(char, Style)>> {
    let label = sig.label.replace('\t', " ");
    let colors = lgtm_core::syntax::highlight_file(name, &label);
    let mut rows = vec![];
    let mut at = 0;
    for (i, line) in label.split('\n').enumerate() {
        let segs = colors.get(i).map(Vec::as_slice).unwrap_or(&[]);
        let mut row = vec![];
        for (piece, color) in highlight::runs(line, segs) {
            for ch in piece.chars() {
                let on = sig.param.is_some_and(|(from, to)| from <= at && at < to);
                let style = theme::fg(color);
                row.push((ch, if on { style.bg(SEL) } else { style }));
                at += 1;
            }
        }
        at += 1;
        for chunk in row.chunks(width.max(1)) {
            rows.push(chunk.to_vec());
        }
        if row.is_empty() {
            rows.push(vec![]);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(label: &str) -> Signature {
        Signature {
            label: label.into(),
            ..Signature::default()
        }
    }

    fn found(n: usize, active: Option<usize>) -> Option<Signatures> {
        let list = (0..n).map(|i| sig(&format!("fn f{i}()"))).collect();
        Some(Signatures { list, active })
    }

    fn shown(e: &Editor) -> Option<usize> {
        e.signature.as_ref().map(|s| s.shown)
    }

    #[test]
    fn alt_n_and_p_go_through_the_signatures_and_the_pick_holds_until_the_servers_changes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "f(\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        let press = |e: &mut Editor, keys: &str| {
            for key in crate::edit::spec::keys(keys) {
                e.key(key);
            }
        };
        press(&mut e, "i");
        e.signatures(found(3, Some(0)));
        press(&mut e, "<A-n><A-n><A-n><A-p>");
        assert_eq!(shown(&e), Some(2));
        e.signatures(found(3, Some(0)));
        assert_eq!(shown(&e), Some(2));
        e.signatures(found(3, Some(1)));
        assert_eq!(shown(&e), Some(1));
        e.signatures(None);
        assert_eq!(shown(&e), None);

        e.signatures(found(1, None));
        press(&mut e, "<C-c>");
        assert_eq!((shown(&e), e.keys.mode), (None, Mode::Insert));
        e.signatures(found(1, None));
        press(&mut e, "<esc>");
        assert_eq!(shown(&e), None);
        e.signatures(found(1, None));
        assert_eq!(shown(&e), None);
    }

    #[test]
    fn it_stays_off_the_cursors_row_after_backspacing_up_a_row() {
        use ratatui::buffer::Buffer as Screen;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "\n\n\n\nf(\nab\ncd\n\n").unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        e.files = false;
        for key in crate::edit::spec::keys("jjjjjA") {
            e.key(key);
        }
        e.signatures(found(1, None));
        for key in crate::edit::spec::keys("<bs><bs><bs>") {
            e.key(key);
        }
        assert_eq!(e.open[e.cur].buf.text.to_string(), "\n\n\n\nf(\ncd\n\n");
        let area = Rect::new(0, 0, 40, 9);
        let mut screen = Screen::empty(area);
        e.draw(&mut Canvas::new(&mut screen, area), area);
        let row: String = (0..area.width).map(|x| screen[(x, 4)].symbol()).collect();
        assert!(row.trim_end().ends_with("f("), "{row:?}");
    }

    #[test]
    fn it_shows_over_the_row_the_literal_opens_on_leaving_the_fields_in_view() {
        use ratatui::buffer::Buffer as Screen;
        let dir = tempfile::tempdir().unwrap();
        let text = "\n\n\n\nS {\n    a: 1,\n    b: 2,\n    c\n}\n";
        std::fs::write(dir.path().join("a.txt"), text).unwrap();
        let mut e = Editor::new(dir.path());
        e.open("a.txt", 1).unwrap();
        e.files = false;
        for key in crate::edit::spec::keys("7jA") {
            e.key(key);
        }
        e.signatures(found(1, None));
        let area = Rect::new(0, 0, 40, 12);
        let mut screen = Screen::empty(area);
        e.draw(&mut Canvas::new(&mut screen, area), area);
        let row = |y: u16| -> String { (0..area.width).map(|x| screen[(x, y)].symbol()).collect() };
        for (y, want) in [(3, "S {"), (4, "a: 1,"), (5, "b: 2,"), (6, "c")] {
            assert!(row(y).trim_end().ends_with(want), "{y}: {:?}", row(y));
        }
        assert!(row(1).contains("fn f0()"), "{:?}", row(1));
    }

    #[test]
    fn the_label_marks_its_active_parameter_and_wraps() {
        let s = Signature {
            param: Some((5, 10)),
            ..sig("fn f(a: u8, b: u8)")
        };
        let rows = label_rows("a.rs", &s, 8);
        let text: Vec<String> = rows
            .iter()
            .map(|r| r.iter().map(|c| c.0).collect())
            .collect();
        assert_eq!(text, ["fn f(a: ", "u8, b: u", "8)"]);
        let marked: String = rows
            .iter()
            .flatten()
            .filter(|c| c.1.bg == Some(SEL))
            .map(|c| c.0)
            .collect();
        assert_eq!(marked, "a: u8");
    }
}
