//! What programs started by Pumice inherit from it.

use crate::error::{Error, Result, ResultExt};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Stdio};

/// Keep the launcher's own variables, some of them secret, away from other programs. And undo what
/// an AppImage sets for the libraries it carries: with those, the game and the programs of the
/// system fail in odd ways. Variables that `cmd` sets itself stay.
pub fn clean_env(cmd: &mut Command) {
    let appdir = std::env::var_os("APPDIR").filter(|d| cfg!(target_os = "linux") && !d.is_empty());
    let own: Vec<OsString> = cmd.get_envs().filter(|(_, v)| v.is_some()).map(|(k, _)| k.to_owned()).collect();
    for (k, v) in changes(std::env::vars_os(), appdir.as_deref()) {
        if own.contains(&k) && !private(&k) {
            continue;
        }
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
}

fn private(name: &OsStr) -> bool {
    name.to_string_lossy().to_ascii_uppercase().starts_with("PUMICE_")
}

/// Variables to change (or to remove, without a value) before another program sees them.
fn changes(vars: impl Iterator<Item = (OsString, OsString)>, appdir: Option<&OsStr>) -> Vec<(OsString, Option<OsString>)> {
    let mut out = vec![];
    for (k, v) in vars {
        if private(&k) {
            out.push((k, None));
            continue;
        }
        let Some(dir) = appdir else { continue };
        // The start script of the AppImage also forces a theme. Its value does not name the folder.
        if ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_THEME"].iter().any(|n| k == *n) {
            out.push((k, None));
            continue;
        }
        let all: Vec<_> = std::env::split_paths(&v).collect();
        let kept: Vec<_> = all.iter().filter(|p| !p.as_os_str().is_empty() && !p.starts_with(Path::new(dir))).collect();
        if all.iter().any(|p| p.starts_with(Path::new(dir))) {
            out.push((k, (!kept.is_empty()).then(|| std::env::join_paths(kept).ok()).flatten()));
        }
    }
    out
}

/// When a process started, to tell it from a later one with the same number. Linux knows it in
/// clock ticks since the computer started. Turned into a time of day it would move whenever the
/// clock is set, and a running game would look like another program.
#[cfg(target_os = "linux")]
pub fn started(pid: u32) -> Option<u64> {
    start_ticks(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// The 22nd value. The second one is the name of the program, which may contain anything.
#[cfg(any(target_os = "linux", test))]
fn start_ticks(stat: &str) -> Option<u64> {
    stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}

/// Hand an address to the browser of the system. No shell is involved, so `&` in it is safe.
pub fn open_url(url: &str) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(Error::invalid("Only https addresses are opened"));
    }
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    clean_env(&mut cmd);
    cmd.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(|_| ()).ctx("Opening the browser")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_stays_out_of_other_programs() {
        let list = |v: &[&str]| std::env::join_paths(v).unwrap();
        let app = "/tmp/.mount_Pumice";
        let vars = [
            ("PUMICE_TOKEN", "secret".into()),
            ("APPDIR", app.into()),
            ("GTK_THEME", "Adwaita:light".into()),
            ("HOME", "/home/a".into()),
            ("PATH", list(&["/tmp/.mount_Pumice/usr/bin/", "/usr/bin", "/bin"])),
            ("LD_LIBRARY_PATH", list(&["/tmp/.mount_Pumice/usr/lib/", "/tmp/.mount_Pumice/lib", ""])),
            ("GTK_PATH", "/tmp/.mount_Pumice//usr/lib/gtk-3.0".into()),
            ("XDG_DATA_DIRS", list(&["/usr/share", "/tmp/.mount_PumiceOther/share"])),
        ];
        let vars = || vars.clone().into_iter().map(|(k, v): (_, OsString)| (OsString::from(k), v));
        let got = changes(vars(), Some(OsStr::new(app)));
        let of = |k: &str| got.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(of("PATH"), Some(Some(list(&["/usr/bin", "/bin"]))));
        for k in ["PUMICE_TOKEN", "APPDIR", "GTK_THEME", "LD_LIBRARY_PATH", "GTK_PATH"] {
            assert_eq!(of(k), Some(None), "{k}");
        }
        assert_eq!((of("HOME"), of("XDG_DATA_DIRS")), (None, None));
        assert_eq!(changes(vars(), None).len(), 1, "elsewhere only the private ones go");
    }

    #[test]
    fn finds_the_start_of_a_process() {
        let stat = "625 (java (x) 1 2) S 1 625 625 0 -1 4194560 9 0 0 0 5 1 0 0 20 0 61 0 14351 5000 900 18446744073709551615";
        assert_eq!(start_ticks(stat), Some(14351));
        assert_eq!(start_ticks("625 (java"), None);
        #[cfg(target_os = "linux")]
        assert!(started(std::process::id()).is_some_and(|t| t > 0) && started(u32::MAX).is_none());
    }

    #[test]
    fn only_web_pages_are_opened() {
        for bad in ["http://a.b", "file:///etc/passwd", "calc.exe", ""] {
            assert!(open_url(bad).is_err());
        }
    }
}
