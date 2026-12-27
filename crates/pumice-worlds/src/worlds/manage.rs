//! Copying, moving, importing and exporting whole worlds.

use super::{STAGING, Staging, World, WorldInfo, free_folder, level, saves_dir};
use crate::nbt::NbtFile;
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use pumice_base::zipx;

/// Files that never travel with a world.
fn is_transient(rel: &str) -> bool {
    rel == "session.lock" || rel.ends_with(".tmp") && rel.contains(".mca.")
}

/// Files of a tree as `(relative path, size)`.
pub(super) fn files(dir: &Path) -> Result<Vec<(String, u64)>> {
    let mut out = vec![];
    for e in walkdir::WalkDir::new(dir).min_depth(1).sort_by_file_name() {
        let e = e?;
        if !e.path().is_file() {
            continue;
        }
        let rel = fsx::rel_str(dir, e.path()).ctx("Unexpected path")?;
        if !is_transient(&rel) {
            out.push((rel, e.metadata()?.len()));
        }
    }
    Ok(out)
}

fn copy_tree(from: &Path, to: &Path, task: &TaskCtx) -> Result<()> {
    let list = files(from)?;
    task.total(list.iter().map(|f| f.1).sum(), Unit::Bytes);
    for (rel, size) in list {
        task.check()?;
        let dest = to.join(&rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        fsx::copy_file(&from.join(&rel), &dest).with_ctx(|| format!("Copying {rel}"))?;
        task.advance(size);
    }
    Ok(())
}

/// Zip a world into `dest`, inside a folder called `root`. The file appears only when complete.
pub(super) fn zip_world(w: &World, dest: &Path, root: &str, task: &TaskCtx) -> Result<(u64, usize)> {
    let list = files(&w.dir)?;
    let total = list.iter().map(|f| f.1).sum();
    task.total(total, Unit::Bytes);
    let tmp = dest.with_extension(format!("{}.partial", now_ms()));
    let run = || -> Result<()> {
        let mut z = zipx::Writer::create(&tmp)?;
        for (rel, size) in &list {
            task.check()?;
            z.add_file(&format!("{root}/{rel}"), &w.dir.join(rel))?;
            task.advance(*size);
        }
        z.finish()?;
        Ok(fsx::rename_retry(&tmp, dest)?)
    };
    run().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok((total, list.len()))
}

/// Move a finished staging folder to a free name in `saves`.
fn settle(ctx: &App, instance: &str, staging: &Staging, inner: &Path, name: &str) -> Result<World> {
    debug_assert!(inner.starts_with(&staging.0));
    let saves = saves_dir(ctx, instance);
    let folder = free_folder(&saves, name);
    let dir = saves.join(&folder);
    fsx::rename_retry(inner, &dir).with_ctx(|| format!("Creating the world folder \"{folder}\""))?;
    Ok(World { instance: instance.to_string(), folder, dir })
}

/// To the trash, or for good when `permanent`.
pub fn delete(ctx: &App, w: &World, permanent: bool) -> Result<()> {
    drop(w.lock(ctx)?);
    let gone = if permanent { erase(ctx, w) } else { fsx::trash(&w.dir) };
    gone.with_ctx(|| format!("Deleting the world \"{}\"", w.folder))
}

/// Out of the way first: a world that something still uses cannot be moved, and stays whole instead
/// of losing half of its files.
fn erase(ctx: &App, w: &World) -> Result<()> {
    let staging = Staging::new(&saves_dir(ctx, &w.instance))?;
    let gone = staging.0.join("gone");
    fsx::rename_retry(&w.dir, &gone)?;
    fsx::remove_all(&gone)
}

/// Rename the folder of a world, taking its backups along.
pub fn rename_folder(ctx: &App, w: &World, name: &str) -> Result<World> {
    drop(w.lock(ctx)?);
    let saves = saves_dir(ctx, &w.instance);
    if fsx::sanitize_filename(name) == w.folder {
        return Ok(w.clone());
    }
    let folder = free_folder(&saves, name);
    let next = World { folder: folder.clone(), dir: saves.join(&folder), instance: w.instance.clone() };
    fsx::rename_retry(&w.dir, &next.dir).with_ctx(|| format!("Renaming the folder \"{}\"", w.folder))?;
    move_backups(ctx, w, &next);
    Ok(next)
}

/// Losing the link to old backups is not worth failing a finished move.
fn move_backups(ctx: &App, from: &World, to: &World) {
    let (a, b) = (super::backup::dir(ctx, &from.instance, &from.folder), super::backup::dir(ctx, &to.instance, &to.folder));
    if a.is_dir() && !b.exists() {
        let moved = b.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| fsx::rename_retry(&a, &b));
        if let Err(e) = moved {
            tracing::warn!("backups stay in {}: {e}", a.display());
        }
    }
}

pub fn duplicate(ctx: &App, w: &World, name: Option<&str>, task: &TaskCtx) -> Result<WorldInfo> {
    let _lock = w.lock(ctx)?;
    let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None => format!("{} (copy)", level::info(w).name),
    };
    let staging = Staging::new(&saves_dir(ctx, &w.instance))?;
    let inner = staging.0.join("world");
    copy_tree(&w.dir, &inner, task)?;
    let level = inner.join("level.dat");
    let mut f = NbtFile::load(&level)?;
    if let Some(d) = f.compound_mut()?.compound_mut("Data") {
        d.set("LevelName", name.as_str());
    }
    f.save(&level)?;
    Ok(level::info(&settle(ctx, &w.instance, &staging, &inner, &name)?))
}

/// `dest` is a .zip file, or a folder in which one is created. Returns the file.
pub fn export(ctx: &App, w: &World, dest: &Path, task: &TaskCtx) -> Result<PathBuf> {
    let _lock = w.lock(ctx)?;
    if !dest.is_absolute() {
        return Err(Error::invalid("The destination must be a full path"));
    }
    let file = if dest.is_dir() {
        let folder = free_folder(dest, &format!("{}.zip", w.folder));
        // free_folder numbers after the extension; put it back at the end.
        let name = if folder.ends_with(".zip") { folder } else { format!("{folder}.zip") };
        dest.join(name)
    } else if dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        dest.to_path_buf()
    } else {
        return Err(Error::invalid("The destination must be a folder or a .zip file"));
    };
    zip_world(w, &file, &w.folder, task)?;
    Ok(file)
}

/// Keep the outermost folders that hold a level.dat.
fn world_roots(mut dirs: Vec<String>) -> Vec<String> {
    dirs.sort_by_key(|d| d.matches('/').count());
    let mut out: Vec<String> = vec![];
    for d in dirs {
        if !out.iter().any(|o| d.starts_with(o.as_str())) {
            out.push(d);
        }
    }
    out
}

/// Import every world found in a zip file or a folder, however deeply it is nested.
pub fn import(ctx: &App, instance: &str, source: &Path, name: Option<&str>, task: &TaskCtx) -> Result<Vec<WorldInfo>> {
    if !source.is_absolute() {
        return Err(Error::invalid("The source must be a full path"));
    }
    let none = || {
        Error::not_found(format!("{} does not contain a Minecraft world", source.display()))
            .hint("A world has a file called level.dat. Bedrock Edition worlds (.mcworld) cannot be imported.")
    };
    let saves = saves_dir(ctx, instance);
    let stem = source.file_stem().map_or("World".into(), |s| s.to_string_lossy().into_owned());
    // Prefix inside the source, as "a/b/" or "".
    let prefix = |p: &str| p.strip_suffix("level.dat").filter(|d| d.is_empty() || d.ends_with('/')).map(str::to_string);
    let label = |root: &str| root.trim_end_matches('/').rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(&stem).to_string();
    let mut staged: Vec<(PathBuf, String)> = vec![];
    let staging;

    if source.is_dir() {
        if source.join(STAGING).exists() || saves.starts_with(source) {
            return Err(Error::invalid("Choose the world folder itself, not a folder that contains this instance"));
        }
        let mut found = vec![];
        for e in walkdir::WalkDir::new(source).max_depth(6).into_iter().filter_map(|e| e.ok()) {
            if e.file_name() == "level.dat" && e.file_type().is_file() {
                found.extend(fsx::rel_str(source, e.path()).and_then(|r| prefix(&r)));
            }
        }
        let roots = world_roots(found);
        if roots.is_empty() {
            return Err(none());
        }
        staging = Staging::new(&saves)?;
        let n = roots.len() as f64;
        for (i, root) in roots.iter().enumerate() {
            let dest = staging.0.join(i.to_string());
            copy_tree(&source.join(root), &dest, &task.phase(i as f64 / n, (i + 1) as f64 / n))?;
            staged.push((dest, label(root)));
        }
    } else {
        let mut zip = zipx::open(source).map_err(|e| {
            if e.code == ErrorCode::Corrupt {
                e.hint("Only .zip archives and folders can be imported. Extract other formats first.")
            } else {
                e
            }
        })?;
        let mut found = vec![];
        for i in 0..zip.len() {
            let entry = zip.by_index_raw(i)?;
            found.extend(prefix(&entry.name()?.replace('\\', "/")));
        }
        let roots = world_roots(found);
        if roots.is_empty() {
            return Err(none());
        }
        staging = Staging::new(&saves)?;
        task.total(roots.len() as u64, Unit::Items);
        for (i, root) in roots.iter().enumerate() {
            let dest = staging.0.join(i.to_string());
            zipx::extract_prefix(&mut zip, root, &dest, |rel| !is_transient(rel) && !task.is_cancelled())?;
            task.check()?;
            task.advance(1);
            staged.push((dest, label(root)));
        }
    }

    let single = staged.len() == 1;
    let mut out = vec![];
    for (dir, folder) in staged {
        let level = dir.join("level.dat");
        let mut chosen = folder;
        if let (true, Some(n)) = (single, name.map(str::trim).filter(|n| !n.is_empty())) {
            let mut f = NbtFile::load(&level)?;
            if let Some(d) = f.compound_mut()?.compound_mut("Data") {
                d.set("LevelName", n);
            }
            f.save(&level)?;
            chosen = n.to_string();
        }
        out.push(level::info(&settle(ctx, instance, &staging, &dir, &chosen)?));
    }
    Ok(out)
}

/// Is release `a` newer than release `b`? `None` when either is a snapshot or unknown.
fn is_newer(a: &str, b: &str) -> Option<bool> {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    let (mut a, mut b) = (nums(a)?, nums(b)?);
    a.resize(4, 0);
    b.resize(4, 0);
    Some(a > b)
}

/// Copy or move a world to another instance.
pub fn transfer(ctx: &App, w: &World, to: &str, remove: bool, force: bool, task: &TaskCtx) -> Result<WorldInfo> {
    let target = ctx.instances.find(to)?;
    let lock = w.lock(ctx)?;
    let info = level::info(w);
    if !force
        && let Some(v) = &info.version
        && is_newer(v, &target.mc_version) == Some(true)
    {
        return Err(Error::conflict(format!(
            "\"{}\" was saved with Minecraft {v}, but {} uses {}",
            info.name, target.name, target.mc_version
        ))
        .key("error.worlds.downgrade")
        .hint("Opening a world in an older version usually breaks it. Force the transfer only if you have a backup."));
    }
    if remove && target.id == w.instance {
        return Err(Error::invalid("The world is already in that instance"));
    }
    let saves = saves_dir(ctx, &target.id);
    if remove {
        // The folder cannot be moved on Windows while the lock file is open.
        drop(lock);
        std::fs::create_dir_all(&saves)?;
        let folder = free_folder(&saves, &w.folder);
        let next = World { instance: target.id.clone(), dir: saves.join(&folder), folder };
        // Fails when the instances are on different drives; then it is copied.
        if std::fs::rename(&w.dir, &next.dir).is_ok() {
            move_backups(ctx, w, &next);
            return Ok(level::info(&next));
        }
        let lock = w.lock(ctx)?;
        let next = copy_over(ctx, w, &target.id, task)?;
        drop(lock);
        // The complete copy is in place, so the original does not need the trash.
        erase(ctx, w).with_ctx(|| format!("The world was copied to {}, but the original could not be removed", target.name))?;
        move_backups(ctx, w, &next);
        return Ok(level::info(&next));
    }
    let next = copy_over(ctx, w, &target.id, task)?;
    drop(lock);
    Ok(level::info(&next))
}

fn copy_over(ctx: &App, w: &World, target: &str, task: &TaskCtx) -> Result<World> {
    let staging = Staging::new(&saves_dir(ctx, target))?;
    let inner = staging.0.join("world");
    copy_tree(&w.dir, &inner, task)?;
    settle(ctx, target, &staging, &inner, &w.folder)
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn duplicate_export_import_transfer() {
        let (tmp, ctx, id) = testing::app();
        let t = TaskCtx::silent();
        let w = testing::old_world(&ctx, &id, "w");
        let copy = duplicate(&ctx, &w, None, &t).unwrap();
        assert_eq!((copy.name.as_str(), copy.folder.as_str()), ("My World (copy)", "My World (copy)"));
        assert_eq!(level::info(&w).name, "My World");

        let zip = export(&ctx, &w, tmp.path(), &t).unwrap();
        assert!(zip.ends_with("w.zip"));
        let again = export(&ctx, &w, tmp.path(), &t).unwrap();
        assert!(again != zip && again.extension().unwrap() == "zip");
        let got = import(&ctx, &id, &zip, Some("Imported"), &t).unwrap();
        assert_eq!((got.len(), got[0].name.as_str()), (1, "Imported"));
        let dir = saves_dir(&ctx, &id).join("Imported");
        assert!(dir.join("region/r.0.0.mca").is_file() && !dir.join("session.lock").exists());

        let nested = tmp.path().join("download/some map/v2");
        fsx::copy_dir(&w.dir, &nested.join("The Map")).unwrap();
        fsx::copy_dir(&w.dir, &nested.join("Second")).unwrap();
        let got = import(&ctx, &id, &tmp.path().join("download"), None, &t).unwrap();
        let mut names: Vec<_> = got.iter().map(|w| w.folder.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Second", "The Map"]);
        assert!(import(&ctx, &id, &tmp.path().join("backups"), None, &t).is_err());

        let other = testing::add_instance(&ctx, "Old one", "1.20.4");
        assert_eq!(transfer(&ctx, &w, &other, true, false, &t).unwrap_err().code, ErrorCode::Conflict);
        let moved = transfer(&ctx, &w, &other, true, true, &t).unwrap();
        assert_eq!(moved.instance, other);
        assert!(!w.dir.exists());
        let mut names = std::fs::read_dir(saves_dir(&ctx, &id)).unwrap().flatten().map(|e| e.file_name());
        assert!(!names.any(|n| n.to_string_lossy().starts_with(STAGING)), "nothing half-finished is left");
    }

    #[test]
    fn deleting_for_good_is_a_decision() {
        let (tmp, ctx, id) = testing::app();
        let w = testing::old_world(&ctx, &id, "w");
        fsx::TRASH_REFUSES.lock().push(tmp.path().to_path_buf());
        assert_eq!(delete(&ctx, &w, false).unwrap_err().code, ErrorCode::TrashUnavailable);
        assert!(w.level_file().is_file() && w.dir.join("region/r.0.0.mca").is_file());
        if cfg!(windows) {
            let _open = w.lock(&ctx).unwrap();
            assert!(delete(&ctx, &w, true).is_err() && erase(&ctx, &w).is_err());
            assert!(w.level_file().is_file() && w.dir.join("region/r.0.0.mca").is_file(), "still whole");
        }
        delete(&ctx, &w, true).unwrap();
        assert_eq!(std::fs::read_dir(saves_dir(&ctx, &id)).unwrap().count(), 0);
    }

    #[test]
    fn hostile_zip_writes_nothing_outside() {
        let (tmp, ctx, id) = testing::app();
        let evil = tmp.path().join("evil.zip");
        let mut z = zipx::Writer::create(&evil).unwrap();
        z.add_bytes("w/level.dat", b"x").unwrap();
        z.add_bytes("w/../../../../evil.txt", b"x").unwrap();
        z.finish().unwrap();
        assert!(import(&ctx, &id, &evil, None, &TaskCtx::silent()).is_err());
        assert!(!walkdir::WalkDir::new(tmp.path()).into_iter().flatten().any(|e| e.file_name() == "evil.txt"));
        assert_eq!(std::fs::read_dir(saves_dir(&ctx, &id)).unwrap().count(), 0);
    }

    #[test]
    fn version_order() {
        assert_eq!(is_newer("26.1", "1.21.11"), Some(true));
        assert_eq!(is_newer("1.20", "1.20.0"), Some(false));
        assert_eq!(is_newer("25w14a", "1.21"), None);
    }
}
