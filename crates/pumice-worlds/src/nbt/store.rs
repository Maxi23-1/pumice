//! Finding NBT inside an instance, and changing it with an automatic backup.
//!
//! Backups live in `backups/<instance>/.nbt/<hash of the file>/<time>.bak` with a small JSON file
//! next to each one.

use super::NbtFile;
use crate::region::Region;
use crate::worlds::{ChunkPart, World};
use crate::{running, worlds};
use pumice_base::prelude::*;
use sha1::{Digest, Sha1};

/// Backups kept per file.
const KEEP: usize = 20;

/// What to open. Give `path`, or `world` alone (its level.dat), or `world` with `player` or `chunk`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct NbtTarget {
    pub instance: String,
    /// File relative to the game folder, for example `saves/My World/level.dat` or `servers.dat`.
    pub path: Option<String>,
    /// World folder name.
    pub world: Option<String>,
    /// Player UUID (or name, for worlds older than 1.7.6).
    pub player: Option<String>,
    /// Chunk coordinates (block coordinates divided by 16), as `[x, z]`.
    pub chunk: Option<[i32; 2]>,
    /// Dimension of the chunk. Defaults to `minecraft:overworld`.
    pub dimension: Option<String>,
    /// Which data of the chunk. Defaults to its blocks.
    pub part: Option<ChunkPart>,
}

/// A resolved target.
pub struct Located {
    pub instance: String,
    /// Stable description: the relative path, plus `#x,z` for a chunk.
    pub key: String,
    pub file: PathBuf,
    pub chunk: Option<(i32, i32)>,
    pub world: Option<World>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NbtBackup {
    pub id: String,
    /// File (and chunk) the backup belongs to.
    pub target: String,
    pub created_at: i64,
    /// What the change was.
    pub label: String,
    /// SHA-1 of the data right after the change, to notice later changes made by the game.
    pub after: String,
}

impl Located {
    pub fn find(ctx: &App, t: &NbtTarget) -> Result<Self> {
        let instance = ctx.instances.find(&t.instance)?.id.clone();
        let game = ctx.paths.game_dir(&instance);
        if let Some(rel) = &t.path {
            let file = fsx::safe_join(&game, rel)?;
            let key = fsx::rel_str(&game, &file).ctx("Unsafe path")?;
            // Without regard to case: Windows and macOS open `Saves/x` too, and it needs the same lock.
            let world = match key.splitn(3, '/').collect::<Vec<_>>()[..] {
                [saves, folder, _] if saves.eq_ignore_ascii_case("saves") => Some(World::find(ctx, &instance, folder)?),
                _ => None,
            };
            return Ok(Self { instance, key, file, chunk: None, world });
        }
        let Some(folder) = &t.world else {
            return Err(Error::invalid("Say what to open: a path or a world"));
        };
        let world = World::find(ctx, &instance, folder)?;
        let file = match (&t.player, t.chunk) {
            (Some(p), _) => world.player_file(p)?,
            (None, Some([x, z])) => {
                let dim = t.dimension.as_deref().unwrap_or(worlds::OVERWORLD);
                Region::path_for(&world.dimension(dim)?.dir.join(t.part.unwrap_or_default().folder()), x, z)
            }
            _ => world.level_file(),
        };
        let chunk = if t.player.is_none() { t.chunk.map(|[x, z]| (x, z)) } else { None };
        Ok(Self::in_world(world, file, chunk))
    }

    pub fn in_world(world: World, file: PathBuf, chunk: Option<(i32, i32)>) -> Self {
        let rel = fsx::rel_str(&world.dir, &file).unwrap_or_default();
        let suffix = chunk.map(|(x, z)| format!("#{x},{z}")).unwrap_or_default();
        Self {
            instance: world.instance.clone(),
            key: format!("saves/{}/{rel}{suffix}", world.folder),
            file,
            chunk,
            world: Some(world),
        }
    }

    /// Bytes of the file, or uncompressed NBT of the chunk.
    pub fn read(&self) -> Result<Vec<u8>> {
        match self.chunk {
            None => std::fs::read(&self.file).map_err(|e| {
                Error::from(e).context(format!("Reading {}", self.key))
            }),
            Some((x, z)) => Region::open(&self.file)?.read(x, z)?.ok_or_else(|| {
                Error::not_found(format!("Chunk {x}, {z} has not been generated"))
            }),
        }
    }

    fn parse(&self, bytes: &[u8]) -> Result<NbtFile> {
        if self.chunk.is_some() { NbtFile::parse_raw(bytes) } else { NbtFile::parse(bytes) }
            .with_ctx(|| format!("Reading {}", self.key))
    }

    pub fn load(&self) -> Result<NbtFile> {
        self.parse(&self.read()?)
    }

    fn write(&self, bytes: &[u8]) -> Result<()> {
        match self.chunk {
            Some(pos) => Region::open(&self.file)?.write([(pos, Some(bytes.to_vec()))].into()).map(drop),
            // Keep a link that shares the file between launchers a link.
            None => fsx::write_atomic(&std::fs::canonicalize(&self.file).unwrap_or(self.file.clone()), bytes),
        }
    }

    /// Hold this while writing.
    fn guard(&self, ctx: &App) -> Result<Option<worlds::WorldLock>> {
        match &self.world {
            Some(w) => w.lock(ctx).map(Some),
            None => running::ensure_stopped(ctx, &self.instance, &self.key).map(|()| None),
        }
    }

    fn dir(&self, ctx: &App) -> PathBuf {
        let hash = sha1(self.key.as_bytes());
        ctx.paths.backups().join(&self.instance).join(".nbt").join(&hash[..16])
    }

    /// Newest first.
    pub fn backups(&self, ctx: &App) -> Vec<NbtBackup> {
        let mut v: Vec<NbtBackup> = std::fs::read_dir(self.dir(ctx))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json") && p.with_extension("bak").is_file())
            .filter_map(|p| fsx::read_json(&p).ok())
            .collect();
        v.sort_by(|a, b| b.id.cmp(&a.id));
        v
    }

    pub fn backup(&self, ctx: &App, id: Option<&str>) -> Result<NbtBackup> {
        self.backups(ctx)
            .into_iter()
            .find(|b| id.is_none_or(|id| b.id == id))
            .ok_or_else(|| Error::not_found(format!("There is no backup of {}", self.key)))
    }

    pub fn read_backup(&self, ctx: &App, b: &NbtBackup) -> Result<NbtFile> {
        self.parse(&std::fs::read(fsx::safe_join(&self.dir(ctx), &format!("{}.bak", b.id))?)?)
    }

    /// Apply `f`, back up the old version, write the new one. Returns the backup, or `None` when
    /// nothing changed and nothing was written.
    pub fn edit(
        &self,
        ctx: &App,
        label: &str,
        f: impl FnOnce(&mut NbtFile) -> Result<()>,
    ) -> Result<Option<NbtBackup>> {
        let _guard = self.guard(ctx)?;
        let old = self.read()?;
        let mut doc = self.parse(&old)?;
        let before = doc.to_raw()?;
        f(&mut doc)?;
        if doc.to_raw()? == before {
            return Ok(None);
        }
        let new = doc.to_bytes()?;

        let dir = self.dir(ctx);
        let existing = self.backups(ctx);
        // Ids sort by time, also when two edits share a millisecond.
        let mut at = now_ms();
        if let Some(last) = existing.first().and_then(|b| b.id.parse::<i64>().ok()) {
            at = at.max(last + 1);
        }
        let backup = NbtBackup {
            id: at.to_string(),
            target: self.key.clone(),
            created_at: at,
            label: label.to_string(),
            after: sha1(&new),
        };
        fsx::write_atomic(&dir.join(format!("{at}.bak")), &old)?;
        fsx::write_json(&dir.join(format!("{at}.json")), &backup)?;
        if self.file.ends_with("level.dat") {
            // The game keeps the previous version here too, and falls back to it.
            fsx::write_atomic(&self.file.with_file_name("level.dat_old"), &old)?;
        }
        self.write(&new)?;
        for b in existing.iter().skip(KEEP - 1) {
            self.forget(ctx, b)?;
        }
        Ok(Some(backup))
    }

    /// Put the newest backup back and consume it, so that repeated calls step further back.
    pub fn undo(&self, ctx: &App, force: bool) -> Result<NbtBackup> {
        let _guard = self.guard(ctx)?;
        let b = self.backup(ctx, None)?;
        let current = self.read().unwrap_or_default();
        if !force && sha1(&current) != b.after {
            return Err(Error::conflict(format!("{} changed after that edit, probably because the game saved it", self.key))
                .key("error.nbt.changedSince")
                .hint("Undoing now would also lose those later changes. Force it if that is fine."));
        }
        let old = std::fs::read(fsx::safe_join(&self.dir(ctx), &format!("{}.bak", b.id))?)?;
        self.write(&old)?;
        self.forget(ctx, &b)?;
        Ok(b)
    }

    fn forget(&self, ctx: &App, b: &NbtBackup) -> Result<()> {
        for ext in ["bak", "json"] {
            fsx::remove_all(&fsx::safe_join(&self.dir(ctx), &format!("{}.{ext}", b.id))?)?;
        }
        Ok(())
    }
}

pub(crate) fn sha1(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}
