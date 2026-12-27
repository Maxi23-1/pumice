//! Putting files into an instance: download into the store, check, link, write the lock file.

use crate::compat::Candidate;
use crate::model::*;
use crate::modfile::{self, ModFile};
use crate::scan::{entry_from, scan_held};
use crate::source::{self, check_hosts};
use crate::state::{Seen, State};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use pumice_base::content::{ContentEntry, ContentKind, ContentLock, DISABLED, Origin};
use pumice_base::hooks;
use pumice_base::instance::GameKind;
use pumice_base::net::{Download, Hash, hash_file};
use pumice_base::prelude::*;
use pumice_base::store::{is_sha1, sha1_file};
use std::collections::HashMap;

/// One exact version of a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
}

/// A version on its way into an instance.
#[derive(Debug, Clone)]
pub struct Item {
    pub version: Version,
    /// Used when the file itself gives no hint.
    pub kind: Option<ContentKind>,
    pub title: Option<String>,
    pub slug: Option<String>,
    pub icon: Option<String>,
    /// Brought in only because something else needs it.
    pub dependency: bool,
    /// Path of the entry it takes the place of.
    pub replaces: Option<String>,
}

impl Item {
    pub(crate) fn new(version: Version, card: Option<&SearchHit>) -> Self {
        // CurseForge only lets us keep ids, so its titles and pictures are not written down.
        let keep = version.provider != crate::curseforge::ID;
        Self {
            kind: card.map(|c| c.kind),
            title: card.filter(|_| keep).map(|c| c.title.clone()),
            slug: card.map(|c| c.slug.clone()),
            icon: card.filter(|_| keep).and_then(|c| c.icon_url.clone()),
            version,
            dependency: false,
            replaces: None,
        }
    }

    pub fn with_card(version: Version, card: &SearchHit) -> Self {
        Self::new(version, Some(card))
    }
}

/// Download into the store, link into the instance, update content.json. No dependency resolution.
///
/// An older version of the same project is replaced and its state (switched off, pinned) kept.
/// Does not call `hooks::before_change`: that belongs to the user action this is a part of.
pub async fn install_exact(ctx: &Ctx, instance: &str, picks: Vec<Pick>, task: &TaskCtx) -> Result<Vec<ContentEntry>> {
    let inst = ctx.instances.find(instance)?;
    let items = lookup(ctx, &picks).await?;
    apply(ctx, &inst.id, items, task).await
}

/// Fetch the versions of the picks and what is needed to describe them, one request per provider.
pub(crate) async fn lookup(ctx: &Ctx, picks: &[Pick]) -> Result<Vec<Item>> {
    let mut by_provider: HashMap<&str, Vec<&Pick>> = HashMap::new();
    for p in picks {
        by_provider.entry(&p.provider).or_default().push(p);
    }
    let mut found: HashMap<(String, String), Item> = HashMap::new();
    for (provider, list) in by_provider {
        let s = source::get(ctx, provider)?;
        let ids: Vec<_> = list.iter().map(|p| (p.project_id.clone(), p.version_id.clone())).collect();
        let versions = s.exact(ctx, &ids).await?;
        let mut projects: Vec<String> = versions.iter().map(|v| v.project_id.clone()).collect();
        projects.sort();
        projects.dedup();
        // Only for names and pictures; a failure here must not stop an install.
        let cards = s.cards(ctx, &projects).await.unwrap_or_default();
        for v in versions {
            let card = cards.iter().find(|c| c.project_id == v.project_id);
            found.insert((provider.to_string(), v.id.clone()), Item::new(v, card));
        }
    }
    picks
        .iter()
        .map(|p| {
            found
                .remove(&(p.provider.clone(), p.version_id.clone()))
                .ok_or_else(|| Error::not_found(format!("Version {} of {} is not on {} any more", p.version_id, p.project_id, p.provider)))
        })
        .collect()
}

/// Something to place whose bytes are already in the store.
struct Ready {
    sha1: String,
    file_name: String,
    meta: Arc<ModFile>,
    item: Option<Item>,
}

pub(crate) async fn apply(ctx: &Ctx, id: &str, items: Vec<Item>, task: &TaskCtx) -> Result<Vec<ContentEntry>> {
    if items.is_empty() {
        return Ok(vec![]);
    }
    // From the look into the store until content.json names the files.
    let _hold = ctx.store.hold().await;
    task.stage(text!("task.content.download", "Downloading"));
    let scratch = ctx.paths.tmp().join(format!("content-{}-{}", std::process::id(), now_ms()));
    let result = fetch_and_place(ctx, id, items, &scratch, task).await;
    if scratch.exists() {
        let _ = fsx::blocking(move || fsx::remove_all(&scratch)).await;
    }
    result
}

async fn fetch_and_place(ctx: &Ctx, id: &str, items: Vec<Item>, scratch: &Path, task: &TaskCtx) -> Result<Vec<ContentEntry>> {
    let ready = fetch(ctx, items, scratch, task).await?;
    let out = place(ctx, id, ready).await?;
    task.finish_phase();
    Ok(out)
}

/// The mods among some items as they would be in the instance, which is left alone. They stay in the
/// store, so that installing them afterwards does not download them again.
pub(crate) async fn preview(ctx: &Ctx, inst: &Instance, items: Vec<Item>) -> Result<Vec<Candidate>> {
    let _hold = ctx.store.hold().await;
    let scratch = ctx.paths.tmp().join(format!("preview-{}-{}", std::process::id(), now_ms()));
    let ready = fetch(ctx, items, &scratch, &TaskCtx::silent()).await;
    if scratch.exists() {
        let dir = scratch.clone();
        let _ = fsx::blocking(move || fsx::remove_all(&dir)).await;
    }
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    let mut out = vec![];
    for r in ready? {
        let mut entry = entry_from(&format!("mods/{}", r.file_name), ContentKind::Mod, Some(&r.meta), loader);
        entry.sha1 = r.sha1.clone();
        let disk = ctx.store.path(&r.sha1);
        entry.size = std::fs::metadata(&disk)?.len();
        if let Some(i) = &r.item {
            credit(&mut entry, i);
        }
        out.push(Candidate { entry, meta: Some(r.meta), disk });
    }
    Ok(out)
}

/// Download into the store and look inside.
async fn fetch(ctx: &Ctx, items: Vec<Item>, scratch: &Path, task: &TaskCtx) -> Result<Vec<Ready>> {
    let mut downloads = Vec::new();
    // Where each file ends up, and whether it was fetched just now.
    let mut files: Vec<(Item, String, PathBuf, bool)> = Vec::new();
    let mut asks: Vec<BoxFuture<Result<Download>>> = Vec::new();
    for (n, item) in items.into_iter().enumerate() {
        let s = source::get(ctx, &item.version.provider)?;
        let file = item.version.primary().ctx("This version has no files")?.clone();
        let sha1 = file.sha1.clone().map(|h| h.to_ascii_lowercase()).filter(|h| is_sha1(h));
        let name = fsx::sanitize_filename(&file.name);
        // Straight into the store when the provider tells the SHA-1; through a scratch file otherwise.
        let dest = sha1.as_ref().map_or_else(|| scratch.join(format!("{n}-{name}")), |h| ctx.store.path(h));
        let fresh = !dest.exists();
        if fresh {
            asks.push(Box::pin(address(ctx, s, item.version.clone(), name.clone(), dest.clone())));
        }
        files.push((item, name, dest, fresh));
    }
    // Some sources need a question per file to tell its address.
    let mut asks = futures_util::stream::iter(asks).buffer_unordered(8);
    while let Some(d) = asks.next().await {
        task.check()?;
        downloads.push(d?);
    }
    drop(asks);
    ctx.net.fetch_all(downloads, &task.phase(0.0, 0.9)).await?;
    task.check()?;

    task.stage(text!("task.content.place", "Adding files to the instance"));
    let c = ctx.clone();
    fsx::blocking(move || {
        files
            .into_iter()
            .map(|(item, file_name, path, fresh)| {
                let file = item.version.primary();
                if fresh && file.is_some_and(|f| source::hash_of(f).is_none()) {
                    readable_plugin(&path, &file_name)?;
                }
                let sha512 = file.and_then(|f| f.sha512.clone());
                if let (true, Some(want)) = (fresh, sha512)
                    && !hash_file(&path, &Hash::Sha512(String::new()))?.eq_ignore_ascii_case(&want)
                {
                    let _ = std::fs::remove_file(&path);
                    return Err(Error::corrupt(format!("{file_name} does not match its checksum")));
                }
                let sha1 = match path.file_name().and_then(|n| n.to_str()).filter(|n| is_sha1(n)) {
                    Some(h) => h.to_string(),
                    None => c.store.put_file(&path)?.0,
                };
                let meta = inspected(&c, &sha1, &path)?;
                Ok(Ready { sha1, file_name, meta, item: Some(item) })
            })
            .collect::<Result<Vec<_>>>()
    })
    .await
}

/// Where to get a file from, with what is needed to trust it.
async fn address(ctx: &Ctx, s: Arc<dyn source::Source>, v: Version, name: String, dest: PathBuf) -> Result<Download> {
    let mut d = s.prepare(ctx, &v).await?;
    check_hosts(&d, &s.download_hosts())?;
    if d.hash.is_none() && !s.unsigned() {
        return Err(Error::denied(format!("{name} has no checksum, so it cannot be verified")));
    }
    d.dest = dest;
    Ok(d)
}

/// All that can be checked about a file whose source gives no checksum.
pub fn readable_plugin(disk: &Path, name: &str) -> Result<()> {
    match modfile::inspect(disk) {
        Ok(m) if m.kind == Some(ContentKind::Plugin) || m.loaders().iter().any(|l| l == "bukkit" || l == "paper") => Ok(()),
        _ => Err(Error::corrupt(format!("{name} is not a plugin that can be read")).hint("Open its page and download it there.")),
    }
}

fn inspected(ctx: &Ctx, sha1: &str, path: &Path) -> Result<Arc<ModFile>> {
    let state = ctx.ext::<State>();
    state.ready(ctx)?;
    if let Some(m) = state.meta(ctx, sha1)? {
        return Ok(m);
    }
    // A pack may be something other than a zip; its catalogue entry still says what it is.
    // i18n-texts
    let mut m =
        modfile::inspect(path).unwrap_or_else(|e| ModFile { warnings: vec![format!("The file is damaged: {e}")], ..Default::default() });
    m.icon = None;
    let m = Arc::new(m);
    state.put_metas(ctx, &[(sha1.to_string(), m.clone())])?;
    Ok(m)
}

/// Link files from the store and record them. Holds the instance while it works.
async fn place(ctx: &Ctx, id: &str, ready: Vec<Ready>) -> Result<Vec<ContentEntry>> {
    let _guard = ctx.ext::<State>().guard(id).await;
    let mut lock = scan_held(ctx, id).await?;
    let (ctx, id) = (ctx.clone(), id.to_string());
    fsx::blocking(move || {
        let mut out = Vec::new();
        let mut seen = HashMap::new();
        let mut failure = None;
        for r in ready {
            match place_one(&ctx, &id, &mut lock, r, &mut seen) {
                Ok(e) => out.extend(e),
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        // Record what was placed even when a later file failed.
        let state = ctx.ext::<State>();
        let mut all = (*state.seen(&ctx, &id)?).clone();
        all.extend(seen);
        all.retain(|p, _| lock.get(p).is_some());
        state.set_seen(&ctx, &id, all)?;
        lock.save(&ctx, &id)?;
        failure.map_or(Ok(out), Err)
    })
    .await
}

fn place_one(ctx: &Ctx, id: &str, lock: &mut ContentLock, r: Ready, seen: &mut HashMap<String, Seen>) -> Result<Option<ContentEntry>> {
    let inst = ctx.instances.get(id)?;
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    let game = ctx.paths.game_dir(id);
    let item = r.item.as_ref();
    let kind = kind_for(&r.meta, item, loader);
    runs_here(&inst, kind, &r.file_name)?;
    let folder = match kind {
        ContentKind::World | ContentKind::Modpack => return Err(wrong_door(kind, &r.file_name)),
        k => k.folder().ctx("This kind of content has no folder")?,
    };
    let mut entry = entry_from(&format!("{folder}/{}", r.file_name), kind, Some(&r.meta), loader);

    let old = item
        .and_then(|i| {
            let by_path = i.replaces.as_ref().and_then(|p| lock.get(p));
            by_path.or_else(|| lock.by_project(&i.version.provider, &i.version.project_id).filter(|e| e.kind == kind))
        })
        // The very same file may be there already, dropped in by hand.
        .or_else(|| lock.entries.iter().find(|e| e.sha1 == r.sha1 && e.kind == kind))
        // A dropped file replaces the copy of the same mod: two of them stop the game from starting.
        .or_else(|| {
            let id = entry.mod_ids.first().filter(|_| item.is_none())?;
            lock.entries.iter().find(|e| e.kind == kind && e.mod_ids.first() == Some(id))
        })
        .cloned();
    if old.is_none() && item.is_some_and(|i| i.dependency) && !entry.mod_ids.is_empty() {
        // Another catalogue's copy of the same library.
        let has = |id: &String| lock.entries.iter().any(|e| e.enabled && e.mod_ids.contains(id));
        if entry.mod_ids.iter().all(has) {
            return Ok(None);
        }
    }

    // Another file may own the name.
    let mine = old.as_ref().map(|o| fsx::path_key(&o.path));
    let free = |p: &str| {
        Some(fsx::path_key(p)) == mine || (lock.get(p).is_none() && !game.join(p).exists() && !game.join(format!("{p}{DISABLED}")).exists())
    };
    if !free(&entry.path) {
        let (stem, ext) = r.file_name.rsplit_once('.').unwrap_or((&r.file_name, "jar"));
        entry.path = (2..100).map(|n| format!("{folder}/{stem}-{n}.{ext}")).find(|p| free(p)).ctx("Too many files with the same name")?;
    }

    entry.enabled = old.as_ref().is_none_or(|o| o.enabled);
    let target = fsx::safe_join(&game, &if entry.enabled { entry.path.clone() } else { format!("{}{DISABLED}", entry.path) })?;
    // Link beside the target and swap: until the new file is complete, the old one stays.
    let tmp = target.with_file_name(format!(".{}.new", r.sha1));
    ctx.store.link(&r.sha1, &tmp)?;
    if let Err(e) = fsx::rename_retry(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(in_use(e, &entry.path));
    }
    if tmp.exists() {
        // Renaming one hard link over another of the same file leaves both.
        let _ = std::fs::remove_file(&tmp);
    }
    if let Some(o) = &old {
        let old_disk = game.join(if o.enabled { o.path.clone() } else { format!("{}{DISABLED}", o.path) });
        // Another spelling of the same name is the file that was just written. Compared as they are in the
        // list: on disk the separators can differ.
        let same = fsx::path_key(&o.path) == fsx::path_key(&entry.path);
        if !same && old_disk.exists() {
            retire(ctx, &old_disk, &o.sha1)?;
        }
        entry.pinned = o.pinned;
        entry.from_pack = o.from_pack;
        entry.dependency = o.dependency;
        entry.added_at = o.added_at;
        entry.origin = o.origin.clone().filter(|_| o.sha1 == r.sha1);
        entry.icon = o.icon.clone();
        lock.entries.retain(|e| e.path != o.path);
    }

    let meta = std::fs::metadata(&target)?;
    entry.size = meta.len();
    entry.sha1 = r.sha1.clone();
    if let Some(i) = item {
        credit(&mut entry, i);
        if old.is_none() {
            entry.dependency = i.dependency;
        }
    }
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    seen.insert(entry.path.clone(), Seen { size: entry.size, mtime, key: r.sha1 });
    lock.upsert(entry.clone());
    Ok(Some(entry))
}

/// Write down where a file came from, and what only its page tells.
fn credit(entry: &mut ContentEntry, i: &Item) {
    let v = &i.version;
    let file = v.primary();
    entry.sha512 = file.and_then(|f| f.sha512.clone());
    entry.origin = Some(Origin {
        provider: v.provider.clone(),
        project_id: v.project_id.clone(),
        version_id: v.id.clone(),
        slug: i.slug.clone(),
        url: file.and_then(|f| f.url.clone()).filter(|_| v.provider != crate::curseforge::ID),
    });
    entry.icon = i.icon.clone().or(entry.icon.take());
    if entry.mod_ids.is_empty()
        && let Some(t) = &i.title
    {
        entry.name = t.clone();
    }
    if entry.version.is_empty() {
        entry.version = v.number.clone();
    }
}

/// What the bytes say, unless they are ambiguous.
fn kind_for(meta: &ModFile, item: Option<&Item>, loader: Option<&str>) -> ContentKind {
    let hint = item.and_then(|i| i.kind);
    match meta.kind {
        // Some jars are a mod and a plugin at once; the instance decides.
        Some(ContentKind::Mod) if hint == Some(ContentKind::Plugin) && loader.is_none_or(|l| meta.runs_on(l) != Some(true)) => {
            ContentKind::Plugin
        }
        // Data packs that also bring textures look like resource packs, and the other way round.
        Some(ContentKind::Resourcepack | ContentKind::Datapack)
            if matches!(hint, Some(ContentKind::Resourcepack | ContentKind::Datapack | ContentKind::Shaderpack)) =>
        {
            hint.unwrap_or(ContentKind::Resourcepack)
        }
        Some(k) => k,
        None => hint.unwrap_or(ContentKind::Mod),
    }
}

/// Rust Edition ignores Java mods without a word, so nobody may add one and wonder.
pub(crate) fn runs_here(inst: &Instance, kind: ContentKind, name: &str) -> Result<()> {
    if inst.game != GameKind::Horizon || !matches!(kind, ContentKind::Mod | ContentKind::Plugin | ContentKind::Shaderpack) {
        return Ok(());
    }
    let e = if name.to_ascii_lowercase().ends_with(".hmod") {
        Error::unsupported("Mods for Rust Edition come from its own catalogue, which checks them")
    } else if kind == ContentKind::Shaderpack {
        Error::unsupported(format!("{name} is a shader for the Java Edition and does not run in Rust Edition"))
    } else {
        Error::unsupported(format!("{name} is a Java mod, and those do not run in Rust Edition"))
    };
    Err(e.hint("Rust Edition has its own. Look in the Mods tab of the instance."))
}

fn wrong_door(kind: ContentKind, name: &str) -> Error {
    match kind {
        ContentKind::World => Error::unsupported(format!("{name} is a world")).hint("Import it from the Worlds page."),
        _ => Error::unsupported(format!("{name} is a modpack")).hint("Create a new instance from it."),
    }
}

fn in_use(e: std::io::Error, path: &str) -> Error {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return Error::conflict(format!("{path} is in use")).hint("Close the game and try again.");
    }
    Error::from(e).context(format!("Writing {path}"))
}

/// Take a replaced file away. It goes to the trash unless the store still has a copy. Another version
/// of the same thing is in place already, so a trash that refuses it must not leave both.
fn retire(ctx: &Ctx, disk: &Path, sha1: &str) -> Result<()> {
    if ctx.store.has(sha1) {
        std::fs::remove_file(disk).map_err(|e| in_use(e, &disk.file_name().unwrap_or_default().to_string_lossy()))
    } else {
        match discard(disk, false) {
            Err(e) if e.code == ErrorCode::TrashUnavailable => discard(disk, true),
            other => other,
        }
    }
}

pub(crate) fn discard(disk: &Path, permanent: bool) -> Result<()> {
    // Tests must not fill the trash of the person running them.
    let refuses = || fsx::TRASH_REFUSES.lock().iter().any(|p| disk.starts_with(p));
    fsx::dispose(disk, permanent || cfg!(test) && !refuses())
}

// ---------------------------------------------------------------- content.installFiles

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstallFilesParams {
    pub instance: String,
    /// Absolute paths of files or folders on this computer.
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileOutcome {
    Installed,
    /// Not something that lives inside an instance's folders; call `method` with the path.
    Handoff,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InstalledFile {
    pub path: PathBuf,
    pub outcome: FileOutcome,
    pub kind: Option<ContentKind>,
    pub entry: Option<ContentEntry>,
    /// Method that handles this kind of file.
    pub method: Option<String>,
    pub error: Option<Error>,
}

pub fn install_files(ctx: &Ctx, p: InstallFilesParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    if p.paths.is_empty() {
        return Err(Error::invalid("No files were given"));
    }
    let spec = TaskSpec::new("content.installFiles", text!("task.content.installFiles", "Adding files to {name}", name = inst.name))
        .subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move { add_files(&ctx, &inst.id, p.paths, &task).await }))
}

pub(crate) async fn add_files(ctx: &Ctx, id: &str, paths: Vec<PathBuf>, task: &TaskCtx) -> Result<Vec<InstalledFile>> {
    let mut out = Vec::new();
    let mut told = false;
    task.total(paths.len() as u64, pumice_base::tasks::Unit::Items);
    for path in paths {
        task.check()?;
        let mut r = InstalledFile { path: path.clone(), outcome: FileOutcome::Failed, kind: None, entry: None, method: None, error: None };
        match look(ctx, &path).await {
            Ok((meta, name)) => {
                r.kind = meta.kind;
                match meta.kind {
                    Some(k @ (ContentKind::World | ContentKind::Modpack)) => {
                        r.outcome = FileOutcome::Handoff;
                        r.method = Some(if k == ContentKind::World { "worlds.import" } else { "packs.install" }.to_string());
                    }
                    None => r.error = Some(Error::unsupported(format!("{name} is not a mod, pack, shader or plugin"))),
                    Some(kind) => {
                        if !told {
                            hooks::before_change(ctx, id, text!("timeline.content.addFiles", "Before adding files")).await;
                            told = true;
                        }
                        match add_one(ctx, id, &path, name, kind, meta).await {
                            Ok(e) => (r.outcome, r.entry) = (FileOutcome::Installed, e),
                            Err(e) => r.error = Some(e),
                        }
                    }
                }
            }
            Err(e) => r.error = Some(e),
        }
        task.advance(1);
        out.push(r);
    }
    Ok(out)
}

async fn look(ctx: &Ctx, path: &Path) -> Result<(Arc<ModFile>, String)> {
    let name = path.file_name().and_then(|n| n.to_str()).ctx("The file has no name")?;
    let name = fsx::sanitize_filename(name.strip_suffix(DISABLED).unwrap_or(name));
    let (ctx, path) = (ctx.clone(), path.to_path_buf());
    let meta = fsx::blocking(move || {
        if path.is_dir() {
            return Ok(Arc::new(modfile::inspect(&path)?));
        }
        let m = modfile::inspect(&path)?;
        let state = ctx.ext::<State>();
        state.ready(&ctx)?;
        let m = Arc::new(ModFile { icon: None, ..m });
        state.put_metas(&ctx, &[(sha1_file(&path)?.0, m.clone())])?;
        Ok(m)
    })
    .await?;
    Ok((meta, name))
}

async fn add_one(
    ctx: &Ctx,
    id: &str,
    path: &Path,
    file_name: String,
    kind: ContentKind,
    meta: Arc<ModFile>,
) -> Result<Option<ContentEntry>> {
    let from = path.to_path_buf();
    if path.is_dir() {
        let folder = kind.folder().ctx("This kind of content has no folder")?;
        let rel = format!("{folder}/{file_name}");
        let to = fsx::safe_join(&ctx.paths.game_dir(id), &rel)?;
        fsx::blocking(move || {
            if to.exists() {
                return Err(Error::conflict("There is already a folder with this name"));
            }
            fsx::copy_dir(&from, &to).map(|_| ())
        })
        .await?;
        let _guard = ctx.ext::<State>().guard(id).await;
        return Ok(scan_held(ctx, id).await?.get(&rel).cloned());
    }
    let _hold = ctx.store.hold().await;
    let c = ctx.clone();
    let sha1 = fsx::blocking(move || Ok(c.store.put_file(&from)?.0)).await?;
    // A newer file of a mod that is there already takes its place, as people expect from dropping it.
    let ready = Ready { sha1, file_name, meta, item: None };
    Ok(place(ctx, id, vec![ready]).await?.pop())
}
