//! The desktop app, the CLI and an MCP server can run at the same time on the same data folder.

use std::fs::File;
use std::path::Path;
use std::time::SystemTime;

/// Held while one of the account files is read, changed and written back. Not re-entrant.
pub struct FileLock {
    _file: Option<File>,
}

impl FileLock {
    /// Some network drives do not support locks. Working without one there is better than not
    /// being able to sign in.
    pub fn take(path: &Path) -> Self {
        let file = File::options().create(true).truncate(false).write(true).open(path).ok();
        Self { _file: file.filter(|f| f.lock().is_ok()) }
    }
}

/// Cheap identity of a file version, to notice writes by another process.
pub type Stamp = Option<(SystemTime, u64)>;

pub fn stamp(path: &Path) -> Stamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}
