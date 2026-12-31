//! What agents read about driving lgterm: the playbook `lgterm guide` prints, and the Claude
//! Code skill that points to it.

use std::path::Path;

pub const GUIDE: &str = r#"# Working in lgterm

You run in an lgterm terminal. $LGTERM_TERMINAL_ID is your terminal, like t4. Terminals sit
in panes (splits), panes in spaces, and spaces in the window's layout.

## Starting agents

  lgterm split --right --agent claude --name "api lead" -- "Build the API. Report to t4 with lgterm send."
  lgterm split --down --from t7 --agent codex --name tests -- "Write the tests"
  lgterm tab --agent claude --name "auth" -- "Own the auth subsystem"

- split opens a pane beside yours (--right or --down), tab a tab in your pane, space a new
  space beside yours. --from T opens beside terminal T instead of yours.
- --agent starts the user's configured command for that agent; words after -- are its
  arguments, so a quoted prompt becomes its first message. For a brief longer than a line,
  write it to a file and pass --prompt-file brief.md instead of quoting it.
- --name labels the tab. Name every agent you start.
- Each command prints the new terminal's id. You are its opener.
- Build a grid by splitting: split --right once, then split the new pane --down, then split
  each of those --right with --from.
- Every brief says: one agent per terminal; open a tab with lgterm for another agent, never a
  background session like claude -p in your own terminal.
- Right after starting agents, run lgterm ls and lgterm ps to see they came up as expected.
  Run lgterm ps again whenever the machine is slow, to find which terminal is busy.

## Talking

  lgterm send t9 "Status?"         message an agent; it arrives when the agent ends its turn
  lgterm send t9 - <<'EOF'         a longer message, read from stdin
  lgterm send t9 --re 41 "Yes"     answer message #41
  lgterm send t9 --wait "..."      block until it goes in, 10 minutes at most
                                   (--timeout 30 for 30s)
  lgterm wait t9 [50]              block until t9 is done, blocked or gone, 50 seconds at
                                   most, or 10 minutes; exits 124 when time is up
  lgterm read t9 [--lines 50]      the text on t9's screen
  lgterm status "phase 2: tests"   say what you're doing; shown in ls and on your tab
  lgterm ls [--json] [--tree]      every terminal: id, status, space, name, status line;
                                   --tree puts each under the terminal that opened it;
                                   "also running" names other agents in a terminal, as
                                   they were when ls ran
  lgterm ps [t9]                   CPU and memory per terminal, or t9's heaviest processes

send prints the message's number and whether it went in or was queued. Messages arrive as
"[lgterm message #41 from t4 · name] ..." with the command to reply. Answer with --re and the
number, so the answer arrives with the question it answers even when messages cross. A
queued message goes in when the agent ends its turn; don't send it again. Tell the agents you
start who you are and to report back with lgterm send. Talk to agents with send, never type:
send waits for its turn and never lands in what the user is typing.

Address terminals by id, never by name: a new tab can take an old tab's name. When you talk
to the user, in questions, status lines or your own terminal, call terminals by their tab
names, which is what the user sees, never by id. lgterm ls gives each one's name.

Set a status line when you start a phase of work. Keep it short, and leave out your name:
your tab already shows it.

## Asking the user

  lgterm ask < question.md            ask the user; prints the question's number, like #57
  lgterm ask --after 57 < next.md     held until #57 is answered
  lgterm ask --cancel 57              withdraw #57
  lgterm questions                    your open questions

Ask when a decision needs the user. The user answers in lgterm's window, not in your
terminal, so this works while you or other agents are busy. Write the question in the qq
shape:

  ✅ Q2: <the last decision, from the second question on>

  - <one line per question that decision changed, if any>

  Question 3 of 4
  Q3 — <subject>

  Context:

  - <only the facts that change the answer>

  Options:

  1. <recommended choice> (recommended)
     <what it means, one line>
     - Pro: <what it gets you>
     - Con: <what it costs>
     - Risk: <what could go badly wrong>
  2. <alternative>
     <what it means, one line>
     - Pro: ...

  Recommendation: option 1. <why>

Name terminals in a question by their tab names, never ids like t9; ask refuses a question
that calls an open terminal by id, and says its name. ask also refuses a question without the
`Q<n> — <subject>` line or numbered options. Use --after
when the answer to an earlier question could change this one. End your turn after asking:
the answer arrives as "[lgterm message #60 from the user, re #57 "Q3 — ..."]", with the whole
question you asked after it. An answer picks an option, maybe with notes. A reply instead of
an option means none fit: that question is closed, so rethink it and ask a new one if you
still need one. Questions close with your tab, and survive respawn.

## Cleaning up

  lgterm close t9
  lgterm respawn t9 [--prompt-file brief.md]

You can close terminals you opened, and the ones they opened. Close an agent's tab once its
work is done and reported. Closing ends everything the terminal started, background
processes included.

respawn ends what a terminal runs and starts it again in the same tab, with the same id and
the brief it was opened with, or a new one from --prompt-file. Messages queued for the old
agent are dropped. When an agent loses its context or goes off track, respawn it with an
updated brief rather than opening a new tab: the agents that know its id keep reaching it.

## Limits

- The user can lock a space. In a locked space split, tab, space, layout, close, respawn,
  focus and type are refused; send, ask, wait, read, status, ls and ps still work. Don't work
  around a lock; tell the user.
- One agent per terminal. Don't start other agent sessions in your own terminal, like a
  background claude -p; open a tab for each agent instead.
- Don't close terminals you didn't open, and don't move focus unless asked.
"#;

const SKILL: &str = r#"---
name: lgterm
description: Use when running in lgterm ($LGTERM_TERMINAL_ID is set) and asked to start, coordinate, message or close other agents, split panes, set up a team of agents, or ask the user questions.
---

Run `lgterm guide` and follow it. It covers starting agents in panes and tabs, messaging
them, waiting on them, asking the user questions, and closing their tabs.
"#;

/// Writes the skill into `~/.claude/skills/lgterm` when Claude Code is set up and the file
/// says something else.
pub fn install_skill(home: &Path) {
    let claude = home.join(".claude");
    if !claude.is_dir() {
        return;
    }
    let dir = claude.join("skills").join("lgterm");
    let file = dir.join("SKILL.md");
    if std::fs::read_to_string(&file).is_ok_and(|s| s == SKILL) {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, SKILL)) {
        eprintln!("lgterm: can't write {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_goes_in_only_where_claude_is_set_up() {
        let home = std::env::temp_dir().join(format!("lgterm-guide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        install_skill(&home);
        assert!(!home.join(".claude").exists());
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        install_skill(&home);
        let file = home.join(".claude/skills/lgterm/SKILL.md");
        assert_eq!(std::fs::read_to_string(file).unwrap(), SKILL);
        let _ = std::fs::remove_dir_all(&home);
    }
}
