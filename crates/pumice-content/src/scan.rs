//! Keeping `content.json` true: files come and go behind the launcher's back.

use crate::model::PerformanceImpact;
use crate::modfile::{self, ModFile, PackMeta};
use crate::state::{Seen, State};
use crate::{curated, icons};
use pumice_base::content::{ContentEntry, ContentKind, ContentLock, DISABLED, Side};
use pumice_base::prelude::*;
use pumice_base::store;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Reconcile content.json with what is really on disk and return it. Only files that are new or
/// changed since the last call are read.
pub async fn scan(ctx: &Ctx, instance: &str) -> Result<ContentLock> {
    let inst = ctx.instances.find(instance)?;
    let _guard = ctx.ext::<State>().guard(&inst.id).await;
    scan_held(ctx, &inst.id).await
}

/// The same, for callers that already hold the instance.
pub(crate) async fn scan_held(ctx: &Ctx, id: &str) -> Result<ContentLock> {
    let (c, id) = (ctx.clone(), id.to_string());
    fsx::blocking(move || scan_now(&c, &id)).await
}

struct Found {
    path: String,
    enabled: bool,
    kind: ContentKind,
    disk: PathBuf,
    size: u64,
    mtime: i64,
    dir: bool,
}

fn suits(kind: ContentKind, name: &str, dir: bool, path: &Path) -> bool {
    let lower = name.to_ascii_lowercase();
    match kind {
        ContentKind::Mod => !dir && [".jar", ".litemod", ".zip"].iter().any(|e| lower.ends_with(e)),
        ContentKind::Plugin => !dir && lower.ends_with(".jar"),
        ContentKind::Shaderpack => {
            if dir {
                path.join("shaders").is_dir()
            } else {
                lower.ends_with(".zip")
            }
        }
        _ => {
            if dir {
                path.join("pack.mcmeta").is_file()
            } else {
                lower.ends_with(".zip") || lower.ends_with(".jar")
            }
        }
    }
}

fn walk(game: &Path, mc_version: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let versioned = format!("mods/{mc_version}");
    for (folder, kind) in [
        ("mods", ContentKind::Mod),
        // Forge up to 1.12 also reads a folder per game version.
        (versioned.as_str(), ContentKind::Mod),
        ("resourcepacks", ContentKind::Resourcepack),
        ("shaderpacks", ContentKind::Shaderpack),
        ("datapacks", ContentKind::Datapack),
        ("plugins", ContentKind::Plugin),
    ] {
        let Ok(dir) = std::fs::read_dir(game.join(folder)) else { continue };
        for e in dir.flatten() {
            let Ok(file) = e.file_name().into_string() else { continue };
            // On Windows this comes with the listing and costs nothing; links need the slow way.
            let Ok(meta) = e.metadata().and_then(|m| if m.is_symlink() { std::fs::metadata(e.path()) } else { Ok(m) }) else { continue };
            let name = file.strip_suffix(DISABLED).unwrap_or(&file);
            if name.starts_with('.') || !suits(kind, name, meta.is_dir(), &e.path()) {
                continue;
            }
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
            out.push(Found {
                path: format!("{folder}/{name}"),
                enabled: name.len() == file.len(),
                kind,
                disk: e.path(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                mtime,
                dir: meta.is_dir(),
            });
        }
    }
    // When a file exists both on and off, the one the game loads counts.
    out.sort_by(|a, b| a.path.cmp(&b.path).then(b.enabled.cmp(&a.enabled)));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

fn scan_now(ctx: &Ctx, id: &str) -> Result<ContentLock> {
    let state = ctx.ext::<State>();
    state.ready(ctx)?;
    let inst = ctx.instances.get(id)?;
    let game = ctx.paths.game_dir(id);
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    let old = ContentLock::load(ctx, id)?;
    let found = walk(&game, &inst.mc_version);
    let seen = state.seen(ctx, id)?;

    let known = |f: &Found| seen.get(&f.path).filter(|s| s.size == f.size && s.mtime == f.mtime).cloned();
    let mut now: HashMap<String, Seen> = found.iter().filter_map(|f| Some((f.path.clone(), known(f)?))).collect();
    let todo: Vec<&Found> = found.iter().filter(|f| !now.contains_key(&f.path)).collect();
    let mut fresh: HashMap<String, Arc<ModFile>> = HashMap::new();
    if !todo.is_empty() {
        let mut new = Vec::new();
        for (f, seen, meta) in read_all(ctx, &state, &todo) {
            if let Some(m) = meta {
                new.push((seen.key.clone(), m));
            }
            now.insert(f.path.clone(), seen);
        }
        state.put_metas(ctx, &new)?;
        fresh.extend(new);
    }

    let mut by_path: HashMap<&str, &ContentEntry> = old.entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let mut entries = Vec::with_capacity(found.len());
    let mut strangers = Vec::new();
    for f in &found {
        let Some(s) = now.get(&f.path) else {
            // Locked by another program right now. Do not forget what we know about it.
            entries.extend(by_path.remove(f.path.as_str()).cloned());
            continue;
        };
        let sha1 = if f.dir { "" } else { s.key.as_str() };
        match by_path.remove(f.path.as_str()) {
            Some(e) if e.sha1.eq_ignore_ascii_case(sha1) => {
                entries.push(ContentEntry { enabled: f.enabled, size: if f.dir { e.size } else { f.size }, ..e.clone() })
            }
            other => strangers.push((f, s, sha1, other)),
        }
    }
    for (f, s, sha1, replaced) in strangers {
        // The same bytes under a new name: it was renamed, so keep what we know about it.
        let moved = (!sha1.is_empty()).then(|| by_path.values().find(|e| e.sha1 == sha1).copied()).flatten();
        if let Some(e) = moved {
            by_path.remove(e.path.as_str());
            entries.push(ContentEntry { path: f.path.clone(), enabled: f.enabled, ..e.clone() });
            continue;
        }
        let meta = match fresh.get(&s.key) {
            Some(m) => Some(m.clone()),
            None => state.meta(ctx, &s.key)?,
        };
        let mut e = entry_from(&f.path, f.kind, meta.as_deref(), loader);
        e.enabled = f.enabled;
        e.size = if f.dir { fsx::dir_size(&f.disk) } else { f.size };
        e.sha1 = sha1.to_string();
        e.added_at = f.mtime;
        if let Some(r) = replaced {
            (e.pinned, e.dependency, e.from_pack) = (r.pinned, r.dependency, r.from_pack);
        }
        entries.push(e);
    }
    // Entries outside the scanned folders (worlds, sub-folders) stay while their file does.
    for e in by_path.into_values() {
        let on = game.join(&e.path).exists();
        if on || game.join(format!("{}{DISABLED}", e.path)).exists() {
            // A scanned folder that no longer lists it means the file is of the wrong type now.
            if !found.iter().any(|f| f.path == e.path) {
                entries.push(ContentEntry { enabled: on, ..e.clone() });
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    state.set_seen(ctx, id, now)?;
    let mut lock = ContentLock { version: 1, entries };
    // Saving emits an event, so save only when there is news.
    if lock.entries != old.entries {
        lock.save(ctx, id)?;
    }
    Ok(lock)
}

/// Hash and inspect with a few threads. Unreadable files (being copied, locked) are left for the
/// next scan.
fn read_all<'a>(ctx: &Ctx, state: &State, todo: &[&'a Found]) -> Vec<(&'a Found, Seen, Option<Arc<ModFile>>)> {
    let next = AtomicUsize::new(0);
    let out = parking_lot::Mutex::new(Vec::with_capacity(todo.len()));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(todo.len());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(f) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let key = if f.dir {
                        format!("dir:{}:{}", f.disk.display(), f.mtime)
                    } else {
                        match store::sha1_file(&f.disk) {
                            Ok((h, _)) => h,
                            Err(e) => {
                                tracing::warn!(file = f.path, "skipped for now: {e}");
                                continue;
                            }
                        }
                    };
                    let meta = match state.meta(ctx, &key) {
                        Ok(Some(_)) => None,
                        _ => Some(Arc::new(
                            modfile::inspect(&f.disk)
                                .unwrap_or_else(|e| ModFile { warnings: vec![format!("The file is damaged: {e}")], ..Default::default() }),
                        )),
                    };
                    // The picture is read again when it is asked for.
                    let meta = meta.map(|m| Arc::new(ModFile { icon: None, ..Arc::unwrap_or_clone(m) }));
                    out.lock().push((*f, Seen { size: f.size, mtime: f.mtime, key }, meta));
                }
            });
        }
    });
    out.into_inner()
}

/// Describe a file from its own metadata.
pub fn entry_from(path: &str, kind: ContentKind, meta: Option<&ModFile>, loader: Option<&str>) -> ContentEntry {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let mods = meta.map(|m| m.mods_for(loader)).unwrap_or_default();
    let first = mods.first();
    let mut mod_ids: Vec<String> = Vec::new();
    for m in &mods {
        if !mod_ids.contains(&m.id) {
            mod_ids.push(m.id.clone());
        }
    }
    ContentEntry {
        path: path.to_string(),
        kind,
        enabled: true,
        name: first.map(|m| m.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| stem.to_string()),
        version: first.map(|m| m.version.clone()).unwrap_or_default(),
        size: 0,
        sha1: String::new(),
        sha512: None,
        origin: None,
        mod_ids,
        authors: first.map(|m| m.authors.clone()).unwrap_or_default(),
        icon: None,
        side: first.map(|m| m.side).unwrap_or(match kind {
            ContentKind::Shaderpack | ContentKind::Resourcepack => Side::Client,
            ContentKind::Plugin => Side::Server,
            _ => Side::Both,
        }),
        pinned: false,
        dependency: false,
        from_pack: false,
        added_at: now_ms(),
    }
}

// ---------------------------------------------------------------- content.list

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListParams {
    pub instance: String,
    /// Leave out for everything.
    #[serde(default)]
    pub kind: Option<ContentKind>,
}

/// An installed file with what can be derived from it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContentItem {
    pub entry: ContentEntry,
    /// Asset path of the picture, when there is one.
    pub icon_url: Option<String>,
    pub description: String,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub issues: Option<String>,
    /// Loaders the file is made for.
    pub loaders: Vec<String>,
    /// False when the instance's loader cannot run it. Null when there is no way to know.
    pub supported: Option<bool>,
    /// Mods bundled inside.
    pub nested: u32,
    pub pack: Option<PackMeta>,
    pub performance: Option<PerformanceImpact>,
    /// Problems with the file itself.
    pub warnings: Vec<String>,
}

pub async fn list(ctx: &Ctx, p: ListParams) -> Result<Vec<ContentItem>> {
    let inst = ctx.instances.find(&p.instance)?;
    let lock = scan(ctx, &inst.id).await?;
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let state = ctx.ext::<State>();
        let seen = state.seen(&ctx, &inst.id)?;
        let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
        let entries: Vec<_> = lock.entries.into_iter().filter(|e| p.kind.is_none_or(|k| k == e.kind)).collect();
        let key = |e: &ContentEntry| seen.get(&e.path).map(|s| s.key.clone()).unwrap_or_else(|| e.sha1.clone());
        let keys: Vec<_> = entries.iter().map(key).collect();
        let metas = state.metas(&ctx, keys.iter().map(String::as_str))?;
        Ok(entries.into_iter().zip(keys).map(|(e, k)| item(&inst.id, e, metas.get(&k).map(|m| &**m), loader)).collect())
    })
    .await
}

fn item(instance: &str, entry: ContentEntry, meta: Option<&ModFile>, loader: Option<&str>) -> ContentItem {
    let main = meta.and_then(|m| m.primary(loader));
    let own_icon = meta.is_some_and(|m| m.icon_path.is_some()) && !entry.sha1.is_empty();
    let icon_url =
        if own_icon { Some(icons::local_url(instance, &entry.sha1)) } else { entry.icon.as_deref().map(|u| icons::remote_url(u, 96)) };
    ContentItem {
        icon_url,
        description: main.map(|m| m.description.clone()).or_else(|| Some(meta?.pack.as_ref()?.description.clone())).unwrap_or_default(),
        license: main.and_then(|m| m.license.clone()),
        homepage: main.and_then(|m| m.homepage.clone()),
        issues: main.and_then(|m| m.issues.clone()),
        loaders: meta.map(|m| m.loaders()).unwrap_or_default(),
        supported: match (entry.kind, loader, meta) {
            (ContentKind::Mod, Some(l), Some(m)) => m.runs_on(l),
            (ContentKind::Mod, None, _) => Some(false),
            _ => None,
        },
        nested: meta.map_or(0, |m| m.nested.len() as u32),
        pack: meta.and_then(|m| m.pack.clone()),
        performance: entry.mod_ids.iter().find_map(|i| curated::impact(i)),
        warnings: meta.map(|m| m.warnings.clone()).unwrap_or_default(),
        entry,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::modfile::tests::jar;
    use pumice_base::content::Origin;
    use pumice_base::instance::{Loader, LoaderKind};

    pub fn app(dir: &Path, loader: Option<LoaderKind>) -> Ctx {
        let ctx = App::for_tests(dir);
        let loader = loader.map(|kind| Loader { kind, version: "0.16.0".into() });
        ctx.instances.create(Instance::new("i".into(), "I".into(), "1.20.1".into(), loader)).unwrap();
        ctx
    }

    pub fn fabric_jar(path: &Path, id: &str, version: &str, extra: &str) {
        let json = format!(r#"{{"schemaVersion":1,"id":"{id}","version":"{version}","name":"{id} name"{extra}}}"#);
        jar(path, &[("fabric.mod.json", json.as_bytes())]);
    }

    #[tokio::test]
    async fn incremental() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        fabric_jar(&mods.join("a.jar"), "a", "1", "");
        fabric_jar(&mods.join("b.jar.disabled"), "b", "1", "");
        std::fs::write(mods.join("notes.txt"), "x").unwrap();
        std::fs::write(mods.join("broken.jar"), "x").unwrap();
        std::fs::create_dir_all(ctx.paths.game_dir("i").join("shaderpacks/S/shaders")).unwrap();
        std::fs::create_dir_all(ctx.paths.game_dir("i").join("shaderpacks/not one")).unwrap();

        let l = scan(&ctx, "i").await.unwrap();
        let paths: Vec<_> = l.entries.iter().map(|e| (e.path.as_str(), e.enabled)).collect();
        assert_eq!(paths, [("mods/a.jar", true), ("mods/b.jar", false), ("mods/broken.jar", true), ("shaderpacks/S", true)]);
        assert_eq!(l.entries[0].mod_ids, ["a"]);
        assert_eq!(l.entries[2].name, "broken");

        // Nothing changed: no write, no event.
        let mut rx = ctx.events.subscribe();
        scan(&ctx, "i").await.unwrap();
        assert!(rx.try_recv().is_err());

        // Known facts survive a rename and a switch-off, but not a change of content.
        let mut lock = ContentLock::load(&ctx, "i").unwrap();
        lock.entries[0].origin =
            Some(Origin { provider: "x".into(), project_id: "p".into(), version_id: "v".into(), slug: None, url: None });
        lock.entries[0].pinned = true;
        lock.save(&ctx, "i").unwrap();
        std::fs::rename(mods.join("a.jar"), mods.join("renamed.jar.disabled")).unwrap();
        let l = scan(&ctx, "i").await.unwrap();
        let e = l.get("mods/renamed.jar").unwrap();
        assert!(e.origin.is_some() && !e.enabled && e.pinned);
        assert!(l.get("mods/a.jar").is_none());
        std::fs::remove_file(mods.join("renamed.jar.disabled")).unwrap();
        fabric_jar(&mods.join("renamed.jar"), "other", "2.0.0", "");
        let l = scan(&ctx, "i").await.unwrap();
        let e = l.get("mods/renamed.jar").unwrap();
        assert!(e.origin.is_none() && e.enabled && e.pinned);
        assert_eq!(e.version, "2.0.0");

        // A new process starts from the database.
        let fresh = App::for_tests(dir.path());
        assert_eq!(scan(&fresh, "i").await.unwrap(), l);
        let items = list(&fresh, ListParams { instance: "I".into(), kind: Some(ContentKind::Mod) }).await.unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[2].supported, Some(true));
        assert!(!items[1].warnings.is_empty());
    }

    #[tokio::test]
    async fn a_newer_reader_looks_at_old_files_again() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        fabric_jar(&ctx.paths.game_dir("i").join("mods/a.jar"), "a", "1.0", "");
        scan(&ctx, "i").await.unwrap();
        ctx.db.with(|c| Ok(c.execute("UPDATE content_meta SET reader = reader - 1", [])?)).unwrap();
        drop(ctx);
        let ctx = App::for_tests(dir.path());
        let lock = scan(&ctx, "i").await.unwrap();
        assert!(ctx.ext::<State>().meta(&ctx, &lock.entries[0].sha1).unwrap().is_some_and(|m| m.mods[0].id == "a"));
    }

    #[tokio::test]
    async fn two_hundred_mods_are_quick() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        for i in 0..200 {
            fabric_jar(&mods.join(format!("m{i:03}.jar")), &format!("m{i}"), "1.0", r#","depends":{"minecraft":">=1.20"}"#);
        }
        let p = || ListParams { instance: "i".into(), kind: None };
        assert_eq!(list(&ctx, p()).await.unwrap().len(), 200);
        let t = std::time::Instant::now();
        assert_eq!(list(&ctx, p()).await.unwrap().len(), 200);
        let warm = t.elapsed();
        eprintln!("warm list of 200 mods: {warm:?}");
        assert!(warm.as_millis() < 250, "{warm:?} is not a cached answer");
    }
}
