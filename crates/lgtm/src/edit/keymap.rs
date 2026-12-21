//! The one key table: which keys run which command in which modes. Keys are names joined by
//! spaces, like `g g`, `space o` or `C-d`.

use lgtm_tui_kit::mode::Mode;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::fold::Fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Left,
    Right,
    Down,
    Up,
    /// `C-d` and `C-u`: the view and the cursor half a page.
    HalfDown,
    HalfUp,
    /// `C-f` and `C-b`: the view a page, the cursor only as far as it must to stay in view.
    PageDown,
    PageUp,
    /// `z j` and `z k`: the view a line.
    ScrollDown,
    ScrollUp,
    /// `z z`, `z t`, `z b`, `z m`: the cursor's line to the view's center, top or bottom, or its
    /// column to the middle.
    Align(Align),
    /// `C-o`, `C-i`: back and forward through the jumplist; `C-s` saves the selection to it.
    JumpBack,
    JumpForward,
    SaveSelection,
    /// `w` and `W`: whether it's WORDs, split only at spaces.
    NextWord(bool),
    WordEnd(bool),
    PrevWord(bool),
    /// `f` `t` `F` `T`, with the char that follows: forward, and whether to stop before it.
    Find {
        forward: bool,
        till: bool,
    },
    FileStart,
    FileEnd,
    LineStart,
    LineEnd,
    LineText,
    SelectLine,
    ToggleSelect,
    Collapse,
    SelectAll,
    /// `C` and `A-C`: a copy of each selection on the next line it fits, below or above.
    CopyLine {
        below: bool,
    },
    /// `,`: only the primary selection stays.
    KeepPrimary,
    /// `A-,`: the primary selection goes.
    RemovePrimary,
    /// `)` and `(`: the next or previous selection becomes the primary.
    Rotate {
        forward: bool,
    },
    /// `s`, and `S` to split: the matches of a pattern inside the selections.
    SelectMatches {
        split: bool,
    },
    /// `A-s`: each selection split into its lines.
    SplitLines,
    Insert,
    Append,
    InsertLineStart,
    AppendLineEnd,
    OpenBelow,
    OpenAbove,
    Delete,
    Change,
    Yank,
    PasteAfter,
    PasteBefore,
    /// `r`, with the char that follows.
    Replace,
    Indent,
    Outdent,
    Join,
    ToggleCase,
    /// `mi` and `ma`, with the object's char after: whether it's around.
    Object(bool),
    /// `Alt-o` and `Alt-i`.
    Grow,
    Shrink,
    Fold(Fold),
    /// `mm`: to the matching bracket.
    MatchBracket,
    /// `]` and `[` with a target: the next or previous one.
    Goto {
        to: Target,
        forward: bool,
    },
    /// `]G` and `[G`: the last change or the first.
    EdgeChange {
        last: bool,
    },
    /// `] space` and `[ space`: a blank line below the selection, or above.
    BlankLine {
        below: bool,
    },
    /// `ms`, `md`, `mr`, with the chars that follow.
    SurroundAdd,
    SurroundDelete,
    SurroundReplace,
    /// `.`: the last insert again, from the command that started it.
    RepeatInsert,
    Undo,
    Redo,
    Search,
    SearchNext,
    SearchPrev,
    /// `*`, with whether a selection at a word's start or end only matches there.
    SearchSelection {
        words: bool,
    },
    Pick(Pick),
    /// The next open file, or the one before.
    CycleFile {
        forward: bool,
    },
    /// Switch to another screen: the review goes to the cursor's line.
    Mode(Mode),
    /// Send where the selection is to an agent.
    SendToAgent,
    /// Show the notes beside the text, or hide them.
    Notes,
    /// Copy the whole note.
    CopyNote,
    /// Send the whole note to an agent.
    SendNote,
    /// Move to the file tree beside the text.
    Sidebar,
    /// Show or hide the file tree beside the text.
    ToggleSidebar,
    /// Wrap long lines at the view's edge, or not.
    ToggleWrap,
    /// Show indent guides, or not.
    ToggleGuides,
    /// Open the file in a pane to the right, or below.
    Split {
        right: bool,
    },
    /// Move the divider beside the file tree a step right, or left.
    Divider {
        right: bool,
    },
    Command,
    Escape,
    /// Markdown's smart key: tables and footnotes.
    Smart,
    /// Checks or unchecks a markdown checkbox.
    ToggleCheck,
    /// Shows a markdown file rendered, or its text again.
    Preview,
    /// Opens the revisions drawer.
    Revisions,
    /// Shows the file in Finder.
    Reveal,
    /// Comments the selection's lines out, or back in.
    ToggleComment,
    /// Asks the file's language server.
    Code(Code),
}

/// Where `z` puts the cursor in the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Top,
    Center,
    Bottom,
    /// The cursor's column to the middle of the view's width.
    Middle,
}

impl Cmd {
    /// Whether it saves the selection to the jumplist before it moves.
    pub fn jumps(self) -> bool {
        match self {
            FileStart | FileEnd | EdgeChange { .. } => true,
            Goto { to, .. } => to != Target::Paragraph,
            _ => false,
        }
    }

    /// Whether it changes the text.
    pub fn edits(self) -> bool {
        matches!(
            self,
            Insert
                | Append
                | InsertLineStart
                | AppendLineEnd
                | OpenBelow
                | OpenAbove
                | Delete
                | Change
                | PasteAfter
                | PasteBefore
                | Replace
                | Indent
                | Outdent
                | Join
                | ToggleCase
                | SurroundAdd
                | SurroundDelete
                | SurroundReplace
                | Undo
                | Redo
                | Smart
                | ToggleCheck
                | ToggleComment
                | RepeatInsert
                | BlankLine { .. }
        )
    }

    /// Whether a count before it runs it that many times.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Left | Right
                | Down
                | Up
                | NextWord(_)
                | WordEnd(_)
                | PrevWord(_)
                | SelectLine
                | PasteAfter
                | PasteBefore
                | Indent
                | Outdent
                | Join
                | Undo
                | Redo
                | SearchNext
                | SearchPrev
                | CopyLine { .. }
                | Rotate { .. }
                | BlankLine { .. }
        )
    }

    /// Whether it makes, drops or picks among several selections.
    pub fn multi(self) -> bool {
        matches!(
            self,
            CopyLine { .. }
                | KeepPrimary
                | RemovePrimary
                | Rotate { .. }
                | SelectMatches { .. }
                | SplitLines
        )
    }

    /// Whether it runs at each selection in turn, rather than once.
    pub fn each(self) -> bool {
        matches!(
            self,
            Left | Right
                | Down
                | Up
                | HalfDown
                | HalfUp
                | NextWord(_)
                | WordEnd(_)
                | PrevWord(_)
                | FileStart
                | FileEnd
                | LineStart
                | LineEnd
                | LineText
                | SelectLine
                | Collapse
                | Insert
                | Append
                | InsertLineStart
                | AppendLineEnd
                | OpenBelow
                | OpenAbove
                | Delete
                | Change
                | Yank
                | PasteAfter
                | PasteBefore
                | Indent
                | Outdent
                | Join
                | ToggleCase
                | Grow
                | Shrink
                | ToggleComment
                | MatchBracket
                | Goto { .. }
                | BlankLine { .. }
        )
    }

    /// Whether it works on whole lines, so a selection on lines another already took is
    /// skipped.
    pub fn by_line(self) -> bool {
        matches!(
            self,
            Indent | Outdent | Join | ToggleComment | BlankLine { .. }
        )
    }
}

/// What the language server knows about the code at the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Definition,
    TypeDefinition,
    Implementation,
    References,
    Hover,
    /// The next problem, or the one before.
    Problem {
        forward: bool,
    },
    /// The last problem, or the first.
    EdgeProblem {
        last: bool,
    },
    /// Every problem the servers found.
    Problems,
    /// The fixes and refactors at the cursor.
    Actions,
    /// Rename the symbol at the cursor.
    Rename,
    /// Format the file.
    Format,
    /// The file's symbols, or the project's.
    Symbols {
        project: bool,
    },
}

/// What `]` and `[` go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A run of lines changed since `@-`.
    Change,
    Function,
    Type,
    Argument,
    Comment,
    Test,
    Paragraph,
    Entry,
}

/// The lists `space` opens to pick from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Files,
    /// Lines of the repo's files that hold some text.
    Grep,
    /// Places a language server found: references, or problems.
    Found,
    /// The symbols in a file.
    Symbols,
    /// The project's symbols.
    ProjectSymbols,
    /// The list picked from last, as it was left.
    Last,
}

/// The modes a binding works in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    Select,
    Both,
}

pub struct Bind {
    pub keys: &'static str,
    pub cmd: Cmd,
    pub modes: In,
    /// What it does, for the `?` list and the prefix menus.
    pub label: &'static str,
}

const fn b(keys: &'static str, cmd: Cmd, modes: In, label: &'static str) -> Bind {
    Bind {
        keys,
        cmd,
        modes,
        label,
    }
}

const fn go(to: Target, forward: bool) -> Cmd {
    Goto { to, forward }
}

use Cmd::*;
use In::{Both, Select};

pub const BINDS: &[Bind] = &[
    b("h", Left, Both, "left"),
    b("left", Left, Both, "left"),
    b("l", Right, Both, "right"),
    b("right", Right, Both, "right"),
    b("j", Down, Both, "down"),
    b("down", Down, Both, "down"),
    b("k", Up, Both, "up"),
    b("up", Up, Both, "up"),
    b("C-d", HalfDown, Both, "half page down"),
    b("C-u", HalfUp, Both, "half page up"),
    b("C-f", PageDown, Both, "page down"),
    b("pgdn", PageDown, Both, "page down"),
    b("C-b", PageUp, Both, "page up"),
    b("pgup", PageUp, Both, "page up"),
    b("C-o", JumpBack, Both, "jump back"),
    b("C-i", JumpForward, Both, "jump forward"),
    b("tab", JumpForward, Both, "jump forward"),
    b("C-s", SaveSelection, Both, "save selection"),
    b("w", NextWord(false), Both, "word"),
    b("W", NextWord(true), Both, "WORD"),
    b("e", WordEnd(false), Both, "word end"),
    b("E", WordEnd(true), Both, "WORD end"),
    b("b", PrevWord(false), Both, "word back"),
    b("B", PrevWord(true), Both, "WORD back"),
    b(
        "f",
        Find {
            forward: true,
            till: false,
        },
        Both,
        "find char",
    ),
    b(
        "t",
        Find {
            forward: true,
            till: true,
        },
        Both,
        "till char",
    ),
    b(
        "F",
        Find {
            forward: false,
            till: false,
        },
        Both,
        "find char back",
    ),
    b(
        "T",
        Find {
            forward: false,
            till: true,
        },
        Both,
        "till char back",
    ),
    b("g g", FileStart, Both, "file start"),
    b("g e", FileEnd, Both, "file end"),
    b("g h", LineStart, Both, "line start"),
    b("home", LineStart, Both, "line start"),
    b("g l", LineEnd, Both, "line end"),
    b("end", LineEnd, Both, "line end"),
    b("g s", LineText, Both, "first non-blank"),
    b("g n", CycleFile { forward: true }, Both, "next open file"),
    b(
        "g p",
        CycleFile { forward: false },
        Both,
        "previous open file",
    ),
    b("x", SelectLine, Both, "select line"),
    b("v", ToggleSelect, Both, "select mode"),
    b(";", Collapse, Both, "collapse selection"),
    b("%", SelectAll, Both, "select all"),
    b("C", CopyLine { below: true }, Both, "cursor below"),
    b("A-C", CopyLine { below: false }, Both, "cursor above"),
    b(",", KeepPrimary, Both, "keep primary selection"),
    b("A-,", RemovePrimary, Both, "remove primary selection"),
    b(")", Rotate { forward: true }, Both, "next selection"),
    b("(", Rotate { forward: false }, Both, "previous selection"),
    b("s", SelectMatches { split: false }, Both, "select matches"),
    b("S", SelectMatches { split: true }, Both, "split on matches"),
    b("A-s", SplitLines, Both, "split into lines"),
    b("i", Insert, Both, "insert"),
    b("a", Append, Both, "append"),
    b("I", InsertLineStart, Both, "insert at line start"),
    b("A", AppendLineEnd, Both, "append at line end"),
    b("o", OpenBelow, Both, "line below"),
    b("O", OpenAbove, Both, "line above"),
    b("d", Delete, Both, "delete"),
    b("c", Change, Both, "change"),
    b("y", Yank, Both, "yank"),
    b("p", PasteAfter, Both, "paste after"),
    b("P", PasteBefore, Both, "paste before"),
    b("r", Replace, Both, "replace with a char"),
    b(">", Indent, Both, "indent"),
    b("<", Outdent, Both, "outdent"),
    b("J", Join, Both, "join lines"),
    b("~", ToggleCase, Both, "toggle case"),
    b("m i", Object(false), Both, "inside an object"),
    b("m a", Object(true), Both, "around an object"),
    b("A-o", Grow, Both, "grow to the syntax node"),
    b("A-i", Shrink, Both, "shrink to a syntax node"),
    b("m m", MatchBracket, Both, "matching bracket"),
    b("m s", SurroundAdd, Both, "add surround"),
    b("m d", SurroundDelete, Both, "delete surround"),
    b("m r", SurroundReplace, Both, "replace surround"),
    b(".", RepeatInsert, Both, "repeat last insert"),
    b("C-z", Undo, Both, "undo"),
    b("C-r", Redo, Both, "redo"),
    b("/", Search, Both, "search"),
    b("n", SearchNext, Both, "next match"),
    b("N", SearchPrev, Both, "previous match"),
    b(
        "*",
        SearchSelection { words: true },
        Both,
        "search the selection",
    ),
    b(
        "A-*",
        SearchSelection { words: false },
        Both,
        "search the selection, as is",
    ),
    b("z z", Align(Align::Center), Both, "center"),
    b("z c", Align(Align::Center), Both, "center"),
    b("z t", Align(Align::Top), Both, "top"),
    b("z b", Align(Align::Bottom), Both, "bottom"),
    b("z m", Align(Align::Middle), Both, "middle"),
    b("z k", ScrollUp, Both, "scroll up"),
    b("z up", ScrollUp, Both, "scroll up"),
    b("z j", ScrollDown, Both, "scroll down"),
    b("z down", ScrollDown, Both, "scroll down"),
    b("z C-b", PageUp, Both, "page up"),
    b("z pgup", PageUp, Both, "page up"),
    b("z C-f", PageDown, Both, "page down"),
    b("z pgdn", PageDown, Both, "page down"),
    b("z C-u", HalfUp, Both, "half page up"),
    b("z bs", HalfUp, Both, "half page up"),
    b("z C-d", HalfDown, Both, "half page down"),
    b("z space", HalfDown, Both, "half page down"),
    b("z /", Search, Both, "search"),
    b("z n", SearchNext, Both, "next match"),
    b("z N", SearchPrev, Both, "previous match"),
    b("space z z", Fold(Fold::Toggle), Both, "toggle"),
    b("space z c", Fold(Fold::Close), Both, "close"),
    b("space z o", Fold(Fold::Open), Both, "open"),
    b("space z M", Fold(Fold::CloseAll), Both, "close all"),
    b("space z R", Fold(Fold::OpenAll), Both, "open all"),
    b("space z m", Fold(Fold::CloseLevel), Both, "close a level"),
    b("space z r", Fold(Fold::OpenLevel), Both, "open a level"),
    b("space o", Pick(Pick::Files), Both, "files"),
    b("space /", Pick(Pick::Grep), Both, "search"),
    b("space '", Pick(Pick::Last), Both, "last list"),
    b("space f", Sidebar, Both, "file tree"),
    b("space b", ToggleSidebar, Both, "toggle file tree"),
    b("space w", ToggleWrap, Both, "toggle word wrap"),
    b("space i", ToggleGuides, Both, "toggle indent guides"),
    b("space m r", Cmd::Mode(Mode::Review), Both, "review"),
    b("space m i", Cmd::Mode(Mode::Issues), Both, "issues"),
    b("space a", SendToAgent, Both, "send to agent"),
    b("space n", Notes, Both, "notes"),
    b("space y", CopyNote, Both, "copy note"),
    b("space A", SendNote, Both, "send note to agent"),
    b("space c", ToggleComment, Both, "toggle comment"),
    b("space x", ToggleCheck, Both, "toggle checkbox"),
    b("space p", Preview, Both, "markdown preview"),
    b("space j", Revisions, Both, "revisions"),
    b("space O", Reveal, Both, "reveal in Finder"),
    b("g d", Code(Code::Definition), Both, "definition"),
    b("g y", Code(Code::TypeDefinition), Both, "type definition"),
    b("g i", Code(Code::Implementation), Both, "implementation"),
    b("g r", Code(Code::References), Both, "references"),
    b("space k", Code(Code::Hover), Both, "hover"),
    b("space d", Code(Code::Problems), Both, "problems"),
    b("space .", Code(Code::Actions), Both, "code actions"),
    b("space r", Code(Code::Rename), Both, "rename symbol"),
    b("=", Code(Code::Format), Both, "format"),
    b(
        "space s",
        Code(Code::Symbols { project: false }),
        Both,
        "symbols",
    ),
    b(
        "space S",
        Code(Code::Symbols { project: true }),
        Both,
        "symbols in the project",
    ),
    b(
        "] d",
        Code(Code::Problem { forward: true }),
        Both,
        "next problem",
    ),
    b(
        "[ d",
        Code(Code::Problem { forward: false }),
        Both,
        "previous problem",
    ),
    b(
        "] D",
        Code(Code::EdgeProblem { last: true }),
        Both,
        "last problem",
    ),
    b(
        "[ D",
        Code(Code::EdgeProblem { last: false }),
        Both,
        "first problem",
    ),
    b("] g", go(Target::Change, true), Both, "next change"),
    b("[ g", go(Target::Change, false), Both, "previous change"),
    b("] G", EdgeChange { last: true }, Both, "last change"),
    b("[ G", EdgeChange { last: false }, Both, "first change"),
    b("] f", go(Target::Function, true), Both, "next function"),
    b(
        "[ f",
        go(Target::Function, false),
        Both,
        "previous function",
    ),
    b("] t", go(Target::Type, true), Both, "next type"),
    b("[ t", go(Target::Type, false), Both, "previous type"),
    b("] a", go(Target::Argument, true), Both, "next argument"),
    b(
        "[ a",
        go(Target::Argument, false),
        Both,
        "previous argument",
    ),
    b("] c", go(Target::Comment, true), Both, "next comment"),
    b("[ c", go(Target::Comment, false), Both, "previous comment"),
    b("] T", go(Target::Test, true), Both, "next test"),
    b("[ T", go(Target::Test, false), Both, "previous test"),
    b("] p", go(Target::Paragraph, true), Both, "next paragraph"),
    b(
        "[ p",
        go(Target::Paragraph, false),
        Both,
        "previous paragraph",
    ),
    b("] e", go(Target::Entry, true), Both, "next entry"),
    b("[ e", go(Target::Entry, false), Both, "previous entry"),
    b(
        "] space",
        BlankLine { below: true },
        Both,
        "blank line below",
    ),
    b(
        "[ space",
        BlankLine { below: false },
        Both,
        "blank line above",
    ),
    b("S-tab", Smart, Both, "markdown table cell, footnote"),
    b("C-w v", Split { right: true }, Both, "split to the right"),
    b("C-w s", Split { right: false }, Both, "split below"),
    b(
        "C-w >",
        Divider { right: true },
        Both,
        "move the divider right",
    ),
    b(
        "C-w <",
        Divider { right: false },
        Both,
        "move the divider left",
    ),
    b(":", Command, Both, "command"),
    b("esc", Escape, Select, "normal mode"),
];

/// The name `key` has in the table.
pub fn name(key: &KeyEvent) -> Option<String> {
    let base = match key.code {
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Esc => "esc".into(),
        KeyCode::Enter => "ret".into(),
        KeyCode::Backspace => "bs".into(),
        KeyCode::Delete => "del".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::BackTab => "S-tab".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pgup".into(),
        KeyCode::PageDown => "pgdn".into(),
        _ => return None,
    };
    let mut out = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        out.push_str("C-");
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        out.push_str("A-");
    }
    out.push_str(&base);
    Some(out)
}

/// What the keys typed so far come to in `select` mode or not.
pub enum Found {
    Run(Cmd),
    /// More keys could finish a binding.
    Partial,
    None,
}

fn fits(bind: &Bind, select: bool) -> bool {
    match bind.modes {
        In::Both => true,
        In::Select => select,
    }
}

/// Prefixes that stay pending after a key runs, until Esc, with the prefix whose bindings
/// they take.
const STICKY: &[(&str, &str)] = &[("Z", "z")];

/// Whether `prefix` stays pending after its keys run.
pub fn is_sticky(prefix: &str) -> bool {
    STICKY.iter().any(|(s, _)| *s == prefix)
}

/// `seq` with a sticky prefix swapped for the prefix whose bindings it takes.
fn unstick(seq: &str) -> std::borrow::Cow<'_, str> {
    for (sticky, like) in STICKY {
        if seq == *sticky {
            return (*like).into();
        }
        if let Some(rest) = seq.strip_prefix(&format!("{sticky} ")) {
            return format!("{like} {rest}").into();
        }
    }
    seq.into()
}

/// Whether `key` is bound to undo, true, or redo, false.
pub fn undo_key(key: &KeyEvent) -> Option<bool> {
    match find(&name(key)?, false) {
        Found::Run(Cmd::Undo) => Some(true),
        Found::Run(Cmd::Redo) => Some(false),
        _ => None,
    }
}

pub fn find(seq: &str, select: bool) -> Found {
    let seq = &*unstick(seq);
    let mut partial = false;
    for bind in BINDS.iter().filter(|b| fits(b, select)) {
        if bind.keys == seq {
            return Found::Run(bind.cmd);
        }
        partial |= bind
            .keys
            .strip_prefix(seq)
            .is_some_and(|rest| rest.starts_with(' '));
    }
    if partial { Found::Partial } else { Found::None }
}

/// Prefixes inside a prefix's menu, with their labels there.
const GROUPS: &[(&str, &str)] = &[("space m", "mode"), ("space z", "fold")];

/// The bindings after `prefix`, each with its next key and label, for a prefix's menu. A
/// prefix inside it shows once, under its group label.
pub fn after(prefix: &str, select: bool) -> Vec<(&'static str, &'static str)> {
    let prefix = &*unstick(prefix);
    let start = format!("{prefix} ");
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for b in BINDS.iter().filter(|b| fits(b, select)) {
        let Some(rest) = b.keys.strip_prefix(start.as_str()) else {
            continue;
        };
        let item = match rest.split_once(' ') {
            None => (rest, b.label),
            Some((next, _)) => {
                let keys = &b.keys[..start.len() + next.len()];
                let label = GROUPS.iter().find(|(g, _)| *g == keys).map_or("", |g| g.1);
                (next, label)
            }
        };
        if !out.iter().any(|(k, _)| *k == item.0) {
            out.push(item);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_inside_a_menu_shows_once_under_its_label() {
        let space = after("space", false);
        assert_eq!(space.iter().filter(|(k, _)| *k == "m").count(), 1);
        assert!(space.contains(&("m", "mode")));
        assert!(after("space m", false).contains(&("r", "review")));
    }

    #[test]
    fn every_group_names_a_prefix_in_use() {
        for (g, _) in GROUPS {
            assert!(matches!(find(g, false), Found::Partial), "{g}");
        }
    }

    #[test]
    fn every_binding_is_unique_in_its_modes_and_no_binding_hides_another() {
        for (i, a) in BINDS.iter().enumerate() {
            for z in &BINDS[i + 1..] {
                let shared = [false, true]
                    .into_iter()
                    .any(|select| fits(a, select) && fits(z, select));
                if !shared {
                    continue;
                }
                assert_ne!(a.keys, z.keys, "{} is bound twice", a.keys);
                let hides = |x: &str, y: &str| y.starts_with(&format!("{x} "));
                assert!(
                    !hides(a.keys, z.keys) && !hides(z.keys, a.keys),
                    "{} and {} overlap",
                    a.keys,
                    z.keys
                );
            }
        }
    }
}
