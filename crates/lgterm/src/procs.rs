//! The processes a terminal runs: their tree, what they use of the machine, and ending them.

use std::collections::BTreeSet;
use std::time::Duration;

/// How long processes get to exit after SIGTERM before SIGKILL.
const GRACE: Duration = Duration::from_secs(2);

/// Most levels below a terminal's shell that are walked.
const MAX_DEPTH: usize = 64;

/// Every process under `root`, not counting `root`.
pub fn descendants(root: i32) -> Vec<i32> {
    let mut out = Vec::new();
    let mut level = vec![root];
    for _ in 0..MAX_DEPTH {
        let next: Vec<i32> = level
            .iter()
            .flat_map(|&p| crate::procinfo::children(p))
            .collect();
        if next.is_empty() {
            break;
        }
        out.extend_from_slice(&next);
        level = next;
    }
    out
}

/// Everything a terminal's shell `shell` started: its tree, and whatever is left in its
/// session after its parent went away.
pub fn of_terminal(shell: i32) -> Vec<i32> {
    let mut all: BTreeSet<i32> = descendants(shell).into_iter().collect();
    all.extend(session(shell));
    all.remove(&shell);
    all.into_iter().collect()
}

/// Ends `pids` off the main thread: SIGTERM, then SIGKILL for any still there after [`GRACE`].
pub fn end(pids: Vec<i32>) {
    if pids.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("lgterm-end".into())
        .spawn(move || {
            for &pid in &pids {
                // SAFETY: kill only sends a signal.
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
            std::thread::sleep(GRACE);
            for &pid in &pids {
                // SAFETY: as above; signal 0 only checks the process is there.
                unsafe {
                    if libc::kill(pid, 0) == 0 {
                        libc::kill(pid, libc::SIGKILL);
                    }
                }
            }
        });
}

/// The parent of process `pid`.
#[cfg(target_os = "macos")]
pub fn parent(pid: i32) -> Option<i32> {
    let info = bsd_info(pid)?;
    (info.pbi_ppid > 0).then_some(info.pbi_ppid as i32)
}

#[cfg(target_os = "macos")]
fn bsd_info(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (got == size).then_some(info)
}

/// The processes in session `sid`.
#[cfg(target_os = "macos")]
fn session(sid: i32) -> Vec<i32> {
    all_pids()
        .into_iter()
        // SAFETY: getsid only reads.
        .filter(|&p| p != sid && unsafe { libc::getsid(p) } == sid)
        .collect()
}

#[cfg(target_os = "macos")]
fn all_pids() -> Vec<i32> {
    // SAFETY: a null buffer asks for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return Vec::new();
    }
    let mut pids = vec![0i32; count as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<i32>()) as i32;
    // SAFETY: the buffer holds `bytes` bytes.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(got.max(0) as usize);
    pids.retain(|&p| p > 0);
    pids
}

/// What process `pid` has used: CPU time in nanoseconds, and resident memory in bytes.
#[cfg(target_os = "macos")]
pub fn usage(pid: i32) -> Option<(u64, u64)> {
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: proc_pidinfo writes at most `size` bytes into `info`.
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast(), size) };
    if got != size {
        return None;
    }
    let ticks = info.pti_total_user + info.pti_total_system;
    Some((ticks_to_nanos(ticks), info.pti_resident_size))
}

/// CPU times come in Mach ticks, which are nanoseconds on Intel and not on Apple silicon.
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn ticks_to_nanos(ticks: u64) -> u64 {
    let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: fills the struct it's given.
    unsafe { libc::mach_timebase_info(&raw mut base) };
    if base.denom == 0 {
        return ticks;
    }
    (u128::from(ticks) * u128::from(base.numer) / u128::from(base.denom)) as u64
}

#[cfg(not(target_os = "macos"))]
pub fn parent(_pid: i32) -> Option<i32> {
    None
}

#[cfg(not(target_os = "macos"))]
fn session(_sid: i32) -> Vec<i32> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
pub fn usage(_pid: i32) -> Option<(u64, u64)> {
    None
}
