//! A program and everything it started. Launchers built on web technology keep most of their
//! memory in child processes, so measuring only the first process would be meaningless.

use pumice_core::base::prelude::*;
use std::collections::HashSet;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

pub struct Tree {
    sys: System,
    root: Pid,
    /// Members seen so far. A child whose parent has ended still belongs to the launcher.
    known: HashSet<Pid>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Reading {
    pub processes: usize,
    /// Memory that would be freed if the launcher was closed.
    pub private_mb: f64,
    /// Sum of resident memory. Counts shared pages once per process, so it is too high.
    pub resident_mb: f64,
    /// Percent of one core since the last reading.
    pub cpu: f64,
}

impl Tree {
    pub fn new(root: u32) -> Result<Self> {
        let root = Pid::from_u32(root);
        let sys = System::new().map_err(|e| Error::unsupported(format!("Processes cannot be read: {e}")))?;
        Ok(Self { sys, root, known: HashSet::from([root]) })
    }

    pub fn read(&mut self) -> Reading {
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_memory().with_cpu());
        loop {
            let before = self.known.len();
            for (pid, p) in self.sys.processes() {
                if p.parent().is_some_and(|q| self.known.contains(&q)) {
                    self.known.insert(*pid);
                }
            }
            if self.known.len() == before {
                break;
            }
        }
        let mut r = Reading::default();
        for p in self.known.iter().filter_map(|pid| self.sys.process(*pid)) {
            // On Linux threads are listed as processes and share their memory.
            if p.thread_kind().is_some() {
                continue;
            }
            r.processes += 1;
            r.resident_mb += p.memory() as f64 / 1048576.0;
            r.private_mb += private(p.pid().as_u32()).unwrap_or(p.memory()) as f64 / 1048576.0;
            r.cpu += f64::from(p.cpu_usage());
        }
        r
    }

    pub fn pids(&self) -> HashSet<u32> {
        self.known.iter().map(|p| p.as_u32()).collect()
    }

    pub fn is_alive(&self) -> bool {
        self.sys.process(self.root).is_some()
    }

    pub fn kill(&mut self) {
        self.read();
        // The root first, so that it does not start its helpers again.
        for pid in std::iter::once(self.root).chain(self.known.iter().copied().filter(|p| *p != self.root)) {
            if let Some(p) = self.sys.process(pid) {
                p.kill();
            }
        }
    }
}

/// Private working set, the number Task Manager shows.
#[cfg(windows)]
fn private(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};
    // SAFETY: plain calls into the system with a structure of the size that is passed along; the
    // handle is checked and closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let ok = K32GetProcessMemoryInfo(h, (&raw mut c).cast(), c.cb);
        CloseHandle(h);
        (ok != 0).then_some(c.PrivateWorkingSetSize as u64)
    }
}

/// Proportional share: shared pages divided by the number of processes that map them.
#[cfg(target_os = "linux")]
fn private(pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
    let line = text.lines().find(|l| l.starts_with("Pss:"))?;
    Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn private(_: u32) -> Option<u64> {
    None
}
