//! The files of the game that a draft is based on.

use super::draft::{self, Draft};
use pumice_base::prelude::*;
use pumice_game::icons::{self, Archive, Files, Jar};
use pumice_game::meta::Manifest;
use std::collections::HashMap;

/// The list of versions, which decides which jar is the newest. Not needed when offline.
pub async fn order(ctx: &Ctx) -> Option<Arc<Manifest>> {
    pumice_game::meta::manifest(ctx).await.ok()
}

pub struct Vanilla {
    pub jar: Jar,
    /// It is exactly the version of the draft.
    pub exact: bool,
    pub files: Arc<Archive>,
}

pub fn open(ctx: &Ctx, version: &str, order: Option<&Manifest>) -> Result<Vanilla> {
    let (jar, exact) = icons::jar_for(ctx, version, order).ok_or_else(|| {
        Error::not_found("There are no game files on this computer").hint("Download the pictures of this version to see and edit them.")
    })?;
    let files = icons::jars::open(ctx, &jar.path)?;
    Ok(Vanilla { jar, exact, files })
}

/// The draft on top of the game.
pub struct Layers {
    pub folder: PathBuf,
    pub vanilla: Option<Vanilla>,
}

impl Layers {
    pub fn of(ctx: &Ctx, d: &Draft, order: Option<&Manifest>) -> Result<Self> {
        Ok(Self { folder: draft::files(ctx, &d.id)?, vanilla: open(ctx, &d.mc_version, order).ok() })
    }
    pub fn own(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(fsx::safe_join(&self.folder, path).ok()?).ok()
    }
    pub fn was(&self, path: &str) -> Option<Vec<u8>> {
        self.vanilla.as_ref()?.files.read(path)
    }
}

impl Files for Layers {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.own(path).or_else(|| self.was(path))
    }
}

/// Sounds and languages are not in the jar, but in a store that lists them by name.
pub struct Objects {
    folder: PathBuf,
    names: HashMap<String, String>,
}

impl Objects {
    /// `None` when only the jar is here.
    pub fn of(jar: &Jar) -> Option<Self> {
        let dir = jar.path.parent()?;
        let about: Value = fsx::read_json(&jar.path.with_extension("json")).ok()?;
        let id = about.pointer("/assetIndex/id")?.as_str()?;
        let assets = dir.parent()?.parent()?.join("assets");
        let index: Value = fsx::read_json(&fsx::safe_join(&assets.join("indexes"), &format!("{id}.json")).ok()?).ok()?;
        let names = index.get("objects")?.as_object()?;
        let names = names.iter().filter_map(|(k, v)| Some((k.clone(), v.get("hash")?.as_str()?.to_string()))).collect();
        Some(Self { folder: assets.join("objects"), names })
    }
    /// Names such as `minecraft/sounds/dig/stone1.ogg`.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.keys().map(String::as_str)
    }
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let hash = self.names.get(name).filter(|h| h.len() > 2 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        std::fs::read(self.folder.join(&hash[..2]).join(hash)).ok()
    }
}
