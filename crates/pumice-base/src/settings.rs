//! Launcher settings: one JSON file, defaults for everything, merge-patch updates.

use crate::error::Result;
use crate::fsx;
use parking_lot::RwLock;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What the launcher window does once the game is up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OnLaunch {
    /// Leave the window as it is.
    Keep,
    Minimize,
    /// Destroy the webview and free its memory. Only the small native process stays, to record
    /// play time and catch crashes. The window comes back when the game ends.
    #[default]
    Hibernate,
    /// Exit completely. No play time and no crash help for that run.
    Quit,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum MemoryChoice {
    /// Sized from the RAM of the machine, the mod count and past sessions.
    #[default]
    Auto,
    Fixed {
        min_mb: u32,
        max_mb: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct GameDefaults {
    pub memory: MemoryChoice,
    /// Id of a JVM preset. `auto` picks one from the hardware and the game version.
    pub jvm_preset: String,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Record frame rate and memory with the JVM's own flight recorder.
    pub record_performance: bool,
    /// Snapshot the instance before every change to its content.
    pub auto_snapshots: bool,
    /// Raise the game's process priority a little.
    pub high_priority: bool,
    /// Shell command run before the game starts.
    pub pre_launch: String,
    /// Program that wraps the Java command, for example `gamemoderun`.
    pub wrapper: String,
    pub post_exit: String,
}

impl Default for GameDefaults {
    fn default() -> Self {
        Self {
            memory: MemoryChoice::Auto,
            jvm_preset: "auto".into(),
            jvm_args: vec![],
            game_args: vec![],
            width: 1280,
            height: 720,
            fullscreen: false,
            record_performance: false,
            auto_snapshots: true,
            high_priority: false,
            pre_launch: String::new(),
            wrapper: String::new(),
            post_exit: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Network {
    /// Parallel downloads. 0 picks a value from the CPU count.
    pub concurrency: u32,
    /// Bytes per second, 0 for unlimited.
    pub limit_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Dirs {
    /// Keep instances outside the data folder, for example on another drive.
    pub instances: Option<PathBuf>,
    /// Extra folders scanned for Java installations.
    pub java: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// BCP 47 tag, or empty to follow the system.
    pub language: String,
    pub onboarded: bool,
    /// The user confirmed that they own Minecraft: Java Edition.
    pub owns_game: bool,
    pub on_launch: OnLaunch,
    /// Keep running in the tray when the window is closed.
    pub close_to_tray: bool,
    pub check_updates: bool,
    pub game: GameDefaults,
    pub network: Network,
    pub dirs: Dirs,
    /// Owned by the UI: theme, accent, density, layout, filters. The core stores it untouched.
    pub ui: Map<String, Value>,
    /// Free-form storage for feature crates, keyed by crate.
    pub modules: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(),
            onboarded: false,
            owns_game: false,
            on_launch: OnLaunch::default(),
            close_to_tray: false,
            check_updates: true,
            game: Default::default(),
            network: Default::default(),
            dirs: Default::default(),
            ui: Map::new(),
            modules: Map::new(),
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: RwLock<Arc<Settings>>,
}

impl SettingsStore {
    /// A broken file is set aside, not deleted, and defaults take over.
    pub fn load(path: PathBuf) -> Self {
        let current = match fsx::read_json_opt::<Settings>(&path) {
            Ok(v) => v.unwrap_or_default(),
            Err(e) => {
                tracing::error!("settings are unreadable, starting from defaults: {e}");
                let _ = std::fs::rename(&path, path.with_extension("json.broken"));
                Settings::default()
            }
        };
        Self { path, current: RwLock::new(Arc::new(current)) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get(&self) -> Arc<Settings> {
        self.current.read().clone()
    }

    /// Read the file again, for when another process changed it. Says whether anything is new.
    pub fn reload(&self) -> bool {
        let mut guard = self.current.write();
        let next = self.newest(&guard);
        let new = next != **guard;
        *guard = Arc::new(next);
        new
    }

    /// The window and the command line may be open at the same time, so changes start from the file.
    fn newest(&self, known: &Settings) -> Settings {
        fsx::read_json_opt(&self.path).ok().flatten().unwrap_or_else(|| known.clone())
    }

    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> Result<Arc<Settings>> {
        let mut guard = self.current.write();
        let mut next = self.newest(&guard);
        f(&mut next);
        fsx::write_json(&self.path, &next)?;
        *guard = Arc::new(next);
        Ok(guard.clone())
    }

    /// RFC 7396 merge patch: send only what changes, `null` resets a value to its default.
    pub fn patch(&self, patch: &Value) -> Result<Arc<Settings>> {
        let mut guard = self.current.write();
        let mut doc = serde_json::to_value(self.newest(&guard))?;
        merge_patch(&mut doc, patch);
        let next: Settings = serde_json::from_value(doc)?;
        fsx::write_json(&self.path, &next)?;
        *guard = Arc::new(next);
        Ok(guard.clone())
    }

    /// Typed access to `modules.<name>`.
    pub fn module<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> T {
        self.get().modules.get(name).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
    }

    pub fn set_module<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let v = serde_json::to_value(value)?;
        self.update(|s| {
            s.modules.insert(name.to_string(), v);
        })?;
        Ok(())
    }
}

pub fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(patch) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    let Value::Object(map) = target else { return };
    for (k, v) in patch {
        if v.is_null() {
            map.remove(k);
        } else {
            merge_patch(map.entry(k.clone()).or_insert(Value::Null), v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn patch_persists_and_resets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = SettingsStore::load(path.clone());
        s.patch(&json!({"game": {"width": 1920}, "ui": {"theme": "basalt"}})).unwrap();
        let again = SettingsStore::load(path.clone()).get();
        assert_eq!(again.game.width, 1920);
        assert_eq!(again.game.height, 720);
        assert_eq!(again.ui["theme"], "basalt");
        s.patch(&json!({"game": {"width": null}})).unwrap();
        assert_eq!(s.get().game.width, 1280);
        assert!(s.patch(&json!({"game": {"width": "wide"}})).is_err());
        assert_eq!(s.get().game.width, 1280);

        std::fs::write(&path, "{ broken").unwrap();
        assert_eq!(*SettingsStore::load(path.clone()).get(), Settings::default());
        assert!(path.with_extension("json.broken").exists());
    }
}
