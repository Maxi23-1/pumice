//! The portable copy: a folder that can lie anywhere, a USB drive for example, and leaves nothing
//! behind on the computer.
//!
//! `pumice_core` keeps its own files beside the program. Here is the rest: the identity towards the
//! system, the web view, and updates, for which there is no installer.

use pumice_core::base::paths::Paths;
use std::path::{Path, PathBuf};

/// Copies in different folders do not know of each other, nor of an installed Pumice.
pub fn identity(installed: &str, paths: &Paths) -> String {
    // FNV-1a: stable, and only has to tell folders apart.
    let place = paths.root().to_string_lossy().to_lowercase();
    let n = place.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{installed}.portable-{:08x}", n as u32)
}

/// Started from inside the .zip file, only the program itself is unpacked. It would look like an empty,
/// installed Pumice, and what people do in it would be lost.
#[cfg(windows)]
pub fn is_loose(paths: &Paths) -> bool {
    !paths.is_portable()
        && std::env::var_os("PUMICE_HOME").is_none()
        && std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase()))
            .is_some_and(|n| n.contains("portable"))
}

/// A message without a window of our own.
#[cfg(windows)]
pub fn tell(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Pumice"));
    // SAFETY: both strings end with a zero and live until the call returns.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

/// What the program of an earlier version is called after an update, until the next start.
const OLD: &str = "pumice-old";

/// Remove what the last update left: a running program can be renamed, but not deleted.
pub fn tidy() {
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) else { return };
    for dir in [dir.join("cli"), dir] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == OLD) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Put the files of a new version in the place of the old ones. All or nothing.
///
/// `program` is the running one, which people may have renamed; in the download it is `name`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn replace(fresh: &Path, files: &[String], name: &str, program: &Path) -> std::io::Result<()> {
    let dir = program.parent().ok_or(std::io::ErrorKind::NotFound)?;
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut go = || -> std::io::Result<()> {
        for f in files {
            let to = if f == name { program.to_path_buf() } else { dir.join(f) };
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p)?;
            }
            let old = to.exists().then(|| PathBuf::from(format!("{}.{OLD}", to.display())));
            if let Some(old) = &old {
                let _ = std::fs::remove_file(old);
                std::fs::rename(&to, old)?;
            }
            done.push((to.clone(), old));
            std::fs::rename(fresh.join(f), &to)?;
        }
        Ok(())
    };
    let result = go();
    if result.is_err() {
        for (to, old) in done.iter().rev() {
            let _ = std::fs::remove_file(to);
            if let Some(old) = old {
                let _ = std::fs::rename(old, to);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pumice-portable-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home/data")).unwrap();
        std::fs::create_dir_all(dir.join("new/cli")).unwrap();
        dir
    }
    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn an_update_keeps_the_name_and_the_data() {
        let d = folder("ok");
        let (home, new) = (d.join("home"), d.join("new"));
        let program = home.join("My game.exe");
        std::fs::write(&program, "1").unwrap();
        std::fs::write(home.join("data/worlds"), "mine").unwrap();
        std::fs::write(new.join("Pumice-Portable.exe"), "2").unwrap();
        std::fs::write(new.join("cli/pumice.exe"), "2").unwrap();
        replace(&new, &["Pumice-Portable.exe".into(), "cli/pumice.exe".into()], "Pumice-Portable.exe", &program).unwrap();
        assert_eq!(
            (read(program), read(home.join("cli/pumice.exe")), read(home.join("data/worlds"))),
            ("2".into(), "2".into(), "mine".into())
        );
        assert_eq!(read(home.join("My game.exe.pumice-old")), "1");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_failed_update_changes_nothing() {
        let d = folder("bad");
        let (home, new) = (d.join("home"), d.join("new"));
        let program = home.join("Pumice-Portable.exe");
        std::fs::write(&program, "1").unwrap();
        std::fs::write(new.join("Pumice-Portable.exe"), "2").unwrap();
        // The second file is missing from the download.
        assert!(replace(&new, &["Pumice-Portable.exe".into(), "LICENSE".into()], "Pumice-Portable.exe", &program).is_err());
        assert_eq!(read(program), "1");
        assert!(!home.join("LICENSE").exists() && !home.join("Pumice-Portable.exe.pumice-old").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
