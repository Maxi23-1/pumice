//! Content-addressed object store.
//!
//! A mod used by five instances is downloaded once and stored once: instances receive a
//! copy-on-write clone where the file system supports it, a hard link otherwise, and a plain
//! copy as the last resort. Snapshots use the same store, so they cost only what changed.

use crate::error::{Error, Result, ResultExt};
use crate::fsx;
use parking_lot::Mutex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Notify;

#[derive(Clone)]
pub struct ObjectStore {
    root: PathBuf,
    gate: Arc<Gate>,
}

/// Keeps the clean-up away from work that relies on objects no list mentions yet.
#[derive(Default)]
struct Gate {
    /// Works in progress, and whether a clean-up runs.
    state: Mutex<(usize, bool)>,
    free: Notify,
}

/// While this lives, no object is deleted. See [`ObjectStore::hold`].
pub struct Hold(Arc<Gate>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.state.lock().0 -= 1;
    }
}

/// A clean-up in progress. See [`ObjectStore::begin_collect`].
pub struct Collecting<'a>(&'a ObjectStore);

impl Drop for Collecting<'_> {
    fn drop(&mut self) {
        self.0.gate.state.lock().1 = false;
        self.0.gate.free.notify_waiters();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// Copy-on-write clone: independent file, shared blocks.
    Clone,
    HardLink,
    Copy,
}

impl ObjectStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root, gate: Arc::default() }
    }

    /// Keep every object until the returned value is dropped. Hold it from the first look into the
    /// store until the list that names the objects is saved. Waits for a clean-up that is running;
    /// holding it more than once is fine.
    pub async fn hold(&self) -> Hold {
        loop {
            let freed = self.gate.free.notified();
            tokio::pin!(freed);
            freed.as_mut().enable();
            {
                let mut s = self.gate.state.lock();
                if !s.1 {
                    s.0 += 1;
                    return Hold(self.gate.clone());
                }
            }
            freed.await;
        }
    }

    /// Announce a clean-up, before looking for the objects still in use. Refused while something
    /// is being installed.
    pub fn begin_collect(&self) -> Result<Collecting<'_>> {
        let mut s = self.gate.state.lock();
        if s.0 > 0 || s.1 {
            return Err(Error::conflict("Files are being installed right now")
                .key("error.store.busy")
                .hint("Clean up again when it is done."));
        }
        s.1 = true;
        Ok(Collecting(self))
    }

    pub fn path(&self, sha1: &str) -> PathBuf {
        self.root.join(sha1.get(..2).unwrap_or("00")).join(sha1)
    }

    pub fn has(&self, sha1: &str) -> bool {
        is_sha1(sha1) && self.path(sha1).is_file()
    }

    /// Add a file by content. Returns `(sha1, size)`.
    pub fn put_file(&self, file: &Path) -> Result<(String, u64)> {
        let (hash, size) = sha1_file(file)?;
        let dest = self.path(&hash);
        if !dest.exists() {
            let tmp = self.tmp(&hash)?;
            fsx::copy_file(file, &tmp).with_ctx(|| format!("Storing {}", file.display()))?;
            fsx::rename_retry(&tmp, &dest)?;
        }
        Ok((hash, size))
    }

    pub fn put_bytes(&self, bytes: &[u8]) -> Result<String> {
        let hash = hex::encode(Sha1::digest(bytes));
        let dest = self.path(&hash);
        if !dest.exists() {
            fsx::write_atomic(&dest, bytes)?;
        }
        Ok(hash)
    }

    pub fn read(&self, sha1: &str) -> Result<Vec<u8>> {
        check(sha1)?;
        std::fs::read(self.path(sha1)).with_ctx(|| format!("Reading object {sha1}"))
    }

    /// Place an immutable file (a jar, a pack) in an instance as cheaply as possible.
    pub fn link(&self, sha1: &str, dest: &Path) -> Result<LinkKind> {
        let src = self.prepare(sha1, dest)?;
        fsx::replace_with(dest, |dest| {
            if reflink_copy::reflink(&src, dest).is_ok() {
                return Ok(LinkKind::Clone);
            }
            if std::fs::hard_link(&src, dest).is_ok() {
                return Ok(LinkKind::HardLink);
            }
            std::fs::copy(&src, dest).map(|_| LinkKind::Copy)
        })
        .with_ctx(|| format!("Writing {}", dest.display()))
    }

    /// Place a file the game may edit in place (configs, options). Never hard-linked, because an
    /// in-place edit would change the stored object and every other instance with it.
    pub fn copy_out(&self, sha1: &str, dest: &Path) -> Result<()> {
        let src = self.prepare(sha1, dest)?;
        fsx::copy_file(&src, dest).with_ctx(|| format!("Writing {}", dest.display()))?;
        Ok(())
    }

    fn prepare(&self, sha1: &str, dest: &Path) -> Result<PathBuf> {
        check(sha1)?;
        let src = self.path(sha1);
        if !src.is_file() {
            return Err(Error::not_found(format!("Object {sha1} is not in the store")));
        }
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        Ok(src)
    }

    fn tmp(&self, hash: &str) -> Result<PathBuf> {
        let dir = self.root.join(&hash[..2]);
        std::fs::create_dir_all(&dir)?;
        Ok(dir.join(format!(".{hash}.{}.tmp", uuid_like())))
    }
}

impl Collecting<'_> {
    /// Delete every object not in `keep`. Returns `(count, bytes)` freed.
    pub fn sweep(self, keep: &HashSet<String>) -> Result<(u64, u64)> {
        let (mut n, mut bytes) = (0, 0);
        if !self.0.root.exists() {
            return Ok((0, 0));
        }
        for e in walkdir::WalkDir::new(&self.0.root).min_depth(2).max_depth(2) {
            let e = e?;
            let name = e.file_name().to_string_lossy();
            if e.file_type().is_file() && !keep.contains(name.as_ref()) {
                bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                std::fs::remove_file(e.path())?;
                n += 1;
            }
        }
        Ok((n, bytes))
    }
}

fn uuid_like() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

pub fn is_sha1(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn check(s: &str) -> Result<()> {
    if is_sha1(s) { Ok(()) } else { Err(Error::invalid("Not a SHA-1 hash")) }
}

/// `(hex sha1, size)` of a file, streamed.
pub fn sha1_file(path: &Path) -> Result<(String, u64)> {
    let mut f = std::fs::File::open(path).with_ctx(|| format!("Opening {}", path.display()))?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut size = 0;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hex::encode(h.finalize()), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_links_and_collects() {
        let dir = tempfile::tempdir().unwrap();
        let s = ObjectStore::new(dir.path().join("store"));
        let src = dir.path().join("a.jar");
        std::fs::write(&src, b"jar bytes").unwrap();
        let (hash, size) = s.put_file(&src).unwrap();
        assert_eq!(size, 9);
        assert_eq!(s.put_bytes(b"jar bytes").unwrap(), hash);
        s.link(&hash, &dir.path().join("x/mods/a.jar")).unwrap();
        s.copy_out(&hash, &dir.path().join("x/config.txt")).unwrap();
        std::fs::write(dir.path().join("x/config.txt"), b"edited").unwrap();
        assert_eq!(s.read(&hash).unwrap(), b"jar bytes", "editing a copy must not touch the store");
        assert!(s.link("../../etc", &dir.path().join("y")).is_err());
        assert_eq!(s.begin_collect().unwrap().sweep(&HashSet::new()).unwrap(), (1, 9));
        assert!(!s.has(&hash));
        assert_eq!(std::fs::read(dir.path().join("x/mods/a.jar")).unwrap(), b"jar bytes");
    }

    #[test]
    fn linking_twice_leaves_one_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = ObjectStore::new(dir.path().join("store"));
        let hash = s.put_bytes(b"jar").unwrap();
        let to = dir.path().join("mods/a.jar");
        s.link(&hash, &to).unwrap();
        s.link(&hash, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"jar");
        assert_eq!(std::fs::read_dir(to.parent().unwrap()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn installs_and_the_clean_up_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let s = ObjectStore::new(dir.path().join("store"));
        let outer = s.hold().await;
        let inner = s.hold().await;
        drop(outer);
        assert_eq!(s.begin_collect().map(drop).unwrap_err().code, crate::ErrorCode::Conflict);
        drop(inner);
        let cleaning = s.begin_collect().unwrap();
        assert!(s.begin_collect().is_err());
        let short = std::time::Duration::from_millis(30);
        assert!(tokio::time::timeout(short, s.hold()).await.is_err(), "an install waits for the clean-up");
        let s2 = s.clone();
        let waiting = tokio::spawn(async move { drop(s2.hold().await) });
        tokio::time::sleep(short).await;
        drop(cleaning);
        tokio::time::timeout(std::time::Duration::from_secs(5), waiting).await.unwrap().unwrap();
        assert!(s.begin_collect().is_ok());
    }
}
