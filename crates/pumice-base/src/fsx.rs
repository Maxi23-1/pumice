//! File helpers. Every write that matters goes through [`write_atomic`].

use crate::error::{Error, Result, ResultExt};
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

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
pub fn copy_file(from: &Path, to: &Path) -> std::io::Result<u64> {
    if to.exists() {
        std::fs::remove_file(to)?;
    }
    match reflink_copy::reflink_or_copy(from, to)? {
        Some(copied) => Ok(copied),
        None => Ok(std::fs::metadata(to)?.len()),
    }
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

/// Forward-slash relative path, the form used in every manifest.
pub fn rel_str(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    Some(parts.join("/"))
}

/// Move to the system trash; fall back to deleting when there is no trash (servers, containers).
pub fn trash_or_remove(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    if std::env::var_os("PUMICE_NO_TRASH").is_none() && trash::delete(path).is_ok() {
        return Ok(());
    }
    remove_all(path)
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
}
