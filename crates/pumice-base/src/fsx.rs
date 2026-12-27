//! File helpers. Every write that matters goes through [`write_atomic`].

use crate::error::{Error, Result, ResultExt};
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Folders whose content the trash refuses. Tests use it, because no real trash refuses on demand.
#[doc(hidden)]
pub static TRASH_REFUSES: parking_lot::Mutex<Vec<PathBuf>> = parking_lot::Mutex::new(Vec::new());

/// Write to a sibling temp file, flush, then rename over the target. A crash leaves either the
/// old file or the new one, never half of each.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).with_ctx(|| format!("Creating {}", parent.display()))?;
    let tmp = parent.join(format!(
        ".{}.{}-{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let run = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_data()?;
        drop(f);
        rename_retry(&tmp, path)
    };
    run()
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
        .with_ctx(|| format!("Writing {}", path.display()))
}

/// Antivirus scanners on Windows briefly hold new files open; a few retries hide that.
pub fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut wait = 5;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if wait <= 160 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                wait *= 2;
            }
            Err(e) => return Err(e),
        }
    }
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_ctx(|| format!("Reading {}", path.display()))?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    serde_json::from_slice(bytes).with_ctx(|| format!("Reading {}", path.display()))
}

/// `Ok(None)` when the file does not exist.
pub fn read_json_opt<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match read_json(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.code == crate::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Join an untrusted relative path (from a zip, a modpack or a plugin) and refuse anything that
/// would escape `base`: absolute paths, `..`, drive letters, alternate streams, device names.
pub fn safe_join(base: &Path, rel: &str) -> Result<PathBuf> {
    let bad = || Error::invalid(format!("Unsafe path: {rel}"));
    let normal = rel.replace('\\', "/");
    if normal.is_empty() || normal.starts_with('/') || normal.contains('\0') || normal.contains(':') {
        return Err(bad());
    }
    let mut out = base.to_path_buf();
    let mut pushed = false;
    for comp in Path::new(&normal).components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_str().ok_or_else(bad)?;
                if is_reserved_windows_name(s) || (s.ends_with('.') || s.ends_with(' ')) && cfg!(windows) {
                    return Err(bad());
                }
                out.push(part);
                pushed = true;
            }
            Component::CurDir => {}
            _ => return Err(bad()),
        }
    }
    if pushed { Ok(out) } else { Err(bad()) }
}

fn is_reserved_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit() && c != '0'))
}

/// Turn any text into a file name that is valid on every platform.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).trim_start_matches('.');
    let mut out: String = trimmed.chars().take(120).collect();
    if out.is_empty() || is_reserved_windows_name(&out) {
        out = format!("_{out}");
    }
    out
}

/// Lowercase ASCII slug for folder names and ids.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches(['-', '.']).chars().take(48).collect();
    let out = out.trim_matches(['-', '.']).to_string();
    if out.is_empty() {
        "instance".into()
    } else if is_reserved_windows_name(&out) {
        format!("{out}-1")
    } else {
        out
    }
}

/// Copy a tree. Returns the number of bytes copied. Symlinks are followed only for files.
pub fn copy_dir(from: &Path, to: &Path) -> Result<u64> {
    copy_dir_filtered(from, to, &|_| true)
}

/// Copy a tree, keeping only entries for which `keep(relative_path)` returns true.
pub fn copy_dir_filtered(from: &Path, to: &Path, keep: &dyn Fn(&Path) -> bool) -> Result<u64> {
    let mut total = 0;
    std::fs::create_dir_all(to)?;
    let mut it = walkdir::WalkDir::new(from).min_depth(1).into_iter();
    while let Some(entry) = it.next() {
        let entry = entry?;
        let rel = entry.path().strip_prefix(from).map_err(|e| Error::internal(e.to_string()))?;
        if !keep(rel) {
            if entry.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        let dest = to.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else if entry.path().is_file() {
            if let Some(p) = dest.parent() {
                std::fs::create_dir_all(p)?;
            }
            total += copy_file(entry.path(), &dest).with_ctx(|| format!("Copying {}", rel.display()))?;
        }
    }
    Ok(total)
}

/// Copy one file, using a copy-on-write clone where the file system supports it.
///
/// A file already at `to` stays until the copy is complete, so a full disk costs nothing.
pub fn copy_file(from: &Path, to: &Path) -> std::io::Result<u64> {
    replace_with(to, |to| match reflink_copy::reflink_or_copy(from, to)? {
        Some(copied) => Ok(copied),
        None => Ok(std::fs::metadata(to)?.len()),
    })
}

/// Let `make` write a new file at `dest`. When something is there already, the new file is made
/// next to it and takes its place only when it is complete.
pub(crate) fn replace_with<T>(dest: &Path, make: impl FnOnce(&Path) -> std::io::Result<T>) -> std::io::Result<T> {
    match std::fs::symlink_metadata(dest) {
        // Something that could not be read must not be mistaken for nothing.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        Err(_) => {
            return make(dest).inspect_err(|_| {
                let _ = std::fs::remove_file(dest);
            });
        }
        Ok(m) if m.is_dir() => return Err(std::io::Error::other(format!("{} is a folder", dest.display()))),
        Ok(_) => {}
    }
    let (new, old) = (sibling(dest, "new"), sibling(dest, "old"));
    let run = || {
        let made = make(&new)?;
        if rename_retry(&new, dest).is_err() {
            // Windows does not rename over a read-only file, but it does move one out of the way.
            std::fs::rename(dest, &old)?;
            if let Err(e) = std::fs::rename(&new, dest) {
                std::fs::rename(&old, dest)?;
                return Err(e);
            }
            let _ = std::fs::remove_file(&old);
        }
        Ok(made)
    };
    let done = run();
    // Also after a success: renaming a hard link over another link to the same file does nothing.
    let _ = std::fs::remove_file(&new);
    done
}

/// A free hidden name in the same folder, so that a rename stays on one drive.
fn sibling(path: &Path, what: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    path.with_file_name(format!(".{name}.{}-{}.{what}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)))
}

pub fn dir_size(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Windows and macOS see `Config/a` and `config/a` as one file.
pub const CASE_FOLDS: bool = cfg!(any(windows, target_os = "macos"));

/// A path as this system tells files apart. Two names with the same key are the same file.
pub fn path_key(path: &str) -> String {
    if CASE_FOLDS { path.to_lowercase() } else { path.to_string() }
}

/// Forward-slash relative path, the form used in every manifest.
pub fn rel_str(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(parts.join("/"))
}

/// Move to the system trash. When the trash does not take it (too big, too deep, a network drive, no
/// trash at all) nothing is deleted and the error has the code `trash_unavailable`: only a person can
/// decide to lose a file for good. `PUMICE_NO_TRASH=1` deletes right away, for tests.
pub fn trash(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    let refused = |why: String| {
        Error::new(crate::ErrorCode::TrashUnavailable, format!("The system trash does not take \"{}\": {why}", path.display()))
            .key("error.trash.unavailable")
            .hint("Nothing was deleted. Close programs that use it, or delete it for good.")
            .details(serde_json::json!({ "path": path, "reason": why }))
    };
    if TRASH_REFUSES.lock().iter().any(|p| path.starts_with(p)) {
        return Err(refused("refused".into()));
    }
    if std::env::var_os("PUMICE_NO_TRASH").is_some() {
        return remove_all(path);
    }
    trash::delete(path).map_err(|e| refused(e.to_string()))
}

/// Delete something the user cannot get back otherwise. `permanent` is their explicit answer to
/// the error of [`trash`].
pub fn dispose(path: &Path, permanent: bool) -> Result<()> {
    if permanent { remove_all(path) } else { trash(path) }
}

/// Move to the system trash, or delete when that is not possible. Only for files that can be made or
/// downloaded again; everything else goes through [`dispose`].
pub fn trash_or_remove(path: &Path) -> Result<()> {
    match trash(path) {
        Err(e) if e.code == crate::ErrorCode::TrashUnavailable => remove_all(path),
        other => other,
    }
}

pub fn remove_all(path: &Path) -> Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    if meta.is_dir() {
        std::fs::remove_dir_all(path)?
    } else {
        std::fs::remove_file(path)?
    }
    Ok(())
}

pub fn mtime_ms(path: &Path) -> Option<i64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// Run blocking file work without stalling the async runtime.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await?
}

/// Open a file or folder with the system handler.
pub fn open_path(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(Error::not_found(format!("{} does not exist", path.display())));
    }
    let mut cmd = if cfg!(windows) {
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    crate::child::clean_env(&mut cmd);
    cmd.arg(path).spawn().map(|_| ()).ctx("Opening the file manager")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_blocks_escapes() {
        let base = Path::new("base");
        assert!(safe_join(base, "mods/a.jar").is_ok());
        assert!(safe_join(base, "./config/x.toml").is_ok());
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:/x", "C:\\x", "a:stream", "", ".", "NUL", "a/con.txt", "..\\x"] {
            assert!(safe_join(base, bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn slugs_and_names() {
        assert_eq!(slug("RushMines 26.4!"), "rushmines-26.4");
        assert_eq!(slug("¡¡¡"), "instance");
        assert_eq!(slug("NUL"), "nul-1");
        assert_eq!(sanitize_filename("a/b:c*.jar"), "a_b_c_.jar");
        assert_eq!(sanitize_filename("..."), "_");
    }

    #[test]
    fn atomic_write_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("deep/x.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_copy_keeps_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::write(&to, "precious").unwrap();
        assert!(copy_file(&from, &to).is_err(), "there is no source");
        assert_eq!(std::fs::read(&to).unwrap(), b"precious");
        let half = replace_with(&to, |p| {
            std::fs::write(p, "ha")?;
            Err::<(), _>(std::io::Error::other("disk full"))
        });
        assert!(half.is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"precious");

        copy_file(&to, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"precious", "a file can be copied onto itself");
        std::fs::write(&from, "newer").unwrap();
        let mut ro = std::fs::metadata(&to).unwrap().permissions();
        ro.set_readonly(true);
        std::fs::set_permissions(&to, ro).unwrap();
        assert_eq!(copy_file(&from, &to).unwrap(), 5);
        assert_eq!(std::fs::read(&to).unwrap(), b"newer");
        assert!(copy_file(&from, dir.path()).is_err(), "a folder is never replaced by a file");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "no temporary file stays");
    }

    #[test]
    fn nothing_is_deleted_when_the_trash_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        std::fs::create_dir(&world).unwrap();
        std::fs::write(world.join("level.dat"), "x").unwrap();
        TRASH_REFUSES.lock().push(dir.path().to_path_buf());
        let e = dispose(&world, false).unwrap_err();
        assert_eq!(serde_json::to_value(&e).unwrap()["code"], "trash_unavailable");
        assert_eq!(e.details.unwrap()["path"], serde_json::json!(world));
        assert!(world.join("level.dat").exists());
        dispose(&world, true).unwrap();
        assert!(!world.exists());
        trash(&world).unwrap();
        std::fs::write(&world, "a jar").unwrap();
        trash_or_remove(&world).unwrap();
        assert!(!world.exists(), "replaceable files do not need the trash");
    }
}
