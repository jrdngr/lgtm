//! Which agent process a terminal belongs to. Agents start other agents, and daemons start
//! sessions of their own; only the one the terminal runs in front speaks for it.

/// What a process is, as far as telling agents apart goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proc {
    Agent,
    Shell,
    Other,
}

/// Most steps up the process tree a walk takes.
const MAX_DEPTH: usize = 64;

/// A process's parent and what it is.
pub trait Lookup {
    fn parent(&self, pid: i32) -> Option<i32>;
    fn kind(&self, pid: i32) -> Proc;
}

/// The agent process `pid` runs under: itself or its nearest agent ancestor.
pub fn agent_of(pid: i32, look: &impl Lookup) -> Option<i32> {
    let mut at = pid;
    for _ in 0..MAX_DEPTH {
        if look.kind(at) == Proc::Agent {
            return Some(at);
        }
        at = look.parent(at)?;
    }
    None
}

/// Whether agent process `agent` is the terminal's own: the process in front (`front`), or
/// run through shells that are, like the user's agent command run by `zsh -i -c`.
pub fn is_own(agent: i32, front: i32, look: &impl Lookup) -> bool {
    let mut at = agent;
    for _ in 0..MAX_DEPTH {
        if at == front {
            return true;
        }
        let Some(up) = look.parent(at) else {
            return false;
        };
        if look.kind(up) != Proc::Shell {
            return false;
        }
        at = up;
    }
    false
}

/// Whether agent process `pid` was started straight by another agent process, not through a
/// shell: the agent running its own program for a moment, like its search tool, rather than
/// a session of its own.
pub fn is_helper(pid: i32, look: &impl Lookup) -> bool {
    look.parent(pid)
        .is_some_and(|up| look.kind(up) == Proc::Agent)
}

/// Whether a process is a shell, by its name.
pub fn is_shell(name: &str) -> bool {
    matches!(
        name.trim_start_matches('-'),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "login"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Tree(HashMap<i32, (i32, Proc)>);

    impl Lookup for Tree {
        fn parent(&self, pid: i32) -> Option<i32> {
            self.0.get(&pid).map(|p| p.0)
        }
        fn kind(&self, pid: i32) -> Proc {
            self.0.get(&pid).map_or(Proc::Other, |p| p.1)
        }
    }

    fn tree(rows: &[(i32, i32, Proc)]) -> Tree {
        Tree(rows.iter().map(|&(p, up, k)| (p, (up, k))).collect())
    }

    use Proc::{Agent, Other, Shell};

    #[test]
    fn hooks_count_only_from_the_agent_in_front() {
        // 10 shell › 11 claude in front › 12 tool shell › 13 claude -p › 14 hook
        //                               › 15 hook
        let t = tree(&[
            (10, 1, Shell),
            (11, 10, Agent),
            (12, 11, Shell),
            (13, 12, Agent),
            (14, 13, Other),
            (15, 11, Other),
        ]);
        assert_eq!(agent_of(15, &t), Some(11));
        assert!(is_own(11, 11, &t));
        assert_eq!(agent_of(14, &t), Some(13));
        assert!(!is_own(13, 11, &t));
    }

    #[test]
    fn an_agent_running_its_own_binary_is_a_helper_not_a_session() {
        // 11 claude › 16 claude (its search tool); 11 › 12 tool shell › 13 claude -p
        let t = tree(&[
            (11, 10, Agent),
            (12, 11, Shell),
            (13, 12, Agent),
            (16, 11, Agent),
        ]);
        assert!(is_helper(16, &t));
        assert!(!is_helper(13, &t));
    }

    #[test]
    fn an_agent_run_through_the_users_shell_command_is_the_terminals() {
        // 20 login shell › 21 zsh -i -c "cc" in front › 22 claude › 23 hook
        let t = tree(&[
            (20, 1, Shell),
            (21, 20, Shell),
            (22, 21, Agent),
            (23, 22, Other),
        ]);
        assert!(is_own(agent_of(23, &t).unwrap(), 21, &t));
    }

    #[test]
    fn sessions_a_daemon_starts_are_not_the_terminals() {
        // 30 shell › 31 python daemon in front › 32 claude › 33 hook
        let t = tree(&[
            (30, 1, Shell),
            (31, 30, Other),
            (32, 31, Agent),
            (33, 32, Other),
        ]);
        assert!(!is_own(agent_of(33, &t).unwrap(), 31, &t));
        assert_eq!(agent_of(31, &t), None);
    }

    #[test]
    fn login_shells_count_as_shells() {
        assert!(is_shell("-zsh"));
        assert!(is_shell("bash"));
        assert!(!is_shell("python3"));
    }
}
