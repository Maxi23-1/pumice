//! `session.lock`: the game holds an exclusive lock on it while a world is open (1.16 and later).

use super::World;
use pumice_base::prelude::*;
use std::fs::{File, TryLockError};

/// Keeps the game from opening the world while files are being changed.
pub struct WorldLock(#[allow(dead_code, reason = "held for its Drop")] Option<File>);

pub fn in_use(world: &World) -> Error {
    Error::conflict(format!("The world \"{}\" is open in the game", world.folder))
        .key("error.worlds.open")
        .hint("Leave the world, or close the game, and try again.")
}

impl World {
    /// True while a game or a server has the world open.
    pub fn is_open(&self) -> bool {
        matches!(try_lock(&self.dir.join("session.lock")), Ok(None))
    }

    /// Lock the world for editing, or say that it is in use.
    pub fn lock(&self, ctx: &App) -> Result<WorldLock> {
        let path = self.dir.join("session.lock");
        // Before 1.16 the file held a timestamp and no lock was taken, so all that can be known
        // is whether the instance is running.
        let old_style = std::fs::metadata(&path).is_ok_and(|m| m.len() == 8);
        if old_style && crate::running::is_running(ctx, &self.instance) {
            return Err(in_use(self));
        }
        match try_lock(&path).with_ctx(|| format!("Locking the world \"{}\"", self.folder))? {
            None => Err(in_use(self)),
            Some(guard) => Ok(guard),
        }
    }
}

/// `Ok(None)` when somebody else holds the lock.
fn try_lock(path: &Path) -> std::io::Result<Option<WorldLock>> {
    let file = match File::options().read(true).write(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Some(WorldLock(None))),
        // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION
        Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => return Ok(None),
        Err(e) => return Err(e),
    };
    match lock_file(&file) {
        Ok(()) => Ok(Some(WorldLock(Some(file)))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

#[cfg(not(unix))]
fn lock_file(f: &File) -> Result<(), TryLockError> {
    f.try_lock()
}

/// Java's `FileLock` is a POSIX record lock. `File::try_lock` uses `flock`, which does not see those.
#[cfg(unix)]
fn lock_file(f: &File) -> Result<(), TryLockError> {
    use rustix::fs::{FlockOperation, fcntl_lock};
    fcntl_lock(f, FlockOperation::NonBlockingLockExclusive).map_err(|e| match e {
        rustix::io::Errno::AGAIN | rustix::io::Errno::ACCESS => TryLockError::WouldBlock,
        e => TryLockError::Error(e.into()),
    })
}
