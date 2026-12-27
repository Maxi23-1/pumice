//! What is installed in an instance and where each file came from (`content.json`).
//!
//! The file is a lock file: with it, an instance can be rebuilt byte for byte.

use crate::app::App;
use crate::error::Result;
use crate::events::Event;
use crate::fsx;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Mod,
    Modpack,
    Resourcepack,
    Shaderpack,
    Datapack,
    /// A world to download, also called a map.
    World,
    /// Server plugin (Paper, Spigot, Velocity).
    Plugin,
}

impl ContentKind {
    /// Folder inside the game directory, when the kind has one.
    pub fn folder(self) -> Option<&'static str> {
        match self {
            ContentKind::Mod => Some("mods"),
            ContentKind::Resourcepack => Some("resourcepacks"),
            ContentKind::Shaderpack => Some("shaderpacks"),
            ContentKind::World => Some("saves"),
            ContentKind::Plugin => Some("plugins"),
            // Data packs live inside a world, or in this shared folder until they are added to one.
            ContentKind::Datapack => Some("datapacks"),
            ContentKind::Modpack => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Both,
    Client,
    Server,
}

/// Where a file was downloaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    /// `modrinth`, `curseforge`, `hangar`, or the id of a source added by a plugin.
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// Direct download, when the provider allows storing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContentEntry {
    /// Forward-slash path relative to the game folder, without the `.disabled` suffix.
    pub path: String,
    pub kind: ContentKind,
    pub enabled: bool,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub size: u64,
    pub sha1: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha512: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// Loader ids such as `sodium`, read from the file itself.
    #[serde(default)]
    pub mod_ids: Vec<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub side: Side,
    /// Never touched by bulk updates.
    #[serde(default)]
    pub pinned: bool,
    /// Installed only because something else needs it.
    #[serde(default)]
    pub dependency: bool,
    /// Managed by the modpack the instance came from.
    #[serde(default)]
    pub from_pack: bool,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ContentLock {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<ContentEntry>,
}

fn one() -> u32 {
    1
}

impl ContentLock {
    pub fn path(app: &App, instance: &str) -> PathBuf {
        app.paths.instance(instance).join("content.json")
    }

    pub fn load(app: &App, instance: &str) -> Result<Self> {
        Ok(fsx::read_json_opt(&Self::path(app, instance))?.unwrap_or(Self { version: 1, entries: vec![] }))
    }

    /// Sorted by path so that two identical instances produce identical files.
    pub fn save(&mut self, app: &App, instance: &str) -> Result<()> {
        self.version = 1;
        self.entries.sort_by(|a, b| a.path.cmp(&b.path));
        fsx::write_json(&Self::path(app, instance), self)?;
        app.events.emit(Event::ContentChanged { instance: instance.to_string() });
        Ok(())
    }

    pub fn upsert(&mut self, entry: ContentEntry) {
        match self.entries.iter_mut().find(|e| e.path == entry.path) {
            Some(e) => *e = entry,
            None => self.entries.push(entry),
        }
    }

    pub fn get(&self, path: &str) -> Option<&ContentEntry> {
        self.entries.iter().find(|e| e.path == path)
    }

    pub fn by_project(&self, provider: &str, project_id: &str) -> Option<&ContentEntry> {
        self.entries
            .iter()
            .find(|e| e.origin.as_ref().is_some_and(|o| o.provider == provider && o.project_id == project_id))
    }
}

/// Suffix the launcher, and most others, add to switch a file off.
pub const DISABLED: &str = ".disabled";
