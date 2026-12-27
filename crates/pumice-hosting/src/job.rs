//! Child processes that must not outlive the launcher.

/// Keeps a job alive. Only Windows has jobs; elsewhere this holds nothing.
#[derive(Default)]
pub struct Guard {
    #[cfg(windows)]
    job: Option<win32job::Job>,
}

impl Guard {
    /// End everything that is still in the job.
    pub fn end(self) {
        #[cfg(windows)]
        drop(self.job);
    }
}

/// Options every hidden child needs. Call it from an async task, not from a blocking thread: on
/// Linux the child is tied to the thread that starts it.
pub fn prepare(cmd: &mut tokio::process::Command) {
    pumice_base::child::clean_env(cmd.as_std_mut());
    // CREATE_NO_WINDOW and CREATE_NEW_PROCESS_GROUP: no black window, and Ctrl+C in a terminal
    // that runs the launcher must not reach the server before it was asked to save.
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000 | 0x0000_0200);
    #[cfg(unix)]
    cmd.process_group(0);
}

/// Ask Linux to end the child when the launcher dies. Java saves the world on SIGTERM.
#[cfg(target_os = "linux")]
pub fn die_with_parent(cmd: &mut tokio::process::Command) {
    // SAFETY: the only call between fork and exec is one `prctl` system call, which is
    // async-signal-safe and allocates nothing. There is no safe way to set this from outside.
    unsafe {
        cmd.pre_exec(|| rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::TERM)).map_err(Into::into));
    }
}

#[cfg(not(target_os = "linux"))]
pub fn die_with_parent(_: &mut tokio::process::Command) {}

/// Put a running child, and everything it starts, into a job that ends when the guard is dropped
/// or this process dies, however that happens.
#[cfg(windows)]
pub fn contain(child: &tokio::process::Child) -> Guard {
    let make = || -> std::result::Result<win32job::Job, String> {
        let mut limits = win32job::ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        let job = win32job::Job::create_with_limit_info(&limits).map_err(|e| e.to_string())?;
        let handle = child.raw_handle().ok_or("the process ended at once")?;
        job.assign_process(handle as isize).map_err(|e| e.to_string())?;
        Ok(job)
    };
    Guard { job: make().inspect_err(|e| tracing::warn!("a child process may outlive the launcher: {e}")).ok() }
}

#[cfg(not(windows))]
pub fn contain(_: &tokio::process::Child) -> Guard {
    Guard::default()
}
