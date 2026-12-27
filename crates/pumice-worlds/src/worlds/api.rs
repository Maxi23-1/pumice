//! `worlds.*` methods.

use super::backup::{self, BackupReason, RestoredBackup, WorldBackup};
use super::chunks::{self, ChunkInfo, DimensionStats, PruneParams, PruneResult};
use super::datapacks::{self, Datapack};
use super::health::{self, WorldFix, WorldHealth};
use super::impact::{self, ImpactParams, WorldImpactReport};
use super::level::{self, WorldDetails, WorldInfo, WorldPatch};
use super::{World, manage};
use pumice_base::prelude::*;

/// A world folder of an instance.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorldRef {
    pub instance: String,
    /// Folder name inside `saves`.
    pub world: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldDeleteParams {
    pub instance: String,
    /// Folder name inside `saves`.
    pub world: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldsListParams {
    pub instance: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct WorldSize {
    pub bytes: u64,
    pub files: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldRenameParams {
    pub instance: String,
    pub world: String,
    pub name: String,
    /// Also rename the folder. Shortcuts and quick play use the folder name.
    #[serde(default)]
    pub folder: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldDuplicateParams {
    pub instance: String,
    pub world: String,
    /// Name of the copy. Defaults to "<name> (copy)".
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldExportParams {
    pub instance: String,
    pub world: String,
    /// Full path of a .zip file, or of a folder where one is created.
    pub dest: PathBuf,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ExportedWorld {
    pub path: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldImportParams {
    pub instance: String,
    /// Full path of a .zip file or a folder. Worlds are found at any depth.
    pub source: PathBuf,
    /// New name, when there is a single world.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldTransferParams {
    pub instance: String,
    pub world: String,
    /// Target instance.
    pub to: String,
    /// Remove the original.
    #[serde(default, rename = "move")]
    pub remove: bool,
    /// Allow a target with an older game version.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldBackupParams {
    pub instance: String,
    pub world: String,
    /// Note shown in the list. Labelled backups are never removed automatically.
    pub label: Option<String>,
    #[serde(default)]
    pub reason: BackupReason,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldBackupsParams {
    pub instance: String,
    /// Leave out for all worlds of the instance, including deleted ones.
    pub world: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldBackupRef {
    pub instance: String,
    pub world: String,
    pub backup: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldBackupDeleteParams {
    pub instance: String,
    pub world: String,
    pub backup: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldHealthParams {
    pub instance: String,
    pub world: String,
    /// Also look at every chunk. Takes a few seconds in large worlds.
    #[serde(default)]
    pub deep: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldRepairParams {
    pub instance: String,
    pub world: String,
    pub fixes: Vec<WorldFix>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DatapackAddParams {
    pub instance: String,
    pub world: String,
    /// Full path of a .zip file or a folder with pack.mcmeta in it.
    pub source: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DatapackRef {
    pub instance: String,
    pub world: String,
    /// Id such as `file/pack.zip`.
    pub id: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DatapackToggleParams {
    pub instance: String,
    pub world: String,
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GameruleParams {
    pub instance: String,
    pub world: String,
    /// As listed in the details. `minecraft:` can be left out.
    pub name: String,
    /// `true`, `false` or a number, as text.
    pub value: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldSettingsParams {
    pub instance: String,
    pub world: String,
    /// Only what is present changes.
    pub settings: WorldPatch,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChunksParams {
    pub instance: String,
    pub world: String,
    /// Leave out for a summary of every dimension.
    pub dimension: Option<String>,
    /// Region coordinates `[x, z]`, to list its chunks. Needs `dimension`.
    pub region: Option<[i32; 2]>,
    /// Include how long players stayed in each chunk. Slower.
    #[serde(default)]
    pub inhabited: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct WorldChunks {
    pub dimensions: Vec<DimensionStats>,
    /// Chunks of the requested region.
    pub chunks: Vec<ChunkInfo>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteChunksParams {
    pub instance: String,
    pub world: String,
    pub dimension: String,
    /// Chunk coordinates `[x, z]`.
    pub chunks: Vec<[i32; 2]>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct FreedSpace {
    pub bytes: u64,
}

fn world(ctx: &App, instance: &str, folder: &str) -> Result<World> {
    World::find(ctx, &ctx.instances.find(instance)?.id, folder)
}

fn changed(ctx: &App, instance: &str) {
    ctx.events.emit(Event::WorldsChanged { instance: instance.to_string() });
}

/// Run a change on a world off the async threads, announce it and return its new state.
async fn change(
    ctx: Ctx,
    instance: String,
    folder: String,
    f: impl FnOnce(&App, World) -> Result<World> + Send + 'static,
) -> Result<WorldInfo> {
    fsx::blocking(move || {
        let w = f(&ctx, world(&ctx, &instance, &folder)?)?;
        changed(&ctx, &w.instance);
        Ok(level::info(&w))
    })
    .await
}

/// Start blocking work as a task about an instance.
fn background<R: Serialize + Send + 'static>(
    ctx: &Ctx,
    kind: &'static str,
    title: Text,
    instance: String,
    f: impl FnOnce(&App, &TaskCtx) -> Result<R> + Send + 'static,
) -> TaskInfo {
    let id = instance.clone();
    ctx.tasks.spawn(ctx, TaskSpec::new(kind, title).subject(instance), move |ctx, t| async move {
        let c = ctx.clone();
        let result = fsx::blocking(move || f(&c, &t)).await;
        changed(&ctx, &id);
        result
    })
}

pub fn register(r: &mut Registry) {
    r.add("worlds.list", Scope::WorldsRead, "Worlds of an instance, most recently played first.", |ctx, p: WorldsListParams| {
        fsx::blocking(move || level::list(&ctx, &p.instance))
    });
    r.add(
        "worlds.get",
        Scope::WorldsRead,
        "Everything about one world: seed, spawn, players, game rules, data packs.",
        |ctx, p: WorldRef| fsx::blocking(move || -> Result<WorldDetails> { level::details(&ctx, &world(&ctx, &p.instance, &p.world)?) }),
    );
    r.add("worlds.size", Scope::WorldsRead, "Space a world takes on disk.", |ctx, p: WorldRef| {
        fsx::blocking(move || {
            let list = manage::files(&world(&ctx, &p.instance, &p.world)?.dir)?;
            Ok(WorldSize { bytes: list.iter().map(|f| f.1).sum(), files: list.len() })
        })
    });
    r.add("worlds.rename", Scope::WorldsWrite, "Change the name of a world.", |ctx, p: WorldRenameParams| {
        change(ctx, p.instance, p.world, move |ctx, w| {
            let name = p.name.trim();
            if name.is_empty() {
                return Err(Error::invalid("The world needs a name"));
            }
            level::rename(ctx, &w, name)?;
            if p.folder { manage::rename_folder(ctx, &w, name) } else { Ok(w) }
        })
    });
    r.add("worlds.delete", Scope::WorldsWrite, "Move a world to the trash.", |ctx, p: WorldDeleteParams| {
        fsx::blocking(move || {
            let w = world(&ctx, &p.instance, &p.world)?;
            manage::delete(&ctx, &w, p.permanent)?;
            changed(&ctx, &w.instance);
            Ok(Ok_::Yes)
        })
    })
    .destructive();
    r.add("worlds.duplicate", Scope::WorldsWrite, "Copy a world inside its instance.", |ctx, p: WorldDuplicateParams| async move {
        let w = world(&ctx, &p.instance, &p.world)?;
        let title = text!("task.worlds.duplicate", "Copying the world {name}", name = w.folder);
        Ok(background(&ctx, "worlds.duplicate", title, w.instance.clone(), move |ctx, t| manage::duplicate(ctx, &w, p.name.as_deref(), t)))
    })
    .yields::<WorldInfo>();
    r.add("worlds.export", Scope::System, "Save a world as a zip file.", |ctx, p: WorldExportParams| async move {
        let w = world(&ctx, &p.instance, &p.world)?;
        let title = text!("task.worlds.export", "Exporting the world {name}", name = w.folder);
        Ok(background(&ctx, "worlds.export", title, w.instance.clone(), move |ctx, t| {
            Ok(ExportedWorld { path: manage::export(ctx, &w, &p.dest, t)? })
        }))
    })
    .yields::<ExportedWorld>();
    r.add("worlds.import", Scope::System, "Add worlds from a zip file or a folder.", |ctx, p: WorldImportParams| async move {
        let id = ctx.instances.find(&p.instance)?.id.clone();
        let title = text!("task.worlds.import", "Importing a world");
        Ok(background(&ctx, "worlds.import", title, id.clone(), move |ctx, t| manage::import(ctx, &id, &p.source, p.name.as_deref(), t)))
    })
    .yields::<Vec<WorldInfo>>();
    r.add("worlds.transfer", Scope::WorldsWrite, "Copy or move a world to another instance.", |ctx, p: WorldTransferParams| async move {
        let w = world(&ctx, &p.instance, &p.world)?;
        let to = ctx.instances.find(&p.to)?.id.clone();
        let title = text!("task.worlds.transfer", "Transferring the world {name}", name = w.folder);
        Ok(background(&ctx, "worlds.transfer", title, w.instance.clone(), move |ctx, t| {
            let info = manage::transfer(ctx, &w, &to, p.remove, p.force, t)?;
            changed(ctx, &to);
            Ok(info)
        }))
    })
    .yields::<WorldInfo>();
    r.add("worlds.backup", Scope::WorldsWrite, "Back up a world.", |ctx, p: WorldBackupParams| async move {
        let w = world(&ctx, &p.instance, &p.world)?;
        let title = text!("task.worlds.backup", "Backing up the world {name}", name = w.folder);
        Ok(background(&ctx, "worlds.backup", title, w.instance.clone(), move |ctx, t| backup::create(ctx, &w, p.reason, p.label, t)))
    })
    .yields::<WorldBackup>();
    r.add("worlds.backups", Scope::WorldsRead, "Backups of a world, newest first.", |ctx, p: WorldBackupsParams| {
        fsx::blocking(move || -> Result<Vec<WorldBackup>> { backup::list(&ctx, &ctx.instances.find(&p.instance)?.id, p.world.as_deref()) })
    });
    r.add(
        "worlds.restoreBackup",
        Scope::WorldsWrite,
        "Replace a world with a backup, after backing up its current state.",
        |ctx, p: WorldBackupRef| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            let title = text!("task.worlds.restore", "Restoring the world {name}", name = p.world);
            Ok(background(&ctx, "worlds.restore", title, id.clone(), move |ctx, t| -> Result<RestoredBackup> {
                backup::restore(ctx, &id, &p.world, &p.backup, t)
            }))
        },
    )
    .yields::<RestoredBackup>();
    r.add("worlds.deleteBackup", Scope::WorldsWrite, "Move a backup to the trash.", |ctx, p: WorldBackupDeleteParams| {
        fsx::blocking(move || {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            backup::delete(&ctx, &id, &p.world, &p.backup, p.permanent)?;
            changed(&ctx, &id);
            Ok(Ok_::Yes)
        })
    })
    .destructive();
    r.add("worlds.health", Scope::WorldsRead, "Look for damaged files in a world.", |ctx, p: WorldHealthParams| {
        fsx::blocking(move || -> Result<WorldHealth> { Ok(health::check(&world(&ctx, &p.instance, &p.world)?, p.deep)) })
    });
    r.add(
        "worlds.repair",
        Scope::WorldsWrite,
        "Apply the fixes offered by the health check. Damaged files are kept with another name.",
        |ctx, p: WorldRepairParams| {
            fsx::blocking(move || {
                let w = world(&ctx, &p.instance, &p.world)?;
                let result = health::repair(&ctx, &w, &p.fixes)?;
                changed(&ctx, &w.instance);
                Ok(result)
            })
        },
    );
    r.add("worlds.datapacks", Scope::WorldsRead, "Data packs of a world, in load order.", |ctx, p: WorldRef| {
        fsx::blocking(move || -> Result<Vec<Datapack>> { datapacks::list(&world(&ctx, &p.instance, &p.world)?) })
    });
    r.add("worlds.addDatapack", Scope::System, "Copy a data pack into a world and enable it.", |ctx, p: DatapackAddParams| {
        packs(ctx, p.instance, p.world, move |ctx, w| datapacks::add(ctx, w, &p.source).map(drop))
    });
    r.add("worlds.removeDatapack", Scope::WorldsWrite, "Move a data pack of a world to the trash.", |ctx, p: DatapackRef| {
        packs(ctx, p.instance, p.world, move |ctx, w| datapacks::remove(ctx, w, &p.id, p.permanent))
    });
    r.add("worlds.toggleDatapack", Scope::WorldsWrite, "Turn a data pack of a world on or off.", |ctx, p: DatapackToggleParams| {
        packs(ctx, p.instance, p.world, move |ctx, w| datapacks::toggle(ctx, w, &p.id, p.enabled))
    });
    r.add("worlds.setGamerule", Scope::WorldsWrite, "Change a game rule.", |ctx, p: GameruleParams| {
        change(ctx, p.instance, p.world, move |ctx, w| {
            level::set_gamerule(ctx, &w, &p.name, &p.value)?;
            Ok(w)
        })
    });
    r.add(
        "worlds.setSettings",
        Scope::WorldsWrite,
        "Change difficulty, game mode, cheats, hardcore, time of day and weather.",
        |ctx, p: WorldSettingsParams| {
            change(ctx, p.instance, p.world, move |ctx, w| {
                level::set_settings(ctx, &w, &p.settings)?;
                Ok(w)
            })
        },
    );
    r.add(
        "worlds.chunks",
        Scope::WorldsRead,
        "Chunk counts and sizes per dimension, region files of one dimension, or chunks of one region.",
        |ctx, p: ChunksParams| {
            fsx::blocking(move || {
                let w = world(&ctx, &p.instance, &p.world)?;
                let Some(id) = &p.dimension else {
                    let dimensions = w.dimensions().iter().map(|d| chunks::stats(d, false)).collect();
                    return Ok(WorldChunks { dimensions, chunks: vec![] });
                };
                let dim = w.dimension(id)?;
                Ok(match p.region {
                    Some([x, z]) => WorldChunks { dimensions: vec![], chunks: chunks::list(&dim, x, z, p.inhabited)? },
                    None => WorldChunks { dimensions: vec![chunks::stats(&dim, true)], chunks: vec![] },
                })
            })
        },
    );
    r.add(
        "worlds.deleteChunks",
        Scope::WorldsWrite,
        "Delete chunks so that the game generates them again. Back up the world first.",
        |ctx, p: DeleteChunksParams| async move {
            let w = world(&ctx, &p.instance, &p.world)?;
            let title = text!("task.worlds.deleteChunks", "Deleting chunks of {name}", name = w.folder);
            Ok(background(&ctx, "worlds.deleteChunks", title, w.instance.clone(), move |ctx, t| {
                let _lock = w.lock(ctx)?;
                let list: Vec<_> = p.chunks.iter().map(|[x, z]| (*x, *z)).collect();
                Ok(FreedSpace { bytes: chunks::remove(&w.dimension(&p.dimension)?, &list, t)? })
            }))
        },
    )
    .destructive()
    .yields::<FreedSpace>();
    r.add(
        "worlds.pruneChunks",
        Scope::WorldsWrite,
        "Remove chunks where nobody spent time. A dry run by default.",
        |ctx, p: PruneParams| async move {
            let w = world(&ctx, &p.instance, &p.world)?;
            let title = if p.dry_run {
                text!("task.worlds.pruneScan", "Looking for unused chunks in {name}", name = w.folder)
            } else {
                text!("task.worlds.prune", "Removing unused chunks of {name}", name = w.folder)
            };
            Ok(background(&ctx, "worlds.prune", title, w.instance.clone(), move |ctx, t| chunks::prune(ctx, &w, &p, t)))
        },
    )
    .destructive()
    .yields::<PruneResult>();
    r.add(
        "worlds.impact",
        Scope::WorldsRead,
        "Before removing mods: find what worlds would lose. Lists the chunks, containers and players that hold their blocks, entities, items and biomes.",
        |ctx, p: ImpactParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            let title = text!("task.worlds.impact", "Checking your worlds");
            Ok(background(&ctx, "worlds.impact", title, id.clone(), move |ctx, t| impact::scan(ctx, &id, &p, t)))
        },
    )
    .yields::<WorldImpactReport>();
}

async fn packs(
    ctx: Ctx,
    instance: String,
    folder: String,
    f: impl FnOnce(&App, &World) -> Result<()> + Send + 'static,
) -> Result<Vec<Datapack>> {
    fsx::blocking(move || {
        let w = world(&ctx, &instance, &folder)?;
        f(&ctx, &w)?;
        changed(&ctx, &w.instance);
        ctx.events.emit(Event::ContentChanged { instance: w.instance.clone() });
        datapacks::list(&w)
    })
    .await
}
