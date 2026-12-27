//! Worlds of an instance.
//!
//! Two folder layouts exist. Up to 1.21.11 the overworld lives at the root of the world folder,
//! the others in `DIM-1` and `DIM1`, and level.dat holds nearly everything. Since 26.1 every
//! dimension is under `dimensions/<namespace>/<name>`, player files are under `players/`, and
//! game rules, clocks, weather and generator settings moved to `data/minecraft/*.dat`.

mod api;
pub mod backup;
pub mod chunks;
pub mod datapacks;
pub mod health;
pub mod impact;
pub mod level;
mod lock;
pub mod manage;

pub use api::register;
pub use backup::{BackupReason, WorldBackup, WorldSettings};
pub use level::{WorldDetails, WorldInfo, details, list};
pub use lock::{WorldLock, in_use};

use pumice_base::prelude::*;

pub const OVERWORLD: &str = "minecraft:overworld";
pub const NETHER: &str = "minecraft:the_nether";
pub const END: &str = "minecraft:the_end";

/// Prefix of half-finished copies and imports. Never listed.
pub(crate) const STAGING: &str = ".pumice-";

/// Which region files of a dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChunkPart {
    /// Blocks. Before 1.17 also entities.
    #[default]
    Region,
    Entities,
    /// Points of interest: beds, job sites, portals.
    Poi,
}

impl ChunkPart {
    pub const ALL: [Self; 3] = [Self::Region, Self::Entities, Self::Poi];
    pub fn folder(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Entities => "entities",
            Self::Poi => "poi",
        }
    }
}

/// A world folder of an instance.
#[derive(Debug, Clone)]
pub struct World {
    pub instance: String,
    pub folder: String,
    pub dir: PathBuf,
}

/// A dimension folder: the parent of `region`, `entities` and `poi`.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub id: String,
    pub dir: PathBuf,
}

pub fn saves_dir(ctx: &App, instance: &str) -> PathBuf {
    ctx.paths.game_dir(instance).join("saves")
}

impl World {
    /// `instance` must be a resolved id.
    pub fn find(ctx: &App, instance: &str, folder: &str) -> Result<Self> {
        let w = Self::at(ctx, instance, folder)?;
        if !w.dir.is_dir() {
            return Err(Error::not_found(format!("There is no world folder called \"{folder}\"")).key("error.worlds.notFound"));
        }
        Ok(w)
    }

    /// Like `find`, for a folder that may not exist.
    pub fn at(ctx: &App, instance: &str, folder: &str) -> Result<Self> {
        if folder.contains(['/', '\\']) {
            return Err(Error::invalid(format!("\"{folder}\" is not a world folder name")));
        }
        let dir = fsx::safe_join(&saves_dir(ctx, instance), folder)?;
        Ok(Self { instance: instance.to_string(), folder: folder.to_string(), dir })
    }

    pub fn level_file(&self) -> PathBuf {
        self.dir.join("level.dat")
    }

    /// Saved with the 26.1 layout?
    pub fn is_new_layout(&self) -> bool {
        self.dir.join("data/minecraft/world_gen_settings.dat").is_file() || self.dir.join("dimensions/minecraft/overworld").is_dir()
    }

    /// File of a player by UUID, in whichever place this world keeps it.
    pub fn player_file(&self, player: &str) -> Result<PathBuf> {
        let name = format!("{player}.dat");
        if player.contains(['/', '\\']) {
            return Err(Error::invalid(format!("\"{player}\" is not a player id")));
        }
        for dir in ["players/data", "playerdata", "players"] {
            let p = fsx::safe_join(&self.dir.join(dir), &name)?;
            if p.is_file() {
                return Ok(p);
            }
        }
        Err(Error::not_found(format!("This world has no data for the player {player}")))
    }

    /// Player files with their ids.
    pub fn player_files(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = vec![];
        for dir in ["players/data", "playerdata", "players"] {
            for e in std::fs::read_dir(self.dir.join(dir)).into_iter().flatten().flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if let Some(id) = name.strip_suffix(".dat")
                    && !out.iter().any(|(k, _)| k == id)
                {
                    out.push((id.to_string(), e.path()));
                }
            }
        }
        out.sort();
        out
    }

    /// Dimensions that have saved chunks, overworld first.
    pub fn dimensions(&self) -> Vec<Dimension> {
        let mut out: Vec<Dimension> = vec![];
        let mut add = |id: String, dir: PathBuf| {
            let used = ChunkPart::ALL.iter().any(|p| dir.join(p.folder()).is_dir());
            if used && !out.iter().any(|d| d.id == id) {
                out.push(Dimension { id, dir });
            }
        };
        let root = self.dir.join("dimensions");
        let mut it = walkdir::WalkDir::new(&root).min_depth(1).max_depth(8).sort_by_file_name().into_iter();
        while let Some(e) = it.next() {
            let Ok(e) = e else { continue };
            if !e.file_type().is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy();
            if name == "data" || ChunkPart::ALL.iter().any(|p| p.folder() == name) {
                it.skip_current_dir();
                continue;
            }
            if let Some((ns, path)) = fsx::rel_str(&root, e.path()).as_deref().and_then(|r| r.split_once('/')) {
                add(format!("{ns}:{path}"), e.path().to_path_buf());
            }
        }
        // The old places. When both exist the new one wins: the game has already moved the world.
        add(OVERWORLD.into(), self.dir.clone());
        add(NETHER.into(), self.dir.join("DIM-1"));
        add(END.into(), self.dir.join("DIM1"));
        // Mods up to 1.12 used DIM<number>.
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.strip_prefix("DIM").is_some_and(|n| n.parse::<i32>().is_ok_and(|n| n.abs() != 1)) {
                add(name, e.path());
            }
        }
        let rank = |id: &str| [OVERWORLD, NETHER, END].iter().position(|x| *x == id).unwrap_or(3);
        out.sort_by(|a, b| rank(&a.id).cmp(&rank(&b.id)).then_with(|| a.id.cmp(&b.id)));
        out
    }

    pub fn dimension(&self, id: &str) -> Result<Dimension> {
        let full = if id.contains(':') || id.starts_with("DIM") { id.to_string() } else { format!("minecraft:{id}") };
        self.dimensions()
            .into_iter()
            .find(|d| d.id == full)
            .ok_or_else(|| Error::not_found(format!("This world has no saved chunks in \"{id}\"")))
    }
}

/// A free folder name in `saves`, derived from a world name.
pub(crate) fn free_folder(saves: &Path, name: &str) -> String {
    let base = fsx::sanitize_filename(name);
    let mut out = base.clone();
    let mut n = 2;
    while saves.join(&out).exists() {
        out = format!("{base} ({n})");
        n += 1;
    }
    out
}

/// A new, empty folder inside `saves` for work that is moved into place when it is complete.
/// Removed on drop unless it was moved. What a crash leaves behind is sorted out by [`recover`].
pub(crate) struct Staging(pub PathBuf, Option<std::fs::File>);

/// Held open while the work goes on, so that nobody takes the folder for a leftover.
const BUSY: &str = ".busy";

impl Staging {
    pub fn new(saves: &Path) -> Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let name = format!("{STAGING}{}-{}-{}", std::process::id(), now_ms(), N.fetch_add(1, Ordering::Relaxed));
        let dir = saves.join(name);
        std::fs::create_dir_all(&dir).with_ctx(|| format!("Creating {}", dir.display()))?;
        let busy = std::fs::File::create(dir.join(BUSY))?;
        busy.lock()?;
        Ok(Self(dir, Some(busy)))
    }

    /// Where the world `folder` waits while something else takes its place. The name tells
    /// [`recover`] where it belongs.
    pub fn aside(&self, folder: &str) -> Result<PathBuf> {
        let dir = self.0.join("old");
        std::fs::create_dir_all(&dir)?;
        Ok(dir.join(folder))
    }

    /// Leave everything where it is.
    pub fn keep(mut self) -> PathBuf {
        self.1 = None;
        std::mem::take(&mut self.0)
    }
}

/// Look at what a crash or a power cut left in `saves`. A world that was set aside and has nothing
/// in its place goes back; unfinished copies are removed.
pub(crate) fn recover(saves: &Path, staging: &Path) -> Result<()> {
    let name = staging.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let made: i64 = name.trim_start_matches(STAGING).split('-').nth(1).and_then(|t| t.parse().ok()).unwrap_or(0);
    let busy = staging.join(BUSY);
    if !busy.exists() && now_ms() - made < 60_000 {
        // Somebody may be creating it at this very moment.
        return Ok(());
    }
    let lock = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(&busy)?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let old = staging.join("old");
    if old.join("level.dat").is_file() {
        // Early versions did not write down the name.
        fsx::rename_retry(&old, &saves.join(free_folder(saves, "Recovered world")))?;
    }
    for e in std::fs::read_dir(&old).into_iter().flatten() {
        let e = e?;
        let home = saves.join(e.file_name());
        if !home.exists() {
            fsx::rename_retry(&e.path(), &home).with_ctx(|| format!("Putting {} back", home.display()))?;
            tracing::warn!("{} was put back after an interrupted change", home.display());
        }
    }
    // What is left was replaced by a finished restore, which made a backup of it first.
    drop(lock);
    fsx::remove_all(staging)
}

impl Drop for Staging {
    fn drop(&mut self) {
        // An open file would keep Windows from deleting the folder.
        self.1 = None;
        if self.0.as_os_str().is_empty() {
            return;
        }
        if let Err(e) = fsx::remove_all(&self.0) {
            tracing::warn!("could not remove {}: {e}", self.0.display());
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::nbt::{Compression, NbtFile, snbt};
    use crate::region::Region;

    pub fn nbt(path: &Path, text: &str) {
        let crate::nbt::Tag::Compound(c) = snbt::parse(text).unwrap() else { panic!("not a compound") };
        NbtFile::new(c, Compression::Gzip).save(path).unwrap();
    }

    pub fn app() -> (tempfile::TempDir, Ctx, String) {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let id = add_instance(&ctx, "Test", "1.21.1");
        (dir, ctx, id)
    }

    pub fn add_instance(ctx: &App, name: &str, version: &str) -> String {
        ctx.instances.create(Instance::new(String::new(), name.into(), version.into(), None)).unwrap().id.clone()
    }

    pub fn chunk(dir: &Path, x: i32, z: i32, inhabited: i64) {
        let crate::nbt::Tag::Compound(c) = snbt::parse(&format!("{{xPos:{x},zPos:{z},InhabitedTime:{inhabited}L}}")).unwrap() else {
            panic!()
        };
        let raw = NbtFile::new(c, Compression::None).to_raw().unwrap();
        Region::open(&Region::path_for(dir, x, z)).unwrap().write([((x, z), Some(raw))].into()).unwrap();
    }

    /// A 1.21.1 world.
    pub fn old_world(ctx: &App, instance: &str, folder: &str) -> World {
        let w = World::at(ctx, instance, folder).unwrap();
        nbt(
            &w.level_file(),
            r#"{Data:{LevelName:"My World",DataVersion:3955,Version:{Id:3955,Name:"1.21.1",Snapshot:0b,Series:main},GameType:0,
            Difficulty:2b,hardcore:0b,allowCommands:0b,LastPlayed:1700000000000L,Time:50000L,DayTime:49000L,SpawnX:8,SpawnY:70,SpawnZ:-8,
            raining:0b,WasModded:1b,ServerBrands:[fabric],WorldGenSettings:{seed:-51259934204568831L,generate_features:1b},
            GameRules:{keepInventory:"false",randomTickSpeed:"3"},DataPacks:{Enabled:[vanilla],Disabled:[]},
            Player:{Health:20.0f,playerGameType:0,Pos:[1.0d,64.0d,2.0d],Dimension:"minecraft:overworld",XpLevel:7,UUID:[I;1,2,3,4]}}}"#,
        );
        std::fs::write(w.dir.join("session.lock"), "☃").unwrap();
        chunk(&w.dir.join("region"), 0, 0, 100);
        chunk(&w.dir.join("DIM-1/region"), 1, 1, 100);
        w
    }

    /// A 26.2 world.
    pub fn new_world(ctx: &App, instance: &str, folder: &str) -> World {
        let w = World::at(ctx, instance, folder).unwrap();
        nbt(
            &w.level_file(),
            r#"{Data:{LevelName:"New World",DataVersion:4903,Version:{Id:4903,Name:"26.2",Snapshot:0b,Series:main},GameType:1,
            difficulty_settings:{hardcore:0b,locked:0b,difficulty:"peaceful"},singleplayer_uuid:[I;1,2,3,4],allowCommands:1b,
            spawn:{pos:[I;0,-60,0],pitch:0.0f,yaw:0.0f,dimension:"minecraft:overworld"},LastPlayed:1788651942510L,Time:22651L,
            DataPacks:{Enabled:[vanilla],Disabled:[]}}}"#,
        );
        let data = w.dir.join("data/minecraft");
        nbt(&data.join("game_rules.dat"), r#"{DataVersion:4903,data:{"minecraft:keep_inventory":0b,"minecraft:random_tick_speed":3}}"#);
        nbt(&data.join("weather.dat"), "{DataVersion:4903,data:{raining:0b,thundering:0b,rain_time:5}}");
        nbt(&data.join("world_clocks.dat"), r#"{DataVersion:4903,data:{"minecraft:overworld":{total_ticks:22651L}}}"#);
        nbt(&data.join("world_gen_settings.dat"), "{DataVersion:4903,data:{seed:42L,generate_structures:1b}}");
        nbt(
            &w.dir.join("players/data/00000001-0000-0002-0000-000300000004.dat"),
            r#"{Health:18.0f,playerGameType:1,Pos:[0.0d,-60.0d,0.0d],Dimension:"minecraft:overworld"}"#,
        );
        chunk(&w.dir.join("dimensions/minecraft/overworld/region"), 0, 0, 100);
        chunk(&w.dir.join("dimensions/minecraft/the_nether/region"), 0, 0, 100);
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_layouts() {
        let (_d, ctx, id) = testing::app();
        let old = testing::old_world(&ctx, &id, "old");
        let new = testing::new_world(&ctx, &id, "new");
        testing::chunk(&old.dir.join("dimensions/twilight/forest/deep/region"), 0, 0, 1);
        let ids = |w: &World| w.dimensions().into_iter().map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(&old), [OVERWORLD, NETHER, "twilight:forest/deep"]);
        assert_eq!(ids(&new), [OVERWORLD, NETHER]);
        assert!(!old.is_new_layout() && new.is_new_layout());
        assert!(new.dimension("overworld").unwrap().dir.ends_with("dimensions/minecraft/overworld"));
        assert!(old.dimension("the_end").is_err());
        for bad in ["../x", "a/b", "", "..", "C:"] {
            assert!(World::at(&ctx, &id, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_open_world_is_not_editable() {
        let (_d, ctx, id) = testing::app();
        let w = testing::old_world(&ctx, &id, "w");
        assert!(!w.is_open());
        let guard = w.lock(&ctx).unwrap();
        // POSIX record locks never conflict inside one process, so this half needs Windows.
        if cfg!(windows) {
            assert!(w.is_open());
            assert_eq!(w.lock(&ctx).err().unwrap().code, ErrorCode::Conflict);
        }
        drop(guard);
        assert!(w.lock(&ctx).is_ok());
    }

    #[test]
    fn a_crash_during_a_swap_loses_no_world() {
        let (_d, ctx, id) = testing::app();
        let saves = saves_dir(&ctx, &id);
        let crash = |folder: &str| {
            let w = testing::old_world(&ctx, &id, folder);
            let s = Staging::new(&saves).unwrap();
            std::fs::create_dir(s.0.join("world")).unwrap();
            std::fs::rename(&w.dir, s.aside(folder).unwrap()).unwrap();
            (w, s)
        };
        let (gone, s) = crash("gone");
        level::list(&ctx, &id).unwrap();
        assert!(!gone.dir.exists() && s.0.exists(), "work in progress is left alone");
        let left = s.keep();
        let (replaced, s) = crash("replaced");
        testing::new_world(&ctx, &id, "replaced");
        s.keep();

        let mut names: Vec<_> = level::list(&ctx, &id).unwrap().into_iter().map(|w| w.name).collect();
        names.sort();
        assert_eq!(names, ["My World", "New World"], "one came back, the other had been replaced already");
        assert!(gone.level_file().is_file() && replaced.is_new_layout() && !left.exists());
        assert_eq!(std::fs::read_dir(&saves).unwrap().count(), 2);
    }
}
