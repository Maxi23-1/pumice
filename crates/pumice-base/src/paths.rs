//! Where Pumice keeps things.

use crate::error::Result;
use std::path::{Path, PathBuf};

/// File that, placed next to the executable, turns the install into a portable one.
pub const PORTABLE_MARKER: &str = "pumice-portable";

#[derive(Debug, Clone)]
pub struct Paths {
    root: PathBuf,
    instances: PathBuf,
    portable: bool,
}

impl Paths {
    /// Resolution order: explicit argument, `PUMICE_HOME`, portable marker, platform default.
    pub fn resolve(explicit: Option<PathBuf>) -> Self {
        if let Some(root) = explicit.or_else(|| std::env::var_os("PUMICE_HOME").map(PathBuf::from)) {
            return Self::at(root);
        }
        match portable_root() {
            Some(root) => Self { portable: true, ..Self::at(root) },
            None => Self::at(default_root()),
        }
    }

    /// Everything lies next to the program, and nothing is left behind on the computer.
    pub fn is_portable(&self) -> bool {
        self.portable
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let root = std::path::absolute(&root).unwrap_or(root);
        Self { instances: root.join("instances"), root, portable: false }
    }

    /// Point the instances folder somewhere else (setting `dirs.instances`).
    pub fn with_instances_dir(mut self, dir: Option<&Path>) -> Self {
        if let Some(dir) = dir {
            self.instances = dir.to_path_buf();
        }
        self
    }

    pub fn ensure(&self) -> Result<()> {
        for dir in [&self.root, &self.instances] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn db(&self) -> PathBuf {
        self.root.join("pumice.db")
    }
    pub fn instances(&self) -> &Path {
        &self.instances
    }
    pub fn instance(&self, id: &str) -> PathBuf {
        self.instances.join(id)
    }
    /// The game directory (`.minecraft` equivalent) of an instance.
    pub fn game_dir(&self, id: &str) -> PathBuf {
        self.instance(id).join("minecraft")
    }
    /// Shared game files: `assets`, `libraries`, `versions`.
    pub fn meta(&self) -> PathBuf {
        self.root.join("meta")
    }
    pub fn assets(&self) -> PathBuf {
        self.meta().join("assets")
    }
    pub fn libraries(&self) -> PathBuf {
        self.meta().join("libraries")
    }
    pub fn versions(&self) -> PathBuf {
        self.meta().join("versions")
    }
    pub fn java(&self) -> PathBuf {
        self.root.join("java")
    }
    pub fn store(&self) -> PathBuf {
        self.root.join("store")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }
    pub fn themes(&self) -> PathBuf {
        self.root.join("themes")
    }
    pub fn plugins(&self) -> PathBuf {
        self.root.join("plugins")
    }
    pub fn servers(&self) -> PathBuf {
        self.root.join("servers")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    /// Scratch space on the same volume as the data, so renames stay atomic.
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
}

fn portable_root() -> Option<PathBuf> {
    // An AppImage runs from a mounted folder; the file people see is somewhere else.
    let image = if cfg!(target_os = "linux") { std::env::var_os("APPIMAGE").map(PathBuf::from) } else { None };
    image.into_iter().chain(std::env::current_exe().ok()).find_map(|exe| portable_next_to(&exe))
}

fn portable_next_to(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    // The command line tool of the portable download has a folder of its own.
    let above = dir.parent().filter(|_| dir.file_name().is_some_and(|n| n == "cli"));
    [Some(dir), above].into_iter().flatten().find(|d| d.join(PORTABLE_MARKER).exists()).map(|d| d.join("data"))
}

fn default_root() -> PathBuf {
    let name = if cfg!(any(windows, target_os = "macos")) { "Pumice" } else { "pumice" };
    directories::BaseDirs::new().map(|b| b.data_dir().join(name)).unwrap_or_else(|| PathBuf::from(".pumice"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_keeps_everything_beside_the_program() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("cli")).unwrap();
        let (app, cli) = (d.path().join("Pumice-Portable.exe"), d.path().join("cli/pumice.exe"));
        assert_eq!(portable_next_to(&app), None);
        std::fs::write(d.path().join(PORTABLE_MARKER), "").unwrap();
        assert_eq!(portable_next_to(&app), Some(d.path().join("data")));
        assert_eq!(portable_next_to(&cli), Some(d.path().join("data")));
        // Only the folder of the command line tool looks one level up.
        assert_eq!(portable_next_to(&d.path().join("other/pumice.exe")), None);
    }
}
