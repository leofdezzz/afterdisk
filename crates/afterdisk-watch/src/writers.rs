//! Who has a file open for writing?
//!
//! This is evidence, not proof: the process had the file open for writing around
//! the time it changed. Proof needs elevated privileges (fanotify, ETW). Programs
//! that open, write and close quickly are usually missed.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Writer {
    pub pid: u32,
    pub name: String,
    /// Process start, seconds since the Unix epoch.
    pub started: i64,
    /// Parent, grandparent and so on, when it was seen.
    #[serde(skip)]
    pub ancestors: Vec<u32>,
}

#[cfg(target_os = "linux")]
pub fn find(paths: &HashSet<PathBuf>) -> HashMap<PathBuf, Writer> {
    use std::os::unix::fs::PermissionsExt;
    let mut out: HashMap<PathBuf, Writer> = HashMap::new();
    let own = std::process::id();
    for proc in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = proc.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        if pid == own {
            continue;
        }
        // Other users' processes are not readable; that is fine.
        for fd in std::fs::read_dir(proc.path().join("fd")).into_iter().flatten().flatten() {
            let Ok(target) = std::fs::read_link(fd.path()) else { continue };
            if !paths.contains(&target) {
                continue;
            }
            // The link's own mode says how the descriptor was opened.
            let writable = std::fs::symlink_metadata(fd.path())
                .is_ok_and(|m| m.permissions().mode() & 0o200 != 0);
            if writable && let Some(w) = describe(pid) {
                // Children inherit descriptors; the oldest holder is the likely origin.
                match out.get(&target) {
                    Some(o) if (o.started, o.pid) <= (w.started, w.pid) => {}
                    _ => drop(out.insert(target, w)),
                }
            }
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn describe(pid: u32) -> Option<Writer> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in parentheses and may itself contain spaces or parentheses.
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    let ticks: i64 = stat[close + 2..].split(' ').nth(19)?.parse().ok()?;
    let boot = std::fs::read_to_string("/proc/stat").ok()?;
    let boot: i64 = boot.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()?;
    // SAFETY: sysconf has no preconditions.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1);
    let parent = |stat: &str| -> Option<u32> {
        stat[stat.rfind(')')? + 2..].split(' ').nth(1)?.parse().ok().filter(|&p| p > 1)
    };
    let mut ancestors = Vec::new();
    let mut next = parent(&stat);
    while let Some(p) = next.filter(|_| ancestors.len() < 32) {
        ancestors.push(p);
        next = std::fs::read_to_string(format!("/proc/{p}/stat")).ok().and_then(|s| parent(&s));
    }
    let name = stat[open + 1..close].to_owned();
    Some(Writer { pid, name, started: boot + ticks / hz, ancestors })
}

#[cfg(not(target_os = "linux"))]
pub fn find(_: &HashSet<PathBuf>) -> HashMap<PathBuf, Writer> {
    HashMap::new()
}
