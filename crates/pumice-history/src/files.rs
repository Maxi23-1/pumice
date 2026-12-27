//! Files of an instance as `path -> hash`: finding them, hashing only what changed, keeping the
//! bytes in the shared store and putting them back.

use parking_lot::{Mutex, RwLock};
use pumice_base::content::DISABLED;
use pumice_base::prelude::*;
use pumice_base::store::{is_sha1, sha1_file};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Folders of the game directory that make up an instance. Worlds are recorded only on request.
pub const DIRS: &[&str] =
    &["mods", "config", "defaultconfigs", "kubejs", "scripts", "resourcepacks", "shaderpacks", "datapacks", "global_packs", "openloader"];

/// Bytes of one file at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileRef {
    pub sha1: String,
    pub size: u64,
    /// Unix permission bits; absent on Windows.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub mode: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

pub type Tree = BTreeMap<String, FileRef>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Mods,
    Config,
    /// `options.txt` and what OptiFine and Iris keep next to it.
    Options,
    /// The multiplayer list.
    Servers,
    Resourcepacks,
    Shaderpacks,
    Datapacks,
    /// KubeJS, CraftTweaker and similar.
    Scripts,
    World,
    Other,
}

impl FileKind {
    pub fn of(path: &str) -> Self {
        let Some((top, _)) = path.split_once('/') else {
            return if path.starts_with("options") {
                Self::Options
            } else if path.starts_with("servers.dat") {
                Self::Servers
            } else {
                Self::Other
            };
        };
        match top {
            "mods" => Self::Mods,
            "config" | "defaultconfigs" => Self::Config,
            "resourcepacks" => Self::Resourcepacks,
            "shaderpacks" => Self::Shaderpacks,
            "datapacks" | "global_packs" | "openloader" => Self::Datapacks,
            "kubejs" | "scripts" => Self::Scripts,
            "saves" => Self::World,
            _ => Self::Other,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Mods => "mods",
            Self::Config => "config",
            Self::Options => "options",
            Self::Servers => "servers",
            Self::Resourcepacks => "resourcepacks",
            Self::Shaderpacks => "shaderpacks",
            Self::Datapacks => "datapacks",
            Self::Scripts => "scripts",
            Self::World => "world",
            Self::Other => "other",
        }
    }
}

/// The unit in which file lists are saved: a top folder, one world, or the loose files (`.`).
pub fn group_of(path: &str) -> String {
    let mut parts = path.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("saves"), Some(world), Some(_)) => format!("saves/{world}"),
        (Some(top), Some(_), _) => top.to_string(),
        _ => ".".to_string(),
    }
}

/// Archives and pictures that programs replace as a whole and never edit in place. Those can be
/// hard links to the store, so keeping them costs no space.
pub fn immutable(path: &str) -> bool {
    let p = path.strip_suffix(DISABLED).unwrap_or(path).to_ascii_lowercase();
    !p.starts_with("saves/")
        && [".jar", ".zip", ".litemod", ".png", ".jpg", ".litematic", ".schem", ".schematic"].iter().any(|e| p.ends_with(e))
}

/// Path without the suffix of switched-off files.
pub fn base_path(path: &str) -> &str {
    path.strip_suffix(DISABLED).unwrap_or(path)
}

#[derive(Debug, Clone)]
pub struct Stat {
    pub path: String,
    pub size: u64,
    /// Nanoseconds since the epoch.
    pub mtime: i64,
    pub mode: u32,
}

fn nanos(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as i64)
}

fn stat(path: String, m: &std::fs::Metadata) -> Stat {
    #[cfg(unix)]
    let mode = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o777;
    #[cfg(not(unix))]
    let mode = 0;
    Stat { path, size: m.len(), mtime: nanos(m.modified()), mode }
}

fn skipped(name: &str, dir: bool) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with('.') || if dir { n == "cache" || n == "logs" } else { n == "session.lock" || n.ends_with(".tmp") || n.ends_with(".log") }
}

/// Every file below `rel`, which may be a file itself. Links to other folders are not followed.
pub fn walk(game: &Path, rel: &str) -> Result<Vec<Stat>> {
    let root = fsx::safe_join(game, rel)?;
    let mut out = vec![];
    match std::fs::symlink_metadata(&root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e).with_ctx(|| format!("Reading {rel}")),
        Ok(m) if m.is_file() => return Ok(vec![stat(rel.to_string(), &m)]),
        Ok(_) => {}
    }
    let it = walkdir::WalkDir::new(&root).min_depth(1).into_iter();
    for e in it.filter_entry(|e| !skipped(&e.file_name().to_string_lossy(), e.file_type().is_dir())) {
        let e = match e {
            Ok(e) => e,
            // Something was deleted while the folder was being read.
            Err(e) if e.io_error().is_some_and(|i| i.kind() == std::io::ErrorKind::NotFound) => continue,
            Err(e) => return Err(e.into()),
        };
        if !e.file_type().is_file() {
            continue;
        }
        let Some(path) = fsx::rel_str(game, e.path()) else { continue };
        // On Windows this comes with the directory listing; asking for each file would take longer
        // than everything else together.
        #[cfg(windows)]
        if let Ok(m) = e.metadata() {
            out.push(Stat { path, size: m.len(), mtime: nanos(m.modified()), mode: 0 });
        }
        #[cfg(not(windows))]
        if let Ok(m) = std::fs::symlink_metadata(e.path()) {
            out.push(stat(path, &m));
        }
    }
    Ok(out)
}

/// Everything the timeline follows, plus the worlds named in `worlds`.
pub fn walk_tracked(game: &Path, worlds: &[String]) -> Result<Vec<Stat>> {
    let mut out = vec![];
    for e in std::fs::read_dir(game).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && DIRS.contains(&name.as_str()) {
            out.extend(walk(game, &name)?);
        } else if kind.is_file() && (name.starts_with("options") && name.ends_with(".txt") || name == "servers.dat" || name == "hotbar.nbt")
        {
            out.push(stat(name, &e.metadata()?));
        }
    }
    for w in worlds {
        out.extend(walk(game, &format!("saves/{w}"))?);
    }
    Ok(out)
}

/// What is known about a file from the last time it was read.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    size: u64,
    mtime: i64,
    sha1: String,
    /// Milliseconds since the epoch.
    read_at: i64,
}

/// Cache of hashes by path, size and time. Losing it costs time, never correctness.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    files: BTreeMap<String, Known>,
    #[serde(skip)]
    changed: bool,
}

/// A file written this close to the moment it was read may change again without its time moving.
const RACY_MS: i64 = 50;

impl Index {
    pub fn load(file: &Path) -> Self {
        fsx::read_json_opt(file).ok().flatten().unwrap_or_default()
    }

    pub fn save(&mut self, file: &Path) -> Result<()> {
        if self.changed {
            fsx::write_atomic(file, &serde_json::to_vec(self)?)?;
            self.changed = false;
        }
        Ok(())
    }

    fn get(&self, s: &Stat) -> Option<&str> {
        let k = self.files.get(&s.path)?;
        (k.size == s.size && k.mtime == s.mtime && s.mtime / 1_000_000 + RACY_MS < k.read_at).then_some(k.sha1.as_str())
    }

    pub fn put(&mut self, s: &Stat, sha1: &str) {
        self.changed = true;
        self.files.insert(s.path.clone(), Known { size: s.size, mtime: s.mtime, sha1: sha1.to_string(), read_at: now_ms() });
    }

    /// Forget files whose bytes are no longer in the store, so that they are stored again.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let n = self.files.len();
        self.files.retain(|_, k| keep(&k.sha1));
        self.changed |= n != self.files.len();
    }

    /// Forget files that are gone, so that their bytes are not taken for bytes in use.
    pub fn retain_paths(&mut self, keep: impl Fn(&str) -> bool) {
        let n = self.files.len();
        self.files.retain(|p, _| keep(p));
        self.changed |= n != self.files.len();
    }

    /// Hash the files and keep a copy of each in the store. Only new and changed ones are read.
    /// Files that vanish or are locked in the meantime are left out and returned apart.
    pub fn hash(&mut self, ctx: &App, game: &Path, stats: &[Stat]) -> Result<(Tree, Vec<String>)> {
        let mut tree = Tree::new();
        let mut todo = vec![];
        for s in stats {
            match self.get(s) {
                Some(h) => drop(tree.insert(s.path.clone(), FileRef { sha1: h.to_string(), size: s.size, mode: s.mode })),
                None => todo.push(s),
            }
        }
        let mut unread = vec![];
        for (s, r) in todo.iter().zip(parallel(&todo, |s| {
            if let Some(old) = self.files.get(&s.path).filter(|_| immutable(&s.path)) {
                heal(ctx, &old.sha1, old.size, s);
            }
            keep(ctx, &fsx::safe_join(game, &s.path)?, &s.path)
        })) {
            match r {
                Ok((sha1, size)) => {
                    // The size read, in case the file grew after it was listed.
                    self.put(&Stat { size, ..(*s).clone() }, &sha1);
                    tree.insert(s.path.clone(), FileRef { sha1, size, mode: s.mode });
                }
                Err(e) if e.code == ErrorCode::NotFound => {}
                Err(e) => {
                    tracing::warn!("{} could not be recorded: {e}", s.path);
                    unread.push(s.path.clone());
                }
            }
        }
        Ok((tree, unread))
    }
}

/// Run `f` on a few threads. Results are in the order of the input.
pub fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(6).min(items.len());
    if threads < 2 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { return };
                    let r = f(item);
                    out.lock().push((i, r));
                }
            });
        }
    });
    let mut out = out.into_inner();
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// Held for reading while objects are added and not yet referenced, for writing while collecting.
#[derive(Default)]
pub struct StoreGate(pub RwLock<()>);

const SMALL: u64 = 4 * 1024 * 1024;

/// Put a file in the store and return `(sha1, size)`.
pub fn keep(ctx: &App, file: &Path, rel: &str) -> Result<(String, u64)> {
    let len = std::fs::metadata(file)?.len();
    if len <= SMALL {
        let bytes = std::fs::read(file)?;
        let sha1 = keep_bytes(ctx, &bytes)?;
        return Ok((sha1, bytes.len() as u64));
    }
    let (sha1, size) = sha1_file(file)?;
    let dest = ctx.store.path(&sha1);
    if dest.exists() {
        return Ok((sha1, size));
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if immutable(rel) && std::fs::hard_link(file, &dest).is_ok() {
        return Ok((sha1, size));
    }
    ctx.store.put_file(file)
}

/// Like `ObjectStore::put_bytes` without a flush per file: a config folder has thousands of them,
/// and every object is checked before it is used again.
pub fn keep_bytes(ctx: &App, bytes: &[u8]) -> Result<String> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let sha1: String = Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    let dest = ctx.store.path(&sha1);
    if !dest.exists() {
        let dir = dest.parent().ctx("The store has no folder")?;
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join(format!(".{sha1}.{}-h{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&tmp, bytes)?;
        if let Err(e) = fsx::rename_retry(&tmp, &dest) {
            let _ = std::fs::remove_file(&tmp);
            // Another thread stored the same bytes first.
            if !dest.exists() {
                return Err(e.into());
            }
        }
    }
    Ok(sha1)
}

/// A program wrote into a hard-linked archive instead of replacing it, so the stored object has
/// changed too. Remove it: a missing object is reported, a wrong one would be handed out.
fn heal(ctx: &App, sha1: &str, size: u64, now: &Stat) {
    let obj = ctx.store.path(sha1);
    let Ok(m) = std::fs::metadata(&obj) else { return };
    let suspicious = m.len() != size || stat(String::new(), &m).mtime == now.mtime;
    if suspicious && sha1_file(&obj).is_ok_and(|(h, _)| h != sha1) {
        tracing::warn!("object {sha1} was changed through {}", now.path);
        let _ = std::fs::remove_file(&obj);
    }
}

/// Files of `wanted` whose bytes are gone or damaged.
pub fn missing<'a>(ctx: &App, wanted: &[(&'a String, &'a FileRef)]) -> Vec<&'a String> {
    let bad = parallel(wanted, |(_, r)| !is_sha1(&r.sha1) || !sha1_file(&ctx.store.path(&r.sha1)).is_ok_and(|(h, _)| h == r.sha1));
    wanted.iter().zip(bad).filter(|(_, bad)| *bad).map(|((p, _), _)| *p).collect()
}

/// Put an object at `rel`. The old file stays until the new one is complete.
pub fn place(ctx: &App, game: &Path, rel: &str, r: &FileRef) -> Result<Stat> {
    let dest = fsx::safe_join(game, rel)?;
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dest.with_file_name(format!(".{name}.pumice"));
    if immutable(rel) {
        ctx.store.link(&r.sha1, &tmp)?;
    } else {
        ctx.store.copy_out(&r.sha1, &tmp)?;
    }
    #[cfg(unix)]
    if r.mode != 0 && !immutable(rel) {
        std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(r.mode))?;
    }
    if let Err(e) = fsx::rename_retry(&tmp, &dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(in_use(e, rel));
    }
    if tmp.exists() {
        // Renaming one hard link over another of the same file leaves both.
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(stat(rel.to_string(), &std::fs::metadata(&dest)?))
}

/// Remove a file, and the folders it leaves empty. Callers have its bytes in the store.
pub fn take_away(game: &Path, rel: &str) -> Result<()> {
    let file = fsx::safe_join(game, rel)?;
    if file.is_dir() {
        // Something else has taken the name since.
        return Ok(());
    }
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(in_use(e, rel)),
        _ => {}
    }
    let mut dir = file.parent();
    while let Some(d) = dir {
        // The top folders stay: the game expects them. `remove_dir` refuses folders with content.
        if d.parent() == Some(game) || d == game || std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
    Ok(())
}

fn in_use(e: std::io::Error, path: &str) -> Error {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return Error::conflict(format!("{path} is in use")).hint("Close the game and try again.");
    }
    Error::from(e).context(format!("Writing {path}"))
}

/// `*` within a folder, `**` across folders, `?` one character. A pattern without any of them is a
/// file, or a folder with everything in it. Letter case does not matter.
pub fn glob(pattern: &str, path: &str) -> bool {
    let (pat, path) = (pattern.trim_matches('/').to_lowercase(), path.to_lowercase());
    if !pat.contains(['*', '?']) {
        return path == pat || path.strip_prefix(&pat).is_some_and(|r| r.starts_with('/'));
    }
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p {
            [] => s.is_empty(),
            [b'*', b'*', b'/', rest @ ..] => go(rest, s) || (0..s.len()).any(|i| s[i] == b'/' && go(rest, &s[i + 1..])),
            [b'*', b'*', rest @ ..] => (0..=s.len()).any(|i| go(rest, &s[i..])),
            [b'*', rest @ ..] => {
                let end = s.iter().position(|c| *c == b'/').unwrap_or(s.len());
                (0..=end).any(|i| go(rest, &s[i..]))
            }
            [b'?', rest @ ..] => s.first().is_some_and(|c| *c != b'/') && go(rest, &s[1..]),
            [c, rest @ ..] => s.first() == Some(c) && go(rest, &s[1..]),
        }
    }
    go(pat.as_bytes(), path.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("config/*.toml", "config/A.toml") && !glob("config/*.toml", "config/x/a.toml"));
        assert!(glob("config/**/*.json", "config/a.json") && glob("config/**/*.json", "config/x/y/a.json"));
        assert!(glob("config/iris", "config/iris/a") && !glob("config/iris", "config/iris.properties"));
        assert!(glob("config/**", "config/a/b") && glob("mods/s?dium*", "mods/sodium-1.jar"));
    }

    #[test]
    fn a_jar_edited_in_place_does_not_poison_the_store() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let game = d.path().join("g");
        std::fs::create_dir_all(game.join("mods")).unwrap();
        let jar = game.join("mods/a.jar");
        std::fs::write(&jar, vec![1u8; SMALL as usize + 1]).unwrap();
        let mut ix = Index::default();
        let (t, _) = ix.hash(&ctx, &game, &walk(&game, "mods").unwrap()).unwrap();
        let old = t["mods/a.jar"].sha1.clone();
        assert!(ctx.store.has(&old));
        std::thread::sleep(std::time::Duration::from_millis(20));
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(&jar).unwrap().write_all(b"more").unwrap();
        let (t, _) = ix.hash(&ctx, &game, &walk(&game, "mods").unwrap()).unwrap();
        assert_ne!(t["mods/a.jar"].sha1, old);
        assert!(!ctx.store.has(&old), "the changed object must not stay under its old name");
    }

    #[test]
    fn parallel_keeps_order() {
        let v: Vec<usize> = (0..500).collect();
        assert_eq!(parallel(&v, |i| i * 2), v.iter().map(|i| i * 2).collect::<Vec<_>>());
    }
}
