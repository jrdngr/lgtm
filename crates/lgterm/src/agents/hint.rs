//! The agent a terminal was started for, which counts when what runs in it can't be told
//! apart, like a wrapper the user's command runs the agent through.

use super::{GONE_POLLS, Kind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hint {
    pub kind: Kind,
    /// Typed at a shell's prompt, so the shell is back once the agent quits. Otherwise the
    /// terminal's first process is the agent, and the terminal closes with it.
    typed: bool,
    ran: bool,
    back: u8,
}

impl Hint {
    pub fn first(kind: Kind) -> Self {
        Hint {
            kind,
            typed: false,
            ran: false,
            back: 0,
        }
    }

    pub fn typed(kind: Kind) -> Self {
        Hint {
            typed: true,
            ..Hint::first(kind)
        }
    }

    /// Whether the terminal's first process being in front means a shell is.
    pub fn over_shell(&self) -> bool {
        self.typed
    }

    /// Whether the hint still holds, polled with whether the shell is in front. It ends once
    /// the shell stays back in front after running something. The shell's startup files may
    /// run programs before the agent, so one glimpse of it isn't enough.
    pub fn holds(&mut self, shell_foreground: bool) -> bool {
        if !shell_foreground {
            self.ran = true;
            self.back = 0;
        } else if self.ran {
            self.back += 1;
        }
        self.back < GONE_POLLS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_hint_ends_once_the_shell_stays_back() {
        let mut h = Hint::typed(Kind::Claude);
        assert!((0..10).all(|_| h.holds(true)), "the agent hasn't started");
        assert!(h.holds(false));
        assert!(h.holds(true), "between two startup programs");
        assert!(h.holds(false));
        assert!(h.holds(true));
        assert!(h.holds(true));
        assert!(!h.holds(true));
    }
}
