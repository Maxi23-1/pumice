//! `packs.*`: looking at packs, installing them and keeping them up to date.

use crate::merge::{Conflict, FileChange, Keep, Local, Merged, Step, merge};
use crate::model::*;
use crate::resolve::{kind_of, resolve};
use crate::source::{Opened, PackSource, open};
use crate::stage::{Choice, ManualFile, Staged, outline, stage};
use crate::state::{PackOverrides, PackState, needs_manual, set_needs_manual};
use crate::util::{content_kind, delete_instance, on_disk};
use crate::{game, hosts};
use pumice_base::content::{ContentKind, ContentLock, DISABLED};
use pumice_base::hooks;
use pumice_base::instance::{InstallState, Loader, PackLink};
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_base::store::sha1_file;
use pumice_content::downloads::{self, ManualFile as Wanted};
use pumice_content::model::Version;
use pumice_content::{install as content_install, scan, source as catalogue};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------- packs.inspect

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackFileInfo {
    /// Use this in `optional`.
    pub path: String,
    pub name: String,
    pub kind: Option<ContentKind>,
    pub size: Option<u64>,
    pub project_id: Option<String>,
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackInfo {
    pub format: PackFormat,
    pub name: String,
    pub version: Option<String>,
    pub summary: String,
    /// Null when the pack does not say; ask the user and pass `mcVersion` to `packs.install`.
    pub mc_version: Option<String>,
    pub loader: Option<Loader>,
    pub link: PackLink,
    pub file_count: u32,
    /// Bytes to download, as far as known.
    pub download_size: u64,
    pub optional: Vec<PackFileInfo>,
    /// Files that must be downloaded in the browser.
    pub needs_manual: Vec<ManualFile>,
    /// Hosts outside the usual list. Pass them in `allowHosts` once the user agrees.
    pub unknown_hosts: Vec<String>,
    pub warnings: Vec<Text>,
    /// Set when a catalogue could not be asked, so the lists above are incomplete.
    pub incomplete: Option<Error>,
}

pub async fn inspect(ctx: &Ctx, src: PackSource) -> Result<PackInfo> {
    let mut o = open(ctx, &src, &TaskCtx::silent()).await?;
    // Knowing half is better than knowing nothing: without a CurseForge key the rest still shows.
    let incomplete = resolve(ctx, &mut o.pack).await.err();
    let p = &o.pack;
    let mut unknown: Vec<String> = p
        .files
        .iter()
        .filter(|f| f.version.is_none() && !f.urls.is_empty() && f.inline.is_none() && f.embedded.is_none())
        .filter_map(|f| hosts::allowed(&f.urls, &[]).err())
        .flatten()
        .collect();
    unknown.sort();
    unknown.dedup();
    let blocked = |f: &&PackFile| f.blocked.is_some() && !f.sha1.as_ref().is_some_and(|h| ctx.store.has(h));
    Ok(PackInfo {
        format: p.format,
        name: p.name.clone(),
        version: p.version.clone(),
        summary: p.summary.clone(),
        mc_version: Some(p.mc_version.clone()).filter(|v| !v.is_empty()),
        loader: p.loader.clone(),
        link: p.link.clone(),
        file_count: p.files.len() as u32,
        download_size: p.files.iter().filter(|f| f.inline.is_none() && f.embedded.is_none()).filter_map(|f| f.size).sum(),
        optional: p
            .files
            .iter()
            .filter(|f| f.optional)
            .map(|f| PackFileInfo {
                // Without a name yet, the project still identifies it.
                path: if f.path.is_empty() { f.keys.first().cloned().unwrap_or_default() } else { f.path.clone() },
                name: f.name.clone(),
                kind: kind_of(f),
                size: f.size,
                project_id: f.origin.as_ref().map(|o| o.project_id.clone()),
                provider: f.origin.as_ref().map(|o| o.provider.clone()),
            })
            .collect(),
        needs_manual: p
            .files
            .iter()
            .filter(blocked)
            .map(|f| ManualFile {
                path: f.path.clone(),
                name: f.name.clone(),
                reason: f.blocked.as_ref().map_or(BlockReason::Gone, |b| b.reason),
                page_url: f.blocked.as_ref().and_then(|b| b.page.clone()),
                size: f.size,
                sha1: f.sha1.clone(),
                origin: f.origin.clone(),
                keys: f.keys.clone(),
            })
            .collect(),
        unknown_hosts: unknown,
        warnings: p.warnings.clone(),
        incomplete,
    })
}

// ---------------------------------------------------------------- packs.install

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct InstallPackParams {
    #[serde(flatten)]
    pub source: PackSource,
    /// Defaults to the name of the pack.
    pub name: Option<String>,
    pub group: Option<String>,
    /// Optional files to install, by path. Omit to install all of them.
    pub optional: Option<Vec<String>>,
    /// Put the pack into this instance, keeping what is in it.
    pub into_instance: Option<String>,
    /// Hosts from `unknownHosts` that the user agreed to download from.
    pub allow_hosts: Vec<String>,
    /// For archives that do not say which version of the game they need.
    pub mc_version: Option<String>,
    pub loader: Option<Loader>,
}

pub fn install(ctx: &Ctx, p: InstallPackParams) -> Result<TaskInfo> {
    let source = p.source.clone().normal()?;
    if let Some(i) = &p.into_instance {
        let inst = ctx.instances.find(i)?;
        busy(ctx, &inst.id)?;
        let spec =
            TaskSpec::new("packs.install", text!("task.packs.installInto", "Adding a pack to {name}", name = inst.name)).subject(&inst.id);
        return Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move {
            let opened = open(&ctx, &source, &task.phase(0.0, 0.1)).await?;
            change(&ctx, &inst.id, opened, Change { optional: p.optional, hosts: p.allow_hosts, ..Default::default() }, &task).await?;
            Ok((*ctx.instances.get(&inst.id)?).clone())
        }));
    }
    let given = p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    // Codes are read at once: it costs nothing and gives the instance its real name from the start.
    let hint = match &source.code {
        Some(c) => crate::share::decode(c)?.name,
        None => source.hint(),
    };
    let mut inst = Instance::new(String::new(), given.clone().unwrap_or(hint), p.mc_version.clone().unwrap_or_default(), p.loader.clone());
    inst.state = InstallState::Installing;
    inst.group = p.group.clone().filter(|g| !g.trim().is_empty());
    let inst = ctx.instances.create(inst)?;
    let spec = TaskSpec::new("packs.install", text!("task.packs.install", "Installing {name}", name = inst.name)).subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move {
        let result = create(&ctx, &inst.id, &source, given, &p, &task).await;
        if let Err(e) = &result {
            // Before the files are in place there is nothing worth keeping.
            let placed = ctx.instances.get(&inst.id).is_ok_and(|i| i.pack.is_some());
            if placed {
                let _ = ctx.instances.update(&inst.id, |i| i.state = InstallState::Broken);
            } else {
                tracing::info!(instance = inst.id, "removing the unfinished instance: {e}");
                let _ = delete_instance(&ctx, &inst.id, true);
            }
        }
        result
    }))
}

async fn create(ctx: &Ctx, id: &str, source: &PackSource, name: Option<String>, p: &InstallPackParams, task: &TaskCtx) -> Result<Instance> {
    task.stage(text!("task.packs.read", "Reading the pack"));
    let mut opened = open(ctx, source, &task.phase(0.0, 0.1)).await?;
    let pack = &mut opened.pack;
    if let Some(v) = p.mc_version.as_ref().filter(|_| pack.format == PackFormat::Folder || pack.mc_version.is_empty()) {
        pack.mc_version = v.clone();
    }
    if p.loader.is_some() && (pack.format == PackFormat::Folder || pack.loader.is_none()) {
        pack.loader = p.loader.clone();
    }
    if pack.mc_version.is_empty() {
        return Err(Error::invalid("The pack does not say which Minecraft version it needs")
            .key("error.packs.noVersion")
            .hint("Choose the version and try again."));
    }
    let title = name.unwrap_or_else(|| pack.name.trim().to_string());
    ctx.instances.update(id, |i| i.name = title)?;
    let change = Change { optional: p.optional.clone(), hosts: p.allow_hosts.clone(), fresh: true, ..Default::default() };
    self::change(ctx, id, opened, change, task).await?;
    Ok((*ctx.instances.get(id)?).clone())
}

fn busy(ctx: &Ctx, id: &str) -> Result<()> {
    if ctx.tasks.busy("packs.", id) || ctx.tasks.busy("share.", id) {
        return Err(Error::conflict("Something is already changing the pack of this instance").hint("Wait until it finishes."));
    }
    Ok(())
}

// ---------------------------------------------------------------- applying a version of a pack

#[derive(Default)]
pub struct Change {
    pub optional: Option<Vec<String>>,
    pub hosts: Vec<String>,
    pub keep: HashMap<String, Keep>,
    pub dry_run: bool,
    /// The instance was just made for this pack.
    pub fresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub instance: String,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    pub added: Vec<String>,
    pub updated: Vec<FileChange>,
    pub removed: Vec<String>,
    /// Files you had changed and the pack had not.
    pub kept: Vec<String>,
    /// Files where you and the pack disagree. Your side wins unless `keep` says otherwise.
    pub conflicts: Vec<Conflict>,
    pub needs_manual: Vec<ManualFile>,
    pub warnings: Vec<Text>,
    pub mc_version: String,
    pub loader: Option<Loader>,
    /// Nothing was changed; this is only a preview.
    pub dry_run: bool,
}

/// Bring an instance to the given version of a pack: download, merge, write, install the game.
pub async fn change(ctx: &Ctx, id: &str, mut opened: Opened, how: Change, task: &TaskCtx) -> Result<UpdateReport> {
    let touches = !how.fresh && !how.dry_run;
    if touches {
        hooks::not_running(ctx, id)?;
    }
    // From the look into the store until the lists that name the files are saved.
    let hold = ctx.store.hold().await;
    resolve(ctx, &mut opened.pack).await?;
    let mut state = PackState::load(ctx, id)?;
    let lock = if how.fresh { ContentLock::default() } else { scan::scan(ctx, id).await? };
    if !how.fresh && state.files.is_empty() {
        state.files = rebuild_base(ctx, id, &lock).await.unwrap_or_else(|e| {
            tracing::info!(instance = id, "the installed version of the pack is not known: {e}");
            BTreeMap::new()
        });
    }
    if !how.fresh {
        store_known(ctx, id, &opened.pack, &lock).await?;
    }
    let choice = Choice { optional: how.optional, refused: state.refused.clone(), hosts: how.hosts };
    let staged = stage(ctx, &opened, &choice, &task.phase(0.1, 0.6)).await?;
    let pack = &opened.pack;

    let new: BTreeMap<_, _> = staged.files.iter().map(|(p, f)| (p.clone(), f.base.clone())).collect();
    let mut rules = state.rules();
    rules.keep = how.keep;
    let disk = {
        let (game, paths) =
            (ctx.paths.game_dir(id), new.keys().chain(state.files.keys()).cloned().collect::<std::collections::BTreeSet<_>>());
        let lock = lock.clone();
        fsx::blocking(move || look(&game, paths, &lock)).await?
    };
    let merged = merge(&state.files, &new, &disk, &rules);
    let inst = ctx.instances.get(id)?;
    let (mc_version, loader) = versions(&inst, &state, pack);
    let report = UpdateReport {
        instance: id.to_string(),
        from_version: inst.pack.as_ref().and_then(|l| l.version.clone()),
        to_version: pack.link.version.clone(),
        added: merged.added.clone(),
        updated: merged.updated.clone(),
        removed: merged.removed.clone(),
        kept: merged.kept.clone(),
        conflicts: merged.conflicts.clone(),
        needs_manual: staged.manual.clone(),
        warnings: pack.warnings.clone(),
        mc_version: mc_version.clone(),
        loader: loader.clone(),
        dry_run: how.dry_run,
    };
    if how.dry_run {
        return Ok(report);
    }
    task.check()?;
    if touches {
        // The download may have taken long enough to start the game.
        hooks::not_running(ctx, id)?;
        hooks::before_change(ctx, id, text!("timeline.packs.update", "Before changing the modpack")).await;
    }

    task.stage(text!("task.packs.apply", "Putting files in place"));
    // From here on the instance is being changed: a crash must leave it marked.
    ctx.instances.update(id, |i| i.state = InstallState::Installing)?;
    let written = write(ctx, id, &merged, &staged).await;
    if let Err(e) = written {
        ctx.instances.update(id, |i| i.state = InstallState::Broken)?;
        return Err(e);
    }
    let old_args = effective_args(&state);
    state.files = new;
    (state.mc_version, state.loader) = (pack.mc_version.clone(), pack.loader.clone());
    state.refused = staged.skipped.clone();
    state.jvm_args = pack.setup.jvm_args.clone();
    state.save(ctx, id)?;
    save_icon(ctx, id, pack, how.fresh)?;
    let (setup, link, jvm) = (pack.setup.clone(), pack.link.clone(), effective_args(&state));
    ctx.instances.update(id, |i| {
        (i.mc_version, i.loader) = (mc_version, loader);
        if how.fresh {
            i.game = setup.game;
            i.overrides.memory = setup.memory.map(|(min_mb, max_mb)| MemoryChoice::Fixed { min_mb, max_mb });
            i.overrides.jvm_preset = setup.jvm_preset;
            (i.overrides.width, i.overrides.height) = (setup.width, setup.height);
            i.overrides.game_args = Some(setup.game_args).filter(|a| !a.is_empty());
            i.look.color = setup.look.color;
            i.look.icon = i.look.icon.take().or(setup.look.icon);
            (i.notes, i.tags) = (setup.notes, setup.tags);
        }
        // Arguments the player edited on the instance itself are theirs.
        if how.fresh || i.overrides.jvm_args == old_args {
            i.overrides.jvm_args = jvm;
        }
        i.pack = Some(link);
        set_needs_manual(i, &staged.manual);
    })?;
    describe(ctx, id, &staged).await?;
    drop(hold);
    if !state.overrides.replaced.is_empty() {
        install_picks(ctx, id, missing_picks(ctx, id, &state)?, &task.phase(0.6, 0.65)).await?;
    }
    game::install(ctx, id, &task.phase(0.65, 1.0)).await.inspect_err(|_| {
        let _ = ctx.instances.update(id, |i| i.state = InstallState::Broken);
    })?;
    Ok(report)
}

/// An instance imported from another launcher knows its pack but not what the pack brought. Without
/// that, every file would look like the player's own and nothing would ever be updated.
async fn rebuild_base(ctx: &Ctx, id: &str, lock: &ContentLock) -> Result<BTreeMap<String, crate::merge::BaseFile>> {
    let inst = ctx.instances.get(id)?;
    let Some((link, project, version)) = inst.pack.as_ref().and_then(|l| Some((l, l.project_id.clone()?, l.version_id.clone()?))) else {
        return Ok(BTreeMap::new());
    };
    let source = PackSource { provider: Some(link.provider.clone()), project: Some(project), version: Some(version), ..Default::default() };
    let mut old = open(ctx, &source, &TaskCtx::silent()).await?;
    resolve(ctx, &mut old.pack).await?;
    let mut base = outline(ctx, &old).await?;
    // The old mods were not downloaded, so the installed copies tell their ids.
    for f in base.values_mut().filter(|f| f.content) {
        let id = lock.entries.iter().find(|e| e.sha1 == f.sha1).and_then(|e| e.mod_ids.first());
        f.keys.extend(id.map(|m| format!("mod:{m}")));
    }
    Ok(base)
}

/// Mods that are in the instance already need no download, and blocked ones could not be
/// downloaded again.
async fn store_known(ctx: &Ctx, id: &str, pack: &Pack, lock: &ContentLock) -> Result<()> {
    let game = ctx.paths.game_dir(id);
    let have: Vec<PathBuf> = pack
        .files
        .iter()
        .filter_map(|f| f.sha1.as_ref())
        .filter(|h| !ctx.store.has(h))
        .filter_map(|h| lock.entries.iter().find(|e| &e.sha1 == h))
        .filter_map(|e| on_disk(&game, &e.path).map(|(p, _)| p))
        .collect();
    let c = ctx.clone();
    fsx::blocking(move || have.iter().try_for_each(|p| c.store.put_file(p).map(|_| ()))).await
}

fn look(game: &Path, paths: std::collections::BTreeSet<String>, lock: &ContentLock) -> Result<BTreeMap<String, Local>> {
    let mut out = BTreeMap::new();
    for e in lock.entries.iter().filter(|e| !e.sha1.is_empty()) {
        let mut keys: Vec<String> = e.origin.iter().map(|o| key(&o.provider, &o.project_id)).collect();
        // Only the first id: the others name libraries that many mods carry inside.
        keys.extend(e.mod_ids.first().map(|m| format!("mod:{m}")));
        out.insert(e.path.clone(), Local { sha1: e.sha1.clone(), enabled: e.enabled, keys });
    }
    let mut known: std::collections::HashSet<String> = out.keys().map(|p| fsx::path_key(p)).collect();
    for p in paths {
        if !known.insert(fsx::path_key(&p)) {
            continue;
        }
        if let Some((disk, enabled)) = on_disk(game, &p) {
            out.insert(p, Local { sha1: sha1_file(&disk)?.0, enabled, keys: vec![] });
        }
    }
    Ok(out)
}

/// The game and loader follow the pack, unless the player moved them and the pack did not.
fn versions(inst: &Instance, old: &PackState, pack: &Pack) -> (String, Option<Loader>) {
    let moved_mc = !old.mc_version.is_empty() && inst.mc_version != old.mc_version;
    let mc = if moved_mc && pack.mc_version == old.mc_version { inst.mc_version.clone() } else { pack.mc_version.clone() };
    let moved_loader = !old.mc_version.is_empty() && inst.loader != old.loader;
    // A loader the install filled in is not a choice of the player.
    let resolved = old.loader.as_ref().is_some_and(|l| l.version.is_empty() && inst.loader.as_ref().is_some_and(|i| i.kind == l.kind));
    let keep = moved_loader && !resolved && pack.loader == old.loader && mc == inst.mc_version;
    (mc, if keep { inst.loader.clone() } else { pack.loader.clone() })
}

async fn write(ctx: &Ctx, id: &str, merged: &Merged, staged: &Staged) -> Result<()> {
    let game = ctx.paths.game_dir(id);
    let steps: Vec<(Step, Option<String>)> = merged
        .steps
        .iter()
        .map(|s| {
            let sha1 = match s {
                Step::Put { path, .. } => staged.files.get(path).map(|f| f.base.sha1.clone()),
                _ => None,
            };
            (s.clone(), sha1)
        })
        .collect();
    // Whatever the plan says, a file that was just written is never taken away under another spelling.
    let placed: std::collections::HashSet<String> = merged
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Put { path, .. } => Some(fsx::path_key(path)),
            _ => None,
        })
        .collect();
    let c = ctx.clone();
    fsx::blocking(move || {
        let take_away = |c: &Ctx, game: &Path, p: &str| if placed.contains(&fsx::path_key(p)) { Ok(()) } else { take_away(c, game, p) };
        for (step, sha1) in steps {
            match step {
                Step::Put { path, enabled, replaces } => {
                    let sha1 = sha1.with_ctx(|| format!("{path} was not downloaded"))?;
                    put(&c, &game, &path, &sha1, enabled)?;
                    if let Some(old) = replaces {
                        take_away(&c, &game, &old)?;
                    }
                }
                Step::Remove { path } => take_away(&c, &game, &path)?,
                Step::Toggle { path, enabled } => {
                    if let Some((disk, on)) = on_disk(&game, &path).filter(|(_, on)| *on != enabled) {
                        let to = game.join(if on { format!("{path}{DISABLED}") } else { path.clone() });
                        fsx::rename_retry(&disk, &to).map_err(|e| in_use(e, &path))?;
                    }
                }
            }
        }
        Ok(())
    })
    .await
}

/// Place a file from the store: linked when nobody edits it, copied when the game might.
pub fn put(ctx: &Ctx, game: &Path, path: &str, sha1: &str, enabled: bool) -> Result<()> {
    let immutable = content_kind(path).is_some();
    let off = fsx::safe_join(game, &format!("{path}{DISABLED}"))?;
    let on = fsx::safe_join(game, path)?;
    let (target, other) = if immutable && !enabled { (off, Some(on)) } else { (on, immutable.then_some(off)) };
    if target.is_dir() {
        return Err(Error::conflict(format!("There is a folder where {path} should go")));
    }
    // Next to the target first, so that the old file stays until the new one is complete.
    let tmp = target.with_file_name(format!(".{sha1}.new"));
    if immutable {
        ctx.store.link(sha1, &tmp).map(|_| ())?
    } else {
        ctx.store.copy_out(sha1, &tmp)?
    }
    let moved = fsx::rename_retry(&tmp, &target);
    // Renaming one hard link over another of the same file leaves both behind.
    let _ = std::fs::remove_file(&tmp);
    moved.map_err(|e| in_use(e, path))?;
    if let Some(o) = other.filter(|o| o.is_file()) {
        std::fs::remove_file(o).map_err(|e| in_use(e, path))?;
    }
    Ok(())
}

fn take_away(ctx: &Ctx, game: &Path, path: &str) -> Result<()> {
    fsx::safe_join(game, path)?;
    let Some((disk, _)) = on_disk(game, path) else { return Ok(()) };
    if ctx.store.has(&sha1_file(&disk)?.0) || cfg!(test) {
        return std::fs::remove_file(&disk).map_err(|e| in_use(e, path));
    }
    // The pack has these bytes, or the player was asked and chose the pack's side.
    fsx::trash_or_remove(&disk)
}

fn in_use(e: std::io::Error, path: &str) -> Error {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return Error::conflict(format!("{path} is in use")).hint("Close the game and try again.");
    }
    Error::from(e).context(format!("Writing {path}"))
}

fn save_icon(ctx: &Ctx, id: &str, pack: &Pack, fresh: bool) -> Result<()> {
    let Some((ext, bytes)) = pack.icon.as_ref().filter(|_| fresh) else { return Ok(()) };
    let name = format!("icon-{}.{ext}", now_ms());
    fsx::write_atomic(&ctx.paths.instance(id).join(&name), bytes)?;
    ctx.instances.update(id, |i| i.look.icon = Some(format!("file:{name}")))?;
    Ok(())
}

fn effective_args(s: &PackState) -> Option<Vec<String>> {
    let v: Vec<String> = s.jvm_args.iter().chain(&s.overrides.extra_jvm_args).cloned().collect();
    (!v.is_empty()).then_some(v)
}

/// Write down in `content.json` where the pack's files came from.
async fn describe(ctx: &Ctx, id: &str, staged: &Staged) -> Result<()> {
    let mut lock = scan::scan(ctx, id).await?;
    let before = lock.clone();
    for e in &mut lock.entries {
        let f = staged.files.get(&e.path).filter(|f| f.base.sha1 == e.sha1);
        e.from_pack = f.is_some();
        if let Some(f) = f {
            if f.origin.is_some() {
                e.origin = f.origin.clone();
            }
            e.sha512 = f.sha512.clone().or(e.sha512.take());
        }
    }
    if lock != before {
        lock.save(ctx, id)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- packs.checkUpdate, packs.update

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstanceParams {
    pub instance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdate {
    pub current: PackLink,
    /// Newest stable version, when it is newer than the installed one.
    pub latest: Option<Version>,
    /// Every version, newest first, to choose from.
    pub versions: Vec<Version>,
    /// For followed instances: the owner published something new.
    pub followed: Option<crate::follow::Followed>,
}

pub async fn check_update(ctx: &Ctx, p: InstanceParams) -> Result<PackUpdate> {
    let inst = ctx.instances.find(&p.instance)?;
    let link = linked(&inst)?;
    if link.follow_url.is_some() {
        let f = crate::follow::check_one(ctx, &inst).await;
        return Ok(PackUpdate { current: link, latest: None, versions: vec![], followed: Some(f) });
    }
    let project = link.project_id.clone().ok_or_else(|| {
        Error::unsupported("This pack came from a file, so there is no place to look for updates")
            .hint("Install a newer file into this instance.")
    })?;
    let s = catalogue::get(ctx, &link.provider)?;
    let versions = s.versions(ctx, &project, &Default::default()).await?;
    let latest = link.version_id.as_ref().and_then(|v| catalogue::newer(versions.clone(), v));
    Ok(PackUpdate { current: link, latest, versions, followed: None })
}

fn linked(inst: &Instance) -> Result<PackLink> {
    inst.pack.clone().ok_or_else(|| Error::invalid(format!("{} was not made from a modpack", inst.name)))
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdatePackParams {
    pub instance: String,
    /// Version id of the same project. Omit it for the newest.
    pub version: Option<String>,
    /// Update from this file or address instead, for packs that are not in a catalogue.
    pub source: Option<PackSource>,
    /// Decisions about single files: `mine` or `pack`, by path.
    pub keep: HashMap<String, Keep>,
    /// Optional files to install. Omit to keep the earlier choice.
    pub optional: Option<Vec<String>>,
    pub allow_hosts: Vec<String>,
    /// Only tell what would happen.
    pub dry_run: bool,
}

pub fn update(ctx: &Ctx, p: UpdatePackParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    busy(ctx, &inst.id)?;
    let source = match p.source {
        Some(s) => s.normal()?,
        None => {
            let link = linked(&inst)?;
            match (link.follow_url, link.project_id) {
                (Some(url), _) => PackSource { url: Some(url), ..Default::default() },
                (None, Some(project)) => {
                    PackSource { provider: Some(link.provider), project: Some(project), version: p.version, ..Default::default() }
                }
                _ => return Err(Error::unsupported("This pack came from a file").hint("Choose the file of the new version.")),
            }
        }
    };
    let title = if p.dry_run {
        text!("task.packs.preview", "Comparing {name} with the new version", name = inst.name)
    } else {
        text!("task.packs.update", "Updating {name}", name = inst.name)
    };
    let how = Change { optional: p.optional, hosts: p.allow_hosts, keep: p.keep, dry_run: p.dry_run, fresh: false };
    let old = inst.pack.clone();
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("packs.update", title).subject(&inst.id), move |ctx, task| async move {
        let mut opened = open(&ctx, &source, &task.phase(0.0, 0.1)).await?;
        // A file does not know the project the instance follows.
        if let Some(old) = old.filter(|o| o.project_id.is_some() && opened.pack.link.project_id.is_none() && o.follow_url.is_none()) {
            opened.pack.link = PackLink { version: opened.pack.link.version.clone(), version_id: None, ..old };
        }
        change(&ctx, &inst.id, opened, how, &task).await
    }))
}

// ---------------------------------------------------------------- packs.resolveManual

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct ResolveManualParams {
    pub instance: String,
    /// Folder to look in. Defaults to the Downloads folder.
    pub folder: Option<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ManualResult {
    /// Paths that were found and added.
    pub resolved: Vec<String>,
    pub remaining: Vec<ManualFile>,
    /// Where we looked.
    pub folder: PathBuf,
}

/// Look for the missing files among the downloads, by size and checksum, never by name alone.
pub async fn resolve_manual(ctx: &Ctx, p: ResolveManualParams) -> Result<ManualResult> {
    let inst = ctx.instances.find(&p.instance)?;
    let folder = match p.folder {
        Some(f) => f,
        None => downloads::folder()?,
    };
    let want = needs_manual(&inst);
    let _hold = ctx.store.hold().await;
    if !want.is_empty() {
        hooks::before_change(ctx, &inst.id, text!("timeline.packs.manual", "Before adding downloaded files")).await;
    }
    let (c, id, dir) = (ctx.clone(), inst.id.clone(), folder.clone());
    let found: Vec<ManualFile> = fsx::blocking(move || {
        let mut sizes: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for e in std::fs::read_dir(&dir).with_ctx(|| format!("Opening {}", dir.display()))?.flatten() {
            if let Ok(m) = e.metadata()
                && m.is_file()
            {
                sizes.entry(m.len()).or_default().push(e.path());
            }
        }
        let game = c.paths.game_dir(&id);
        let mut found = vec![];
        for f in want {
            let (Some(sha1), Some(size), false) = (&f.sha1, f.size, f.path.is_empty()) else { continue };
            let hit = sizes.get(&size).into_iter().flatten().find(|p| sha1_file(p).is_ok_and(|(h, _)| &h == sha1));
            if let Some(disk) = hit {
                c.store.put_file(disk)?;
                put(&c, &game, &f.path, sha1, true)?;
                found.push(f);
            }
        }
        Ok(found)
    })
    .await?;
    if !found.is_empty() {
        let mut state = PackState::load(ctx, &inst.id)?;
        let mut lock = scan::scan(ctx, &inst.id).await?;
        for f in &found {
            let entry = lock.entries.iter_mut().find(|e| e.path == f.path);
            let mut keys = f.keys.clone();
            if let Some(e) = entry {
                (e.origin, e.from_pack) = (f.origin.clone(), true);
                keys.extend(e.mod_ids.first().map(|m| format!("mod:{m}")));
            }
            keys.extend(crate::merge::name_key(&f.path));
            let (sha1, size) = (f.sha1.clone().unwrap_or_default(), f.size.unwrap_or(0));
            state.files.insert(
                f.path.clone(),
                crate::merge::BaseFile { sha1, size, enabled: true, content: content_kind(&f.path).is_some(), keys },
            );
        }
        lock.save(ctx, &inst.id)?;
        state.save(ctx, &inst.id)?;
    }
    let mut remaining = vec![];
    ctx.instances.update(&inst.id, |i| {
        remaining = needs_manual(i).into_iter().filter(|m| !found.iter().any(|f| f == m)).collect();
        set_needs_manual(i, &remaining);
    })?;
    Ok(ManualResult { resolved: found.into_iter().map(|f| f.path).collect(), remaining, folder })
}

/// Wait for the missing files to be downloaded in the browser and add each one as it arrives.
pub fn await_manual(ctx: &Ctx, p: ResolveManualParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let dir = p.folder.map_or_else(downloads::folder, Ok)?;
    let title = text!("task.packs.await", "Waiting for downloads for {name}", name = inst.name);
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("packs.awaitManual", title).subject(&inst.id), move |ctx, task| async move {
        let mut all: Vec<String> = vec![];
        loop {
            let left = needs_manual(&*ctx.instances.get(&inst.id)?);
            let want: Vec<Wanted> = left
                .iter()
                .filter(|f| !f.path.is_empty() && f.sha1.is_some())
                .filter_map(|f| Some(Wanted { name: f.name.clone(), size: f.size?, sha1: f.sha1.clone(), fingerprint: None }))
                .collect();
            if want.is_empty() {
                return Ok(ManualResult { resolved: all, remaining: left, folder: dir });
            }
            task.stage(text!("task.packs.awaitLeft", "{count} files left to download", count = want.len()));
            downloads::wait(&dir, &want, &task).await?;
            // Another task for the change, because this one may be dropped at any moment.
            let (id, folder) = (inst.id.clone(), dir.clone());
            let title = text!("task.packs.manual", "Adding downloaded files to {name}", name = inst.name);
            let add = ctx.tasks.spawn(&ctx, TaskSpec::new("packs.resolveManual", title).subject(&inst.id), move |ctx, _| async move {
                resolve_manual(&ctx, ResolveManualParams { instance: id, folder: Some(folder) }).await
            });
            let r: ManualResult = serde_json::from_value(ctx.tasks.wait_ok(&add.id).await?)?;
            if r.resolved.is_empty() {
                // The browser had not finished with it.
                downloads::pause().await;
            }
            all.extend(r.resolved);
        }
    }))
}

// ---------------------------------------------------------------- packs.overrides, packs.unlink, packs.status

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OverridesParams {
    pub instance: String,
    /// New choices. Omit to only read the current ones.
    #[serde(default)]
    pub set: Option<PackOverrides>,
}

fn missing_picks(ctx: &Ctx, id: &str, s: &PackState) -> Result<Vec<content_install::Pick>> {
    let lock = ContentLock::load(ctx, id)?;
    let has = |p: &content_install::Pick| {
        lock.entries.iter().any(|e| e.origin.as_ref().is_some_and(|o| o.provider == p.provider && o.version_id == p.version_id))
    };
    Ok(s.overrides.replaced.iter().filter(|p| !has(p)).cloned().collect())
}

/// Install the player's versions and take away the pack's copies. The pack may not say which project
/// its file belongs to, so the id inside the mod decides: two of them stop the game from starting.
async fn install_picks(ctx: &Ctx, id: &str, picks: Vec<content_install::Pick>, task: &TaskCtx) -> Result<()> {
    let new = content_install::install_exact(ctx, id, picks, task).await?;
    let lock = ContentLock::load(ctx, id)?;
    let twins: Vec<String> = lock
        .entries
        .iter()
        .filter(|e| e.kind == ContentKind::Mod && !new.iter().any(|n| n.path == e.path))
        .filter(|e| e.mod_ids.first().is_some_and(|m| new.iter().any(|n| n.mod_ids.first() == Some(m))))
        .map(|e| e.path.clone())
        .collect();
    if twins.is_empty() {
        return Ok(());
    }
    let (c, game) = (ctx.clone(), ctx.paths.game_dir(id));
    fsx::blocking(move || twins.iter().try_for_each(|p| take_away(&c, &game, p))).await?;
    scan::scan(ctx, id).await.map(|_| ())
}

pub async fn overrides(ctx: &Ctx, p: OverridesParams) -> Result<PackOverrides> {
    let inst = ctx.instances.find(&p.instance)?;
    let mut state = PackState::load(ctx, &inst.id)?;
    let Some(set) = p.set else { return Ok(state.overrides) };
    linked(&inst)?;
    busy(ctx, &inst.id)?;
    if set == state.overrides {
        return Ok(set);
    }
    hooks::not_running(ctx, &inst.id)?;
    hooks::before_change(ctx, &inst.id, text!("timeline.packs.overrides", "Before changing the pack's overrides")).await;
    let old = std::mem::replace(&mut state.overrides, set);
    let lock = scan::scan(ctx, &inst.id).await?;
    let names = |list: &[String], e: &pumice_base::content::ContentEntry| {
        list.iter().any(|d| {
            *d == e.path
                || e.mod_ids.first().is_some_and(|m| *d == format!("mod:{m}"))
                || e.origin.as_ref().is_some_and(|o| *d == key(&o.provider, &o.project_id))
        })
    };
    for (enabled, paths) in [
        (
            false,
            lock.entries.iter().filter(|e| e.enabled && names(&state.overrides.disabled, e)).map(|e| e.path.clone()).collect::<Vec<_>>(),
        ),
        // Only what this switched off comes back on.
        (
            true,
            lock.entries
                .iter()
                .filter(|e| !e.enabled && names(&old.disabled, e) && !names(&state.overrides.disabled, e))
                .map(|e| e.path.clone())
                .collect(),
        ),
    ] {
        if !paths.is_empty() {
            let t = pumice_content::manage::ToggleParams { instance: inst.id.clone(), paths, enabled: Some(enabled) };
            pumice_content::manage::toggle(ctx, t).await?;
        }
    }
    let picks = missing_picks(ctx, &inst.id, &state)?;
    if !picks.is_empty() {
        install_picks(ctx, &inst.id, picks, &TaskCtx::silent()).await?;
    }
    if old.extra_jvm_args != state.overrides.extra_jvm_args {
        let args = effective_args(&state);
        ctx.instances.update(&inst.id, |i| i.overrides.jvm_args = args)?;
    }
    state.save(ctx, &inst.id)?;
    Ok(state.overrides)
}

/// Turn the instance into an ordinary one. Its files stay.
pub async fn unlink(ctx: &Ctx, p: InstanceParams) -> Result<Instance> {
    let inst = ctx.instances.find(&p.instance)?;
    busy(ctx, &inst.id)?;
    let mut lock = ContentLock::load(ctx, &inst.id)?;
    if lock.entries.iter().any(|e| e.from_pack) {
        lock.entries.iter_mut().for_each(|e| e.from_pack = false);
        lock.save(ctx, &inst.id)?;
    }
    PackState::forget(ctx, &inst.id)?;
    let i = ctx.instances.update(&inst.id, |i| {
        i.pack = None;
        set_needs_manual(i, &[]);
    })?;
    Ok((*i).clone())
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackStatus {
    pub link: Option<PackLink>,
    pub needs_manual: Vec<ManualFile>,
    pub overrides: PackOverrides,
    /// Files of the pack that you changed, removed or switched off.
    pub modified: Vec<String>,
    pub file_count: u32,
}

pub async fn status(ctx: &Ctx, p: InstanceParams) -> Result<PackStatus> {
    let inst = ctx.instances.find(&p.instance)?;
    let state = PackState::load(ctx, &inst.id)?;
    let (game, files) = (ctx.paths.game_dir(&inst.id), state.files.clone());
    let modified = fsx::blocking(move || {
        Ok(files
            .into_iter()
            .filter(|(p, b)| match on_disk(&game, p) {
                None => true,
                // The size tells most changes apart without reading the file.
                Some((d, on)) => {
                    on != b.enabled
                        || std::fs::metadata(&d).is_ok_and(|m| m.len() != b.size)
                        || sha1_file(&d).is_ok_and(|(h, _)| h != b.sha1)
                }
            })
            .map(|(p, _)| p)
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(PackStatus {
        link: inst.pack.clone(),
        needs_manual: needs_manual(&inst),
        overrides: state.overrides,
        modified,
        file_count: state.files.len() as u32,
    })
}
