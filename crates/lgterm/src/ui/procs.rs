//! The processes behind each terminal: whose hooks count, which other agents run there, and
//! what they use of the machine.

use std::collections::HashMap;
use std::time::Duration;

use gpui::App;

use super::Workspace;
use crate::agents::Kind;
use crate::agents::owner::{self, Lookup, Proc};
use crate::ipc::Reply;
use crate::model::{Tab, TermId};
use crate::{procinfo, procs};

/// How long `lgterm ps` watches CPU time.
const SAMPLE: Duration = Duration::from_millis(500);
/// Processes listed for one terminal.
const HEAVIEST: usize = 5;
/// Most characters of a command shown.
const COMMAND_CHARS: usize = 80;

/// Processes as the system reports them.
struct System;

impl Lookup for System {
    fn parent(&self, pid: i32) -> Option<i32> {
        procs::parent(pid)
    }

    fn kind(&self, pid: i32) -> Proc {
        match procinfo::name(pid) {
            Some(name) if owner::is_shell(&name) => Proc::Shell,
            Some(_) if agent_kind(pid).is_some() => Proc::Agent,
            _ => Proc::Other,
        }
    }
}

/// The agent process `pid` runs, if it runs one.
fn agent_kind(pid: i32) -> Option<Kind> {
    let name = procinfo::name(pid)?;
    Kind::from_process(&name).or_else(|| {
        let (exe, argv) = procinfo::command(pid)?;
        Kind::from_command(&exe, &argv)
    })
}

impl Workspace {
    /// Whether a hook sent by process `pid` comes from `term`'s own agent, when that can be
    /// told.
    pub(super) fn hook_is_own(&self, term: TermId, pid: i32, cx: &App) -> Option<bool> {
        let front = self.terms.get(&term)?.view.read(cx).foreground_pid()?;
        let agent = owner::agent_of(pid, &System)?;
        Some(owner::is_own(agent, front, &System))
    }

    /// Agents running in `term` besides its own, like sessions a daemon or another agent
    /// started.
    pub(super) fn extra_agents(&self, term: TermId, cx: &App) -> Vec<(i32, Kind)> {
        let Some(view) = self.terms.get(&term).map(|t| t.view.read(cx)) else {
            return Vec::new();
        };
        let (Some(shell), Some(front)) = (view.shell_pid(), view.foreground_pid()) else {
            return Vec::new();
        };
        procs::descendants(shell)
            .into_iter()
            .filter_map(|pid| Some((pid, agent_kind(pid)?)))
            .filter(|&(pid, _)| {
                !owner::is_own(pid, front, &System) && !owner::is_helper(pid, &System)
            })
            .collect()
    }

    /// Answers `lgterm ps`, after watching for a moment off the main thread.
    pub(super) fn ps(&self, term: Option<TermId>, reply: async_channel::Sender<Reply>, cx: &App) {
        let terms: Vec<TermId> = match term {
            Some(t) => vec![t],
            None => self.model.terms(),
        };
        let watched: Vec<Watched> = terms
            .into_iter()
            .filter_map(|id| {
                let shell = self.terms.get(&id)?.view.read(cx).shell_pid()?;
                let mut pids = vec![shell];
                pids.extend(procs::of_terminal(shell));
                Some(Watched {
                    id,
                    label: self.term_label(Tab::Term(id)),
                    pids,
                })
            })
            .collect();
        let one = term.is_some();
        let _ = std::thread::Builder::new()
            .name("lgterm-ps".into())
            .spawn(move || {
                let before = sample(&watched);
                std::thread::sleep(SAMPLE);
                let after = sample(&watched);
                let text = watched
                    .iter()
                    .map(|w| summarize(&w.pids, &before, &after, SAMPLE))
                    .zip(&watched);
                let out = if one {
                    text.map(|(s, w)| detail(w, &s))
                        .collect::<Vec<_>>()
                        .join("\n")
                } else {
                    let rows = text.map(|(s, w)| row(w, &s));
                    std::iter::once(format!(
                        "{:<6}{:>7}  {:>8}  {:>5}  name",
                        "id", "cpu", "mem", "procs"
                    ))
                    .chain(rows)
                    .collect::<Vec<_>>()
                    .join("\n")
                };
                let _ = reply.send_blocking(Reply::Ok(out));
            });
    }
}

struct Watched {
    id: TermId,
    label: String,
    pids: Vec<i32>,
}

/// CPU nanoseconds and resident bytes of every watched process.
fn sample(watched: &[Watched]) -> HashMap<i32, (u64, u64)> {
    watched
        .iter()
        .flat_map(|w| &w.pids)
        .filter_map(|&pid| Some((pid, procs::usage(pid)?)))
        .collect()
}

/// What a terminal's processes used: CPU percent and bytes in all, and each process's.
#[derive(Debug, PartialEq)]
struct Summary {
    cpu: f64,
    mem: u64,
    procs: usize,
    /// The heaviest processes first: pid, CPU percent, bytes.
    top: Vec<(i32, f64, u64)>,
}

/// Sums what `pids` used between two samples `took` apart. A process that started in
/// between counts from zero; one that ended counts for nothing.
fn summarize(
    pids: &[i32],
    before: &HashMap<i32, (u64, u64)>,
    after: &HashMap<i32, (u64, u64)>,
    took: Duration,
) -> Summary {
    let nanos = took.as_nanos().max(1) as f64;
    let mut each: Vec<(i32, f64, u64)> = pids
        .iter()
        .filter_map(|pid| {
            let &(cpu, mem) = after.get(pid)?;
            let was = before.get(pid).map_or(0, |b| b.0);
            Some((*pid, cpu.saturating_sub(was) as f64 / nanos * 100., mem))
        })
        .collect();
    each.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
    Summary {
        cpu: each.iter().map(|e| e.1).sum(),
        mem: each.iter().map(|e| e.2).sum(),
        procs: each.len(),
        top: each.into_iter().take(HEAVIEST).collect(),
    }
}

fn row(w: &Watched, s: &Summary) -> String {
    format!(
        "{:<6}{:>6.1}%  {:>8}  {:>5}  {}",
        w.id.to_string(),
        s.cpu,
        size(s.mem),
        s.procs,
        w.label
    )
}

fn detail(w: &Watched, s: &Summary) -> String {
    let head = format!(
        "{} · {} · {:.1}% cpu · {} · {} processes",
        w.id,
        w.label,
        s.cpu,
        size(s.mem),
        s.procs
    );
    let lines = s.top.iter().map(|&(pid, cpu, mem)| {
        format!(
            "  {:<7}{:>6.1}%  {:>8}  {}",
            pid,
            cpu,
            size(mem),
            command(pid)
        )
    });
    std::iter::once(head)
        .chain(std::iter::once(format!(
            "  {:<7}{:>7}  {:>8}  command",
            "pid", "cpu", "mem"
        )))
        .chain(lines)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Bytes as MB, or GB from a gigabyte up.
fn size(bytes: u64) -> String {
    let mb = bytes as f64 / (1024. * 1024.);
    if mb >= 1024. {
        format!("{:.1} GB", mb / 1024.)
    } else {
        format!("{mb:.0} MB")
    }
}

/// A process's command line, with its program's folder left off.
fn command(pid: i32) -> String {
    let line = match procinfo::command(pid) {
        Some((_, argv)) if !argv.is_empty() => {
            let program = argv[0].rsplit('/').next().unwrap_or(&argv[0]).to_owned();
            std::iter::once(program)
                .chain(argv[1..].iter().cloned())
                .collect::<Vec<_>>()
                .join(" ")
        }
        _ => procinfo::name(pid).unwrap_or_default(),
    };
    if line.chars().count() > COMMAND_CHARS {
        let cut: String = line.chars().take(COMMAND_CHARS).collect();
        format!("{cut}…")
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_counts_new_processes_from_zero_and_lists_the_heaviest_first() {
        let second = Duration::from_secs(1);
        let before = HashMap::from([(1, (1_000_000_000, 10)), (2, (0, 50))]);
        // 1 used half a CPU, 2 none, 3 started in between and used a quarter, 4 ended.
        let after = HashMap::from([
            (1, (1_500_000_000, 10)),
            (2, (0, 50)),
            (3, (250_000_000, 5)),
        ]);
        let s = summarize(&[1, 2, 3, 4], &before, &after, second);
        assert_eq!(s.procs, 3);
        assert_eq!(s.mem, 65);
        assert!((s.cpu - 75.).abs() < 1e-9);
        let order: Vec<i32> = s.top.iter().map(|t| t.0).collect();
        assert_eq!(order, [1, 3, 2]);
    }
}
