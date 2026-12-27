//! Where pictures come from: client jars and mods that are already on this computer.

use super::model::Files;
use parking_lot::Mutex;
use pumice_base::content::{ContentKind, ContentLock};
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Open archives keep a list of all their files in memory, so they are closed when nobody looks.
const IDLE: Duration = Duration::from_secs(60);
const MAX_OPEN: usize = 12;

/// A client jar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jar {
    pub version: String,
    pub path: PathBuf,
    /// It belongs to another launcher.
    pub elsewhere: bool,
}

/// Folders in which other launchers keep `<version>/<version>.jar`.
#[cfg(not(test))]
fn other_launchers() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let (data, minecraft) = if cfg!(windows) {
        (var("APPDATA"), ".minecraft")
    } else if cfg!(target_os = "macos") {
        (var("HOME").map(|h| h.join("Library/Application Support")), "minecraft")
    } else {
        (var("HOME").map(|h| h.join(".local/share")), "../../.minecraft")
    };
    data.map(|d| vec![d.join(minecraft).join("versions"), d.join("ModrinthApp/meta/versions")]).unwrap_or_default()
}
#[cfg(test)]
fn other_launchers() -> Vec<PathBuf> {
    vec![]
}

/// Every client jar on this computer, those of Pumice first. `order` is the list of all versions,
/// newest first; without it the file written last counts as the newest.
pub fn all(ctx: &Ctx, order: Option<&crate::meta::Manifest>) -> Vec<Jar> {
    let folder = ctx.paths.versions();
    let mut out: Vec<Jar> = crate::versions::installed(ctx)
        .into_iter()
        .map(|v| Jar { path: folder.join(&v).join(format!("{v}.jar")), version: v, elsewhere: false })
        .collect();
    let known = |v: &str| order.is_none_or(|m| m.find(v).is_some());
    for dir in other_launchers() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            // Folders are called `1.21.1` or `1.21.1-21.1.242`, where the second part is the loader.
            let version = [name.as_str(), name.split('-').next().unwrap_or("")].into_iter().find(|v| known(v));
            let path = e.path().join(format!("{name}.jar"));
            // Loaders leave jars there that only hold a few classes.
            let whole = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() > 2_000_000);
            if let Some(v) =
                version.filter(|v| whole && v.starts_with(|c: char| c.is_ascii_digit()) && !out.iter().any(|j| j.version == **v))
            {
                out.push(Jar { version: v.to_string(), path, elsewhere: true });
            }
        }
    }
    let place = |j: &Jar| order.and_then(|m| m.versions.iter().position(|v| v.id == j.version)).unwrap_or(usize::MAX);
    out.sort_by_cached_key(|j| (place(j), std::cmp::Reverse(fsx::mtime_ms(&j.path))));
    out
}

/// An open jar or zip.
pub struct Archive {
    pub path: PathBuf,
    zip: Mutex<FileArchive>,
}

impl Archive {
    /// Names of all files inside.
    pub fn names(&self) -> Vec<String> {
        self.zip.lock().file_names().filter_map(|n| n.ok().map(|n| n.to_string())).filter(|n| !n.ends_with('/')).collect()
    }
}

impl Files for Archive {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        zipx::read_entry(&mut self.zip.lock(), path).ok().flatten()
    }
}

struct Open {
    archive: Arc<Archive>,
    stamp: Option<i64>,
    used: Instant,
}

/// Which mod files hold the assets of a namespace, by instance.
type Owners = HashMap<String, (Option<i64>, Arc<HashMap<String, Vec<PathBuf>>>)>;

#[derive(Default)]
struct State {
    open: Mutex<Vec<Open>>,
    owners: Mutex<Owners>,
    sweeping: std::sync::atomic::AtomicBool,
}

/// Open an archive, or use it again. Blocking.
pub fn open(ctx: &Ctx, path: &Path) -> Result<Arc<Archive>> {
    let state = ctx.ext::<State>();
    let stamp = fsx::mtime_ms(path);
    let mut list = state.open.lock();
    list.retain(|o| o.archive.path != path || o.stamp == stamp);
    if let Some(o) = list.iter_mut().find(|o| o.archive.path == path) {
        o.used = Instant::now();
        return Ok(o.archive.clone());
    }
    let archive = Arc::new(Archive { path: path.to_path_buf(), zip: Mutex::new(zipx::open(path)?) });
    if list.len() >= MAX_OPEN
        && let Some(oldest) = list.iter().enumerate().min_by_key(|(_, o)| o.used).map(|(i, _)| i)
    {
        list.swap_remove(oldest);
    }
    list.push(Open { archive: archive.clone(), stamp, used: Instant::now() });
    drop(list);
    sweep(&state);
    Ok(archive)
}

fn sweep(state: &Arc<State>) {
    use std::sync::atomic::Ordering::Relaxed;
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    if state.sweeping.swap(true, Relaxed) {
        return;
    }
    let weak = Arc::downgrade(state);
    runtime.spawn(async move {
        loop {
            tokio::time::sleep(IDLE / 2).await;
            let Some(state) = weak.upgrade() else { return };
            let mut list = state.open.lock();
            list.retain(|o| o.used.elapsed() < IDLE);
            if list.is_empty() {
                state.sweeping.store(false, Relaxed);
                return;
            }
        }
    });
}

/// The files of one game version together with the mods of an instance.
pub struct GameFiles {
    ctx: Ctx,
    pub jar: Arc<Archive>,
    pub instance: Option<String>,
}

impl GameFiles {
    pub fn open(ctx: &Ctx, jar: &Path, instance: Option<&str>) -> Result<Self> {
        Ok(Self { ctx: ctx.clone(), jar: open(ctx, jar)?, instance: instance.map(str::to_owned) })
    }
}

impl Files for GameFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let ns = path.strip_prefix("assets/")?.split('/').next()?;
        if ns == "minecraft" {
            return self.jar.read(path);
        }
        owners(&self.ctx, self.instance.as_deref()?, ns).iter().find_map(|p| open(&self.ctx, p).ok()?.read(path))
    }
}

/// Mod files that bring assets of a namespace. Usually it is the id of the mod, which the content
/// list knows; only for others every mod is looked at once.
fn owners(ctx: &Ctx, instance: &str, ns: &str) -> Vec<PathBuf> {
    let game = ctx.paths.game_dir(instance);
    let lock = ContentLock::load(ctx, instance).unwrap_or_default();
    let mods = || lock.entries.iter().filter(|e| e.kind == ContentKind::Mod && e.enabled);
    let file = |path: &str| fsx::safe_join(&game, path).ok();
    let named: Vec<PathBuf> = mods().filter(|e| e.mod_ids.iter().any(|m| m == ns)).filter_map(|e| file(&e.path)).collect();
    if !named.is_empty() {
        return named;
    }
    let state = ctx.ext::<State>();
    let stamp = fsx::mtime_ms(&game.join("mods"));
    let mut known = state.owners.lock();
    let hit = known.get(instance).filter(|(s, _)| *s == stamp).map(|(_, m)| m.clone());
    let map = hit.unwrap_or_else(|| {
        let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for path in mods().filter_map(|e| file(&e.path)) {
            let Ok(zip) = zipx::open(&path) else { continue };
            let space = |n: &str| Some(n.strip_prefix("assets/")?.split_once('/')?.0.to_string());
            let mut spaces: Vec<String> = zip.file_names().filter_map(|n| space(&n.ok()?)).collect();
            spaces.sort_unstable();
            spaces.dedup();
            for s in spaces {
                map.entry(s).or_default().push(path.clone());
            }
        }
        let map = Arc::new(map);
        known.insert(instance.to_string(), (stamp, map.clone()));
        map
    });
    map.get(ns).cloned().unwrap_or_default()
}
