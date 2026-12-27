//! World backups: one zip each in `backups/<instance>/<world folder>/`, with a small JSON file
//! next to it. The zip has the world folder inside, so it can be shared or unpacked by hand.

use super::{Staging, World, WorldInfo, level, manage, saves_dir};
use pumice_base::chrono::Local;
use pumice_base::prelude::*;
use pumice_base::zipx;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackupReason {
    #[default]
    Manual,
    /// Made by the launcher or a plugin on its own.
    Automatic,
    BeforeRestore,
    BeforePrune,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldBackup {
    /// File name without extension.
    pub id: String,
    pub instance: String,
    /// World folder. The world itself may be gone.
    pub world: String,
    pub name: String,
    pub version: Option<String>,
    pub created_at: i64,
    pub reason: BackupReason,
    /// Backups with a label are never removed automatically.
    pub label: Option<String>,
    /// Size of the zip.
    pub size: u64,
    /// Size of the world.
    pub world_size: Option<u64>,
}

/// Stored in `settings.modules.worlds`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldSettings {
    /// Unlabelled backups kept per world. 0 keeps all.
    pub keep_backups: u32,
    /// Remove unlabelled backups older than this many days. 0 never does.
    pub max_backup_days: u32,
    /// Remove the oldest unlabelled backups of a world beyond this total. 0 for no limit.
    pub max_backup_mb: u64,
    /// Public server lists the user switched off, by id.
    pub disabled_server_sources: Vec<String>,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self { keep_backups: 10, max_backup_days: 0, max_backup_mb: 0, disabled_server_sources: vec![] }
    }
}

pub fn settings(ctx: &App) -> WorldSettings {
    ctx.settings.module("worlds")
}

pub(super) fn dir(ctx: &App, instance: &str, folder: &str) -> PathBuf {
    ctx.paths.backups().join(instance).join(folder)
}

pub fn create(ctx: &App, w: &World, reason: BackupReason, label: Option<String>, task: &TaskCtx) -> Result<WorldBackup> {
    let lock = w.lock(ctx)?;
    let made = create_unlocked(ctx, w, reason, label, task)?;
    drop(lock);
    retain(ctx, w, &[&made.id])?;
    Ok(made)
}

/// For callers that hold the lock of the world. They call [`retain`] when they let go of it.
pub(super) fn create_unlocked(ctx: &App, w: &World, reason: BackupReason, label: Option<String>, task: &TaskCtx) -> Result<WorldBackup> {
    let dir = dir(ctx, &w.instance, &w.folder);
    std::fs::create_dir_all(&dir)?;
    let base = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.zip")).exists() {
        id = format!("{base}_{n}");
        n += 1;
    }
    let info = level::info(w);
    let zip = dir.join(format!("{id}.zip"));
    let (world_size, _) = manage::zip_world(w, &zip, &w.folder, task)?;
    let made = WorldBackup {
        id: id.clone(),
        instance: w.instance.clone(),
        world: w.folder.clone(),
        name: info.name,
        version: info.version,
        created_at: now_ms(),
        reason,
        label: label.map(|l| l.trim().to_string()).filter(|l| !l.is_empty()),
        size: std::fs::metadata(&zip)?.len(),
        world_size: Some(world_size),
    };
    fsx::write_json(&dir.join(format!("{id}.json")), &made)?;
    Ok(made)
}

/// Backups of one world, or of all worlds of an instance. Newest first.
pub fn list(ctx: &App, instance: &str, folder: Option<&str>) -> Result<Vec<WorldBackup>> {
    let folders: Vec<String> = match folder {
        Some(f) => vec![World::at(ctx, instance, f)?.folder],
        None => std::fs::read_dir(ctx.paths.backups().join(instance))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != ".nbt")
            .collect(),
    };
    let mut out = vec![];
    for folder in folders {
        for e in std::fs::read_dir(dir(ctx, instance, &folder)).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "zip") {
                continue;
            }
            let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            // A zip dropped in by hand is as good as one made here.
            let mut b = fsx::read_json(&path.with_extension("json")).unwrap_or_else(|_| WorldBackup {
                id: String::new(),
                instance: String::new(),
                world: String::new(),
                name: folder.clone(),
                version: None,
                created_at: fsx::mtime_ms(&path).unwrap_or(0),
                reason: BackupReason::Manual,
                label: None,
                size: 0,
                world_size: None,
            });
            // The place on disk wins: worlds can be renamed and moved.
            (b.id, b.instance, b.world) = (id, instance.to_string(), folder.clone());
            b.size = e.metadata().map(|m| m.len()).unwrap_or(b.size);
            out.push(b);
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    Ok(out)
}

fn zip_path(ctx: &App, instance: &str, folder: &str, id: &str) -> Result<PathBuf> {
    let dir = dir(ctx, instance, &World::at(ctx, instance, folder)?.folder);
    if id.contains(['/', '\\']) {
        return Err(Error::invalid(format!("\"{id}\" is not a backup id")));
    }
    let p = fsx::safe_join(&dir, &format!("{id}.zip"))?;
    if p.is_file() { Ok(p) } else { Err(Error::not_found(format!("There is no backup called {id}"))) }
}

/// To the trash, or for good when `permanent`.
pub fn delete(ctx: &App, instance: &str, folder: &str, id: &str, permanent: bool) -> Result<()> {
    let zip = zip_path(ctx, instance, folder, id)?;
    fsx::dispose(&zip, permanent)?;
    fsx::remove_all(&zip.with_extension("json"))
}

/// Apply the retention settings. The newest backup, labelled ones and `protect` always stay.
pub(super) fn retain(ctx: &App, w: &World, protect: &[&str]) -> Result<()> {
    let s = settings(ctx);
    let old_before = now_ms() - i64::from(s.max_backup_days) * 86_400_000;
    let mut bytes = 0;
    for (i, b) in list(ctx, &w.instance, Some(&w.folder))?.iter().filter(|b| b.label.is_none()).enumerate() {
        bytes += b.size;
        let extra = s.keep_backups > 0 && i >= s.keep_backups as usize
            || s.max_backup_days > 0 && b.created_at < old_before
            || s.max_backup_mb > 0 && bytes > s.max_backup_mb << 20;
        if extra && i > 0 && !protect.contains(&b.id.as_str()) {
            // The user chose how many to keep, so one that is too big for the trash goes for good.
            match delete(ctx, &w.instance, &w.folder, &b.id, false) {
                Err(e) if e.code == ErrorCode::TrashUnavailable => delete(ctx, &w.instance, &w.folder, &b.id, true)?,
                other => other?,
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RestoredBackup {
    pub world: WorldInfo,
    /// What the world looked like before. Restore it to go back.
    pub previous: Option<WorldBackup>,
}

/// Replace a world with a backup. The current state is backed up first.
pub fn restore(ctx: &App, instance: &str, folder: &str, id: &str, task: &TaskCtx) -> Result<RestoredBackup> {
    restore_with(ctx, instance, folder, id, task, &|_| {})
}

/// `saved` runs between saving the current state and replacing it, for tests.
fn restore_with(ctx: &App, instance: &str, folder: &str, id: &str, task: &TaskCtx, saved: &dyn Fn(&World)) -> Result<RestoredBackup> {
    let zip = zip_path(ctx, instance, folder, id)?;
    let w = World::at(ctx, instance, folder)?;
    if w.dir.is_dir() {
        // Say so before the slow part.
        drop(w.lock(ctx)?);
    }

    task.stage(text!("task.worlds.restore.unpacking", "Unpacking the backup"));
    let staging = Staging::new(&saves_dir(ctx, instance))?;
    let fresh = staging.0.join("world");
    let mut z = zipx::open(&zip)?;
    let mut prefix: Option<String> = None;
    for i in 0..z.len() {
        let name = z.by_index_raw(i)?.name()?.replace('\\', "/");
        if let Some(p) = name.strip_suffix("level.dat").filter(|p| p.is_empty() || p.ends_with('/'))
            && prefix.as_ref().is_none_or(|old| p.len() < old.len())
        {
            prefix = Some(p.to_string());
        }
    }
    let prefix = prefix.ok_or_else(|| Error::corrupt("The backup has no level.dat"))?;
    zipx::extract_prefix(&mut z, &prefix, &fresh, |_| !task.is_cancelled())?;
    task.check()?;

    // Swap. The old folder waits in the staging area until the new one is in place. The world stays
    // locked from the backup to the swap: what a game saved in between would be in neither.
    let old = staging.aside(folder)?;
    let previous = if w.dir.is_dir() {
        task.stage(text!("task.worlds.restore.saving", "Saving the current state"));
        let lock = w.lock(ctx)?;
        let made = create_unlocked(ctx, &w, BackupReason::BeforeRestore, None, &task.phase(0.3, 1.0))?;
        saved(&w);
        // Windows does not move a folder with an open file in it. For the same reason a game that
        // opens the world right now makes the move fail, and nothing is lost.
        #[cfg(windows)]
        drop(lock);
        fsx::rename_retry(&w.dir, &old).with_ctx(|| format!("Replacing the world \"{folder}\""))?;
        #[cfg(not(windows))]
        drop(lock);
        Some(made)
    } else {
        None
    };
    if let Err(e) = fsx::rename_retry(&fresh, &w.dir) {
        if previous.is_some()
            && let Err(back) = fsx::rename_retry(&old, &w.dir)
        {
            // Do not let the cleanup delete the only copy that is not in a zip.
            let kept = staging.keep();
            return Err(Error::io(format!("Restoring failed ({e}) and the old world could not be put back ({back})"))
                .hint(format!("It is safe in {}", kept.display())));
        }
        return Err(Error::from(e).context("Restoring the backup"));
    }
    task.finish_phase();
    let mut protect = vec![id];
    protect.extend(previous.as_ref().map(|p| p.id.as_str()));
    retain(ctx, &w, &protect)?;
    Ok(RestoredBackup { world: level::info(&w), previous })
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn restoring_is_reversible() {
        let (_d, ctx, id) = testing::app();
        let t = TaskCtx::silent();
        let w = testing::old_world(&ctx, &id, "w");
        let first = create(&ctx, &w, BackupReason::Manual, None, &t).unwrap();
        level::rename(&ctx, &w, "Changed").unwrap();
        std::fs::write(w.dir.join("extra.txt"), "x").unwrap();

        let r = restore(&ctx, &id, "w", &first.id, &t).unwrap();
        assert_eq!(r.world.name, "My World");
        assert!(!w.dir.join("extra.txt").exists());
        assert!(w.dir.join("region/r.0.0.mca").is_file());
        let r = restore(&ctx, &id, "w", &r.previous.unwrap().id, &t).unwrap();
        assert_eq!(r.world.name, "Changed");
        assert!(w.dir.join("extra.txt").exists());

        // Also brings back a deleted world.
        manage::delete(&ctx, &w, true).unwrap();
        assert_eq!(restore(&ctx, &id, "w", &first.id, &t).unwrap().world.name, "My World");
        assert_eq!(list(&ctx, &id, None).unwrap().len(), 3);
        assert!(restore(&ctx, &id, "w", "../x", &t).is_err());
    }

    #[test]
    fn nobody_opens_a_world_between_the_backup_and_the_swap() {
        let (_d, ctx, id) = testing::app();
        let t = TaskCtx::silent();
        let w = testing::old_world(&ctx, &id, "w");
        let first = create(&ctx, &w, BackupReason::Manual, None, &t).unwrap();
        let asked = std::cell::Cell::new(false);
        restore_with(&ctx, &id, "w", &first.id, &t, &|w| {
            asked.set(true);
            assert_eq!(list(&ctx, &id, Some("w")).unwrap().len(), 2, "the current state is saved");
            // POSIX record locks never conflict inside one process.
            assert!(cfg!(unix) || w.is_open());
        })
        .unwrap();
        assert!(asked.get());

        // A game that has it open: nothing changes, and nothing is left behind.
        if cfg!(windows) {
            std::fs::write(w.dir.join("session.lock"), "☃").unwrap();
            let _game = w.lock(&ctx).unwrap();
            assert_eq!(restore(&ctx, &id, "w", &first.id, &t).unwrap_err().code, ErrorCode::Conflict);
            assert_eq!(std::fs::read_dir(saves_dir(&ctx, &id)).unwrap().count(), 1);
            assert_eq!(list(&ctx, &id, None).unwrap().len(), 2);
        }
    }

    #[test]
    fn retention_keeps_labels_and_the_newest() {
        let (_d, ctx, id) = testing::app();
        let t = TaskCtx::silent();
        let w = testing::old_world(&ctx, &id, "w");
        ctx.settings.set_module("worlds", &WorldSettings { keep_backups: 2, ..Default::default() }).unwrap();
        let named = create(&ctx, &w, BackupReason::Manual, Some("before the dragon".into()), &t).unwrap();
        let ids: Vec<_> = (0..4).map(|_| create(&ctx, &w, BackupReason::Manual, None, &t).unwrap().id).collect();
        let left: Vec<_> = list(&ctx, &id, Some("w")).unwrap().into_iter().map(|b| b.id).collect();
        assert_eq!(left.len(), 3);
        assert!(left.contains(&named.id) && left.contains(&ids[3]) && left.contains(&ids[2]));
        fsx::TRASH_REFUSES.lock().push(ctx.paths.backups());
        assert_eq!(delete(&ctx, &id, "w", &named.id, false).unwrap_err().code, ErrorCode::TrashUnavailable);
        delete(&ctx, &id, "w", &named.id, true).unwrap();
        assert!(delete(&ctx, &id, "w", &named.id, true).is_err());
        create(&ctx, &w, BackupReason::Manual, None, &t).unwrap();
        assert_eq!(list(&ctx, &id, Some("w")).unwrap().len(), 2, "the limit holds without a trash");
    }
}
