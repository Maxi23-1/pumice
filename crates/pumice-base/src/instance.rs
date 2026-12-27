//! The instance model and its on-disk store.
//!
//! Layout: `instances/<id>/instance.json` (configuration), `instances/<id>/content.json`
//! (what is installed and where it came from) and `instances/<id>/minecraft/` (the game folder).

use crate::error::{Error, Result, ResultExt};
use crate::events::{Event, EventBus};
use crate::paths::Paths;
use crate::settings::MemoryChoice;
use crate::{fsx, now_ms};
use parking_lot::RwLock;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GameKind {
    /// Minecraft: Java Edition.
    #[default]
    Java,
    /// Horizon, the unofficial community rewrite in Rust. People see it as Rust Edition. No Java mods.
    Horizon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoaderKind {
    Fabric,
    Quilt,
    Forge,
    Neoforge,
    /// OptiFine on its own, from a file supplied by the user.
    Optifine,
}

impl LoaderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            LoaderKind::Fabric => "fabric",
            LoaderKind::Quilt => "quilt",
            LoaderKind::Forge => "forge",
            LoaderKind::Neoforge => "neoforge",
            LoaderKind::Optifine => "optifine",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "fabric" | "fabric-loader" => LoaderKind::Fabric,
            "quilt" | "quilt-loader" => LoaderKind::Quilt,
            "forge" => LoaderKind::Forge,
            "neoforge" | "neo_forge" => LoaderKind::Neoforge,
            "optifine" => LoaderKind::Optifine,
            _ => return None,
        })
    }
    /// Loaders whose mods also run on this one.
    pub fn compatible_mod_loaders(self) -> &'static [&'static str] {
        match self {
            LoaderKind::Fabric => &["fabric"],
            LoaderKind::Quilt => &["quilt", "fabric"],
            LoaderKind::Forge => &["forge"],
            LoaderKind::Neoforge => &["neoforge"],
            LoaderKind::Optifine => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Loader {
    pub kind: LoaderKind,
    /// Exact loader version. Empty while an install has not resolved it yet.
    #[serde(default)]
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum JavaChoice {
    /// The version the game asks for, downloaded when missing.
    #[default]
    Auto,
    /// A specific executable.
    Path { path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InstallState {
    #[default]
    NotInstalled,
    Installing,
    Ready,
    /// The last install failed or was interrupted. Launching repairs it.
    Broken,
}

/// The modpack an instance was created from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackLink {
    /// `modrinth`, `curseforge`, `pumice`, `file`, `url` or a plugin's provider id.
    pub provider: String,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    /// For followed instances: the manifest URL checked for updates.
    pub follow_url: Option<String>,
}

/// Per-instance overrides. `None` means "use the launcher default".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Overrides {
    pub memory: Option<MemoryChoice>,
    pub jvm_preset: Option<String>,
    pub jvm_args: Option<Vec<String>>,
    pub game_args: Option<Vec<String>>,
    pub env: Map<String, Value>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fullscreen: Option<bool>,
    pub record_performance: Option<bool>,
    pub high_priority: Option<bool>,
    pub pre_launch: Option<String>,
    pub wrapper: Option<String>,
    pub post_exit: Option<String>,
    /// Account id used for this instance instead of the active one.
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    /// `file:<name>` for an image inside the instance folder, `block:<name>` for a built-in
    /// drawing, or an https URL that is cached on first use.
    pub icon: Option<String>,
    /// Accent colour of this instance as `#rrggbb`.
    pub color: Option<String>,
    /// `file:<name>` inside the instance folder, or `art:<name>` for one of the landscapes of the
    /// interface. Without one, the interface picks a landscape that suits the icon.
    pub banner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    /// Folder name. Never changes after creation.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub game: GameKind,
    pub mc_version: String,
    #[serde(default)]
    pub loader: Option<Loader>,
    #[serde(default)]
    pub state: InstallState,
    #[serde(default)]
    pub java: JavaChoice,
    #[serde(default)]
    pub overrides: Overrides,
    #[serde(default)]
    pub look: Look,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Markdown.
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub pack: Option<PackLink>,
    pub created_at: i64,
    #[serde(default)]
    pub last_played: Option<i64>,
    #[serde(default)]
    pub play_time_secs: u64,
    #[serde(default)]
    pub launches: u32,
    /// Where it was imported from, when it was.
    #[serde(default)]
    pub imported_from: Option<String>,
    /// Data of other crates and plugins, keyed by owner.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub ext: Map<String, Value>,
}

impl Instance {
    pub fn new(id: String, name: String, mc_version: String, loader: Option<Loader>) -> Self {
        Self {
            id,
            name,
            game: GameKind::Java,
            mc_version,
            loader,
            state: InstallState::NotInstalled,
            java: JavaChoice::Auto,
            overrides: Overrides::default(),
            look: Look::default(),
            group: None,
            tags: vec![],
            notes: String::new(),
            pinned: false,
            pack: None,
            created_at: now_ms(),
            last_played: None,
            play_time_secs: 0,
            launches: 0,
            imported_from: None,
            ext: Map::new(),
        }
    }
}

/// Instances held in memory, loaded on first use, written through on every change.
pub struct InstanceStore {
    paths: Arc<Paths>,
    events: EventBus,
    cache: RwLock<Option<HashMap<String, Arc<Instance>>>>,
}

impl InstanceStore {
    pub fn new(paths: Arc<Paths>, events: EventBus) -> Self {
        Self { paths, events, cache: RwLock::new(None) }
    }

    fn loaded<T>(&self, f: impl FnOnce(&HashMap<String, Arc<Instance>>) -> T) -> T {
        if let Some(map) = self.cache.read().as_ref() {
            return f(map);
        }
        let mut guard = self.cache.write();
        f(guard.get_or_insert_with(|| self.scan()))
    }

    fn scan(&self) -> HashMap<String, Arc<Instance>> {
        let mut map = HashMap::new();
        let Ok(dir) = std::fs::read_dir(self.paths.instances()) else { return map };
        for entry in dir.flatten() {
            let file = entry.path().join("instance.json");
            if !file.is_file() {
                continue;
            }
            match fsx::read_json::<Instance>(&file) {
                Ok(mut inst) => {
                    // The folder is the source of truth: it may have been copied or renamed by hand.
                    inst.id = entry.file_name().to_string_lossy().into_owned();
                    if inst.state == InstallState::Installing {
                        inst.state = InstallState::Broken;
                    }
                    map.insert(inst.id.clone(), Arc::new(inst));
                }
                Err(e) => tracing::error!("skipping instance: {e}"),
            }
        }
        map
    }

    /// Look at the folder again. The command line and the window are two processes, and people edit
    /// files by hand. Says which instances are different, and nothing when none is.
    pub fn reload(&self) {
        let ids: Vec<String> = {
            let mut cache = self.cache.write();
            let old = cache.take().unwrap_or_default();
            let mut fresh = self.scan();
            for (id, i) in &mut fresh {
                // `scan` takes an unfinished installation for a broken one. This one is still going.
                if old.get(id).is_some_and(|o| o.state == InstallState::Installing) && i.state == InstallState::Broken {
                    Arc::make_mut(i).state = InstallState::Installing;
                }
            }
            let changed = fresh.iter().filter(|(id, i)| old.get(*id) != Some(*i)).map(|(id, _)| id.clone());
            let ids = changed.chain(old.keys().filter(|id| !fresh.contains_key(*id)).cloned()).collect();
            *cache = Some(fresh);
            ids
        };
        if !ids.is_empty() {
            self.events.emit(Event::InstancesChanged { ids });
        }
    }

    pub fn list(&self) -> Vec<Arc<Instance>> {
        let mut v: Vec<_> = self.loaded(|m| m.values().cloned().collect());
        v.sort_by(|a, b| b.last_played.unwrap_or(b.created_at).cmp(&a.last_played.unwrap_or(a.created_at)).then(a.name.cmp(&b.name)));
        v
    }

    pub fn get(&self, id: &str) -> Result<Arc<Instance>> {
        self.loaded(|m| m.get(id).cloned())
            .ok_or_else(|| Error::not_found(format!("There is no instance called \"{id}\"")).key("error.instance.notFound"))
    }

    /// Accept an id, or an exact name (case-insensitive). Used by the CLI.
    pub fn find(&self, id_or_name: &str) -> Result<Arc<Instance>> {
        if let Ok(i) = self.get(id_or_name) {
            return Ok(i);
        }
        let hits: Vec<_> = self.loaded(|m| m.values().filter(|i| i.name.eq_ignore_ascii_case(id_or_name)).cloned().collect());
        match hits.as_slice() {
            [one] => Ok(one.clone()),
            [] => self.get(id_or_name),
            _ => Err(Error::conflict(format!("Several instances are called \"{id_or_name}\"")).hint("Use the id.")),
        }
    }

    /// A free id derived from a name. Also skips folders that exist but are not instances.
    pub fn free_id(&self, name: &str) -> String {
        let base = fsx::slug(name);
        let taken = |id: &str| self.loaded(|m| m.contains_key(id)) || self.paths.instance(id).exists();
        if !taken(&base) {
            return base;
        }
        (2..).map(|n| format!("{base}-{n}")).find(|id| !taken(id)).expect("infinite range")
    }

    /// Create the folder and the configuration file. Does not install the game.
    pub fn create(&self, mut inst: Instance) -> Result<Arc<Instance>> {
        if inst.name.trim().is_empty() {
            return Err(Error::invalid("The instance needs a name"));
        }
        if inst.id.is_empty() {
            inst.id = self.free_id(&inst.name);
        }
        let dir = self.paths.instance(&inst.id);
        if dir.join("instance.json").exists() {
            return Err(Error::conflict(format!("An instance with the id \"{}\" already exists", inst.id)));
        }
        std::fs::create_dir_all(self.paths.game_dir(&inst.id))?;
        fsx::write_json(&dir.join("instance.json"), &inst)?;
        let arc = Arc::new(inst);
        self.loaded(|_| ());
        if let Some(m) = self.cache.write().as_mut() {
            m.insert(arc.id.clone(), arc.clone());
        }
        self.events.emit(Event::InstancesChanged { ids: vec![arc.id.clone()] });
        Ok(arc)
    }

    /// Read, modify, write. The closure sees the latest version.
    pub fn update(&self, id: &str, f: impl FnOnce(&mut Instance)) -> Result<Arc<Instance>> {
        self.try_update(id, |i| {
            f(i);
            Ok(())
        })
    }

    pub fn try_update(&self, id: &str, f: impl FnOnce(&mut Instance) -> Result<()>) -> Result<Arc<Instance>> {
        self.loaded(|_| ());
        let arc = {
            let mut guard = self.cache.write();
            let map = guard.as_mut().ctx("Instances are not loaded")?;
            let current = map.get(id).ok_or_else(|| Error::not_found(format!("There is no instance called \"{id}\"")))?;
            // Another process may have written since, so start from the file.
            let mut next =
                fsx::read_json::<Instance>(&self.paths.instance(id).join("instance.json")).unwrap_or_else(|_| (**current).clone());
            if next.state == InstallState::Installing {
                next.state = current.state;
            }
            f(&mut next)?;
            next.id = id.to_string();
            if next == **current {
                return Ok(current.clone());
            }
            fsx::write_json(&self.paths.instance(id).join("instance.json"), &next)?;
            let arc = Arc::new(next);
            map.insert(id.to_string(), arc.clone());
            arc
        };
        self.events.emit(Event::InstancesChanged { ids: vec![id.to_string()] });
        Ok(arc)
    }

    /// Move the whole folder to the system trash, or delete it for good when `permanent`.
    pub fn delete(&self, id: &str, permanent: bool) -> Result<()> {
        self.get(id)?;
        fsx::dispose(&self.paths.instance(id), permanent)?;
        if let Some(m) = self.cache.write().as_mut() {
            m.remove(id);
        }
        self.events.emit(Event::InstancesChanged { ids: vec![id.to_string()] });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_update_reload() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Arc::new(Paths::at(dir.path()));
        let store = InstanceStore::new(paths.clone(), EventBus::default());
        let a = store.create(Instance::new(String::new(), "My Pack".into(), "1.21.1".into(), None)).unwrap();
        let b = store.create(Instance::new(String::new(), "My Pack".into(), "1.21.1".into(), None)).unwrap();
        assert_eq!((a.id.as_str(), b.id.as_str()), ("my-pack", "my-pack-2"));
        store.update("my-pack", |i| i.notes = "hi".into()).unwrap();
        assert!(store.find("MY PACK").is_err(), "ambiguous names are refused");

        // A second process, such as the command line next to the window.
        let bus = EventBus::default();
        let other = InstanceStore::new(paths.clone(), bus.clone());
        other.list();
        store.update("my-pack-2", |i| i.group = Some("G".into())).unwrap();
        other.update("my-pack-2", |i| i.notes = "both survive".into()).unwrap();
        let mut events = bus.subscribe();
        other.reload();
        assert!(events.try_recv().is_err(), "nothing is new");
        store.reload();
        let both = store.get("my-pack-2").unwrap();
        assert_eq!((both.group.as_deref(), both.notes.as_str()), (Some("G"), "both survive"));

        let fresh = InstanceStore::new(paths, EventBus::default());
        assert_eq!(fresh.get("my-pack").unwrap().notes, "hi");
        assert_eq!(fresh.list().len(), 2);

        fsx::TRASH_REFUSES.lock().push(dir.path().to_path_buf());
        assert_eq!(fresh.delete("my-pack", false).unwrap_err().code, crate::ErrorCode::TrashUnavailable);
        assert!(fresh.get("my-pack").is_ok() && dir.path().join("instances/my-pack/instance.json").exists());
        fresh.delete("my-pack", true).unwrap();
        assert!(fresh.get("my-pack").is_err() && !dir.path().join("instances/my-pack").exists());
    }

    #[test]
    fn old_files_still_load() {
        let i: Instance = serde_json::from_str(r#"{"id":"a","name":"A","mcVersion":"1.8.9","createdAt":1,"future":true}"#).unwrap();
        assert_eq!(i.java, JavaChoice::Auto);
        assert_eq!(i.overrides, Overrides::default());
    }
}
