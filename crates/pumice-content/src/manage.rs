//! Changing what is already installed.

use crate::graph;
use crate::icons;
use crate::install::{self, Item, Pick, discard};
use crate::mixins::file_on_disk;
use crate::model::*;
use crate::resolve::{self, InstallItem, InstallOutcome, StepReason};
use crate::scan::{self, scan_held};
use crate::search::Target;
use crate::source::{self, LocalFile, SourceStatus, UpdateQuery};
use crate::state::State;
use futures_util::future::join_all;
use pumice_base::content::{ContentEntry, ContentLock, DISABLED, Origin};
use pumice_base::hooks;
use pumice_base::prelude::*;
use std::collections::{HashMap, HashSet};

fn loader_of(i: &Instance) -> Option<&'static str> {
    i.loader.as_ref().map(|l| l.kind.as_str())
}

/// Paths as they appear in the lock, whatever suffix the caller gave.
fn normal(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| p.strip_suffix(DISABLED).unwrap_or(p).replace('\\', "/")).collect()
}

fn must_have(lock: &ContentLock, paths: &[String]) -> Result<()> {
    match paths.iter().find(|p| lock.get(p).is_none()) {
        Some(p) => Err(Error::not_found(format!("{p} is not installed"))),
        None => Ok(()),
    }
}

/// The game keeps its mods open: replacing them under it breaks it, or half of the change fails.
/// Packs and shaders may change, because the game can load them again.
fn stopped(ctx: &Ctx, id: &str, paths: &[String]) -> Result<()> {
    if paths.iter().any(|p| p.starts_with("mods/")) { hooks::not_running(ctx, id) } else { Ok(()) }
}

/// Names for the timeline: "Sodium, Iris and 3 more".
fn names(list: &[&str]) -> String {
    match list.len() {
        0..=3 => list.join(", "),
        n => format!("{} +{}", list[..3].join(", "), n - 3),
    }
}

// ---------------------------------------------------------------- content.remove

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveParams {
    pub instance: String,
    pub paths: Vec<String>,
    /// Also remove libraries that nothing else needs.
    #[serde(default)]
    pub orphans: bool,
    /// Only tell what would happen.
    #[serde(default)]
    pub dry_run: bool,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoveResult {
    pub removed: Vec<ContentEntry>,
    /// Libraries nothing needs any more. Offer to remove them, unless `orphans` already did.
    pub orphans: Vec<ContentEntry>,
    /// Mods that need something that was removed.
    pub needed_by: Vec<ContentEntry>,
}

pub async fn remove(ctx: &Ctx, p: RemoveParams) -> Result<RemoveResult> {
    let inst = ctx.instances.find(&p.instance)?;
    let mut paths = normal(&p.paths);
    let lock = scan::scan(ctx, &inst.id).await?;
    if p.permanent {
        // The second try: the trash took some of them the first time.
        paths.retain(|p| lock.get(p).is_some());
    }
    must_have(&lock, &paths)?;
    let files = graph::sources(ctx, &lock.entries)?;
    // Libraries nobody needed before are not this removal's business.
    let before = graph::orphans(&files, loader_of(&inst), &[]);
    let mut orphans = graph::orphans(&files, loader_of(&inst), &paths);
    orphans.retain(|o| !before.contains(o));
    let mut goes = paths;
    if p.orphans {
        goes.extend(orphans.iter().cloned());
    }
    let pick = |list: &[String]| lock.entries.iter().filter(|e| list.contains(&e.path)).cloned().collect::<Vec<_>>();
    let out = RemoveResult {
        removed: pick(&goes),
        orphans: if p.orphans { vec![] } else { pick(&orphans) },
        needed_by: graph::dependents(&files, loader_of(&inst), &goes).into_iter().cloned().collect(),
    };
    if p.dry_run || goes.is_empty() {
        return Ok(out);
    }
    stopped(ctx, &inst.id, &goes)?;
    let shown: Vec<&str> = out.removed.iter().map(|e| e.name.as_str()).collect();
    hooks::before_change(ctx, &inst.id, text!("timeline.content.remove", "Before removing {name}", name = names(&shown))).await;
    let _guard = ctx.ext::<State>().guard(&inst.id).await;
    let c = ctx.clone();
    let id = inst.id.clone();
    fsx::blocking(move || {
        let game = c.paths.game_dir(&id);
        let mut refused = None;
        for path in &goes {
            // The lock file is user-editable, so its paths are not trusted either.
            fsx::safe_join(&game, path)?;
            match discard(&file_on_disk(&game, path), p.permanent) {
                Err(e) if e.code == ErrorCode::TrashUnavailable => refused = Some(e),
                other => other.map_err(|e| busy(e, path))?,
            }
        }
        refused.map_or(Ok(()), Err)
    })
    .await?;
    scan_held(ctx, &inst.id).await?;
    Ok(out)
}

fn busy(e: Error, path: &str) -> Error {
    e.context(format!("Changing {path}")).hint("Close the game if it is running and try again.")
}

// ---------------------------------------------------------------- content.toggle, content.pin

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ToggleParams {
    pub instance: String,
    pub paths: Vec<String>,
    /// Leave out to flip each file.
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ToggleResult {
    pub entries: Vec<ContentEntry>,
    /// Switched-on mods that need something that is off now.
    pub needed_by: Vec<ContentEntry>,
}

pub async fn toggle(ctx: &Ctx, p: ToggleParams) -> Result<ToggleResult> {
    let inst = ctx.instances.find(&p.instance)?;
    let paths = normal(&p.paths);
    let lock = scan::scan(ctx, &inst.id).await?;
    must_have(&lock, &paths)?;
    stopped(ctx, &inst.id, &paths)?;
    let shown: Vec<&str> = lock.entries.iter().filter(|e| paths.contains(&e.path)).map(|e| e.name.as_str()).collect();
    hooks::before_change(ctx, &inst.id, text!("timeline.content.toggle", "Before switching {name} on or off", name = names(&shown))).await;
    let entries = set_enabled(ctx, &inst.id, &paths, p.enabled).await?;
    let lock = scan::scan(ctx, &inst.id).await?;
    let off: Vec<String> = entries.iter().filter(|e| !e.enabled).map(|e| e.path.clone()).collect();
    let files = graph::sources(ctx, &lock.entries)?;
    let needed_by = graph::dependents(&files, loader_of(&inst), &off).into_iter().cloned().collect();
    Ok(ToggleResult { entries, needed_by })
}

pub(crate) async fn set_enabled(ctx: &Ctx, id: &str, paths: &[String], enabled: Option<bool>) -> Result<Vec<ContentEntry>> {
    let _guard = ctx.ext::<State>().guard(id).await;
    let lock = scan_held(ctx, id).await?;
    let (c, i, wanted) = (ctx.clone(), id.to_string(), paths.to_vec());
    fsx::blocking(move || {
        let game = c.paths.game_dir(&i);
        for e in lock.entries.iter().filter(|e| wanted.contains(&e.path)) {
            let on = enabled.unwrap_or(!e.enabled);
            if on == e.enabled {
                continue;
            }
            let plain = fsx::safe_join(&game, &e.path)?;
            let off = game.join(format!("{}{DISABLED}", e.path));
            let (from, to) = if on { (off, plain) } else { (plain, off) };
            fsx::rename_retry(&from, &to).map_err(|err| busy(err.into(), &e.path))?;
        }
        Ok(())
    })
    .await?;
    let lock = scan_held(ctx, id).await?;
    Ok(lock.entries.into_iter().filter(|e| paths.contains(&e.path)).collect())
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PinParams {
    pub instance: String,
    pub paths: Vec<String>,
    pub pinned: bool,
}

/// Pinning changes no file of the game, so no snapshot is taken.
pub async fn pin(ctx: &Ctx, p: PinParams) -> Result<Vec<ContentEntry>> {
    let paths = normal(&p.paths);
    edit(ctx, &p.instance, move |lock| {
        must_have(lock, &paths)?;
        let mut out = Vec::new();
        for e in lock.entries.iter_mut().filter(|e| paths.contains(&e.path)) {
            e.pinned = p.pinned;
            out.push(e.clone());
        }
        Ok(out)
    })
    .await
}

/// Change the lock file while nobody else does.
async fn edit<T: Send + 'static>(ctx: &Ctx, instance: &str, f: impl FnOnce(&mut ContentLock) -> Result<T> + Send + 'static) -> Result<T> {
    let inst = ctx.instances.find(instance)?;
    let _guard = ctx.ext::<State>().guard(&inst.id).await;
    let mut lock = scan_held(ctx, &inst.id).await?;
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let before = lock.clone();
        let out = f(&mut lock)?;
        if lock != before {
            lock.save(&ctx, &inst.id)?;
        }
        Ok(out)
    })
    .await
}

// ---------------------------------------------------------------- content.identify

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IdentifyParams {
    pub instance: String,
    /// Look up these again; empty means every file of unknown origin.
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct IdentifyResult {
    /// Files whose origin is known now.
    pub identified: Vec<ContentEntry>,
    /// Files nobody recognised.
    pub unknown: Vec<String>,
    /// Sources that could not be asked.
    pub errors: Vec<Error>,
}

pub fn identify(ctx: &Ctx, p: IdentifyParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let spec = TaskSpec::new("content.identify", text!("task.content.identify", "Recognising files in {name}", name = inst.name))
        .subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move { identify_now(&ctx, &inst, &p.paths, &task).await }))
}

pub async fn identify_now(ctx: &Ctx, inst: &Instance, paths: &[String], task: &TaskCtx) -> Result<IdentifyResult> {
    let paths = normal(paths);
    let lock = scan::scan(ctx, &inst.id).await?;
    let game = ctx.paths.game_dir(&inst.id);
    let mut left: Vec<LocalFile> = lock
        .entries
        .iter()
        .filter(|e| !e.sha1.is_empty() && if paths.is_empty() { e.origin.is_none() } else { paths.contains(&e.path) })
        .map(|e| LocalFile { disk: file_on_disk(&game, &e.path), sha1: e.sha1.clone(), kind: e.kind })
        .collect();
    let mut out = IdentifyResult::default();
    let mut found: HashMap<String, Item> = HashMap::new();
    for s in source::all(ctx) {
        task.check()?;
        if left.is_empty() {
            break;
        }
        if s.info(ctx).status != SourceStatus::Ready {
            continue;
        }
        match s.identify(ctx, &left).await {
            Ok(map) => {
                let mut ids: Vec<String> = map.values().map(|v| v.project_id.clone()).collect();
                ids.sort();
                ids.dedup();
                let cards = if ids.is_empty() { vec![] } else { s.cards(ctx, &ids).await.unwrap_or_default() };
                left.retain(|f| !map.contains_key(&f.sha1));
                for (sha1, v) in map {
                    // Without a card the origin is still worth keeping.
                    let item = match cards.iter().find(|c| c.project_id == v.project_id) {
                        Some(c) => Item::with_card(v, c),
                        None => Item { version: v, kind: None, title: None, slug: None, icon: None, dependency: false, replaces: None },
                    };
                    found.insert(sha1, item);
                }
            }
            Err(e) => out.errors.push(e),
        }
    }
    let unknown: HashSet<String> = left.into_iter().map(|f| f.sha1).collect();
    let (identified, unknown) = edit(ctx, &inst.id, move |lock| {
        let mut done = Vec::new();
        for e in &mut lock.entries {
            let Some(i) = found.get(&e.sha1) else { continue };
            let v = &i.version;
            // The file that matched may not be the main one of its version.
            let file = v.files.iter().find(|f| f.sha1.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(&e.sha1))).or(v.primary());
            e.origin = Some(Origin {
                provider: v.provider.clone(),
                project_id: v.project_id.clone(),
                version_id: v.id.clone(),
                slug: i.slug.clone(),
                url: file.and_then(|f| f.url.clone()).filter(|_| v.provider != crate::curseforge::ID),
            });
            e.sha512 = file.and_then(|f| f.sha512.clone()).or(e.sha512.take());
            e.icon = i.icon.clone().or(e.icon.take());
            if e.mod_ids.is_empty() {
                e.name = i.title.clone().unwrap_or(std::mem::take(&mut e.name));
            }
            if e.version.is_empty() {
                e.version = v.number.clone();
            }
            done.push(e.clone());
        }
        let unknown = lock.entries.iter().filter(|e| unknown.contains(&e.sha1)).map(|e| e.path.clone()).collect::<Vec<_>>();
        Ok((done, unknown))
    })
    .await?;
    (out.identified, out.unknown) = (identified, unknown);
    Ok(out)
}

// ---------------------------------------------------------------- content.checkUpdates, content.update, content.switchVersion

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CheckUpdatesParams {
    pub instance: String,
    /// Empty means everything.
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContentUpdate {
    pub path: String,
    pub name: String,
    pub icon_url: Option<String>,
    pub current: String,
    pub version: Version,
    /// Skipped by "update all".
    pub pinned: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct UpdateReport {
    pub updates: Vec<ContentUpdate>,
    /// Files that could be checked.
    pub checked: u32,
    /// Sources that could not be asked.
    pub errors: Vec<Error>,
}

pub async fn check_updates(ctx: &Ctx, p: CheckUpdatesParams) -> Result<UpdateReport> {
    let inst = ctx.instances.find(&p.instance)?;
    let paths = normal(&p.paths);
    let lock = scan::scan(ctx, &inst.id).await?;
    must_have(&lock, &paths)?;
    let target = Target::of(&inst);
    let entries: Vec<&ContentEntry> =
        lock.entries.iter().filter(|e| e.origin.is_some() && (paths.is_empty() || paths.contains(&e.path))).collect();
    let mut groups: HashMap<&str, Vec<&ContentEntry>> = HashMap::new();
    for e in &entries {
        if let Some(o) = &e.origin {
            groups.entry(&o.provider).or_default().push(e);
        }
    }
    let target = &target;
    let answers = join_all(groups.into_iter().map(|(provider, list)| async move {
        let questions: Vec<UpdateQuery> = list
            .iter()
            .map(|e| UpdateQuery {
                sha1: e.sha1.clone(),
                kind: e.kind,
                origin: e.origin.as_ref().map(|o| (o.project_id.clone(), o.version_id.clone())),
                filter: target.query(e.kind),
            })
            .collect();
        let found = match source::get(ctx, provider) {
            Ok(s) => s.updates(ctx, &questions).await,
            Err(e) => Err(e),
        };
        (list, found)
    }))
    .await;
    let mut out = UpdateReport::default();
    for (list, found) in answers {
        match found {
            Ok(found) => {
                out.checked += list.len() as u32;
                for (e, v) in list.into_iter().zip(found) {
                    let Some(version) = v else { continue };
                    out.updates.push(ContentUpdate {
                        path: e.path.clone(),
                        name: e.name.clone(),
                        icon_url: e.icon.as_deref().map(|u| icons::remote_url(u, 96)),
                        current: e.version.clone(),
                        version,
                        pinned: e.pinned,
                        enabled: e.enabled,
                    });
                }
            }
            Err(e) => out.errors.push(e),
        }
    }
    out.updates.sort_by_key(|u| u.name.to_lowercase());
    Ok(out)
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateParams {
    pub instance: String,
    /// Empty means everything that is not pinned. Naming a pinned file updates it.
    #[serde(default)]
    pub paths: Vec<String>,
}

pub fn update(ctx: &Ctx, p: UpdateParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let spec =
        TaskSpec::new("content.update", text!("task.content.update", "Updating content in {name}", name = inst.name)).subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move { update_now(&ctx, &inst, p.paths, &task).await }))
}

pub async fn update_now(ctx: &Ctx, inst: &Instance, paths: Vec<String>, task: &TaskCtx) -> Result<InstallOutcome> {
    task.stage(text!("task.content.checkUpdates", "Checking for updates"));
    let all = paths.is_empty();
    let report = check_updates(ctx, CheckUpdatesParams { instance: inst.id.clone(), paths }).await?;
    if report.checked == 0
        && let Some(e) = report.errors.into_iter().next()
    {
        return Err(e);
    }
    let updates: Vec<ContentUpdate> = report.updates.into_iter().filter(|u| !(all && u.pinned)).collect();
    if updates.is_empty() {
        return Ok(InstallOutcome { installed: vec![], plan: Default::default() });
    }
    task.check()?;
    // New versions can need something the old ones did not.
    let wants: Vec<InstallItem> = updates
        .iter()
        .map(|u| {
            InstallItem::from(Pick {
                provider: u.version.provider.clone(),
                project_id: u.version.project_id.clone(),
                version_id: u.version.id.clone(),
            })
        })
        .collect();
    let (mut plan, items) = resolve::plan(ctx, inst, &wants, false).await?;
    // Files that cannot be downloaded here are skipped; the rest is updated.
    let items: Vec<Item> = items
        .into_iter()
        .map(|mut i| {
            // Point at the exact file: the same project can be installed twice, once as another kind.
            if let Some(u) = updates.iter().find(|u| u.version.id == i.version.id && u.version.provider == i.version.provider) {
                i.replaces = Some(u.path.clone());
            }
            i
        })
        .collect();
    // Dependencies of mods that are switched off should not wake up.
    if updates.iter().all(|u| !u.enabled) {
        plan.enable.clear();
    }
    stopped(ctx, &inst.id, &updates.iter().map(|u| u.path.clone()).collect::<Vec<_>>())?;
    let mut items = items;
    crate::compat::vet::hold_back(ctx, inst, &mut plan, &mut items).await?;
    let count = plan.steps.iter().filter(|s| s.reason == StepReason::Requested).count();
    hooks::before_change(ctx, &inst.id, text!("timeline.content.update", "Before updating {count} files", count = count)).await;
    let installed = install::apply(ctx, &inst.id, items, task).await?;
    if !plan.enable.is_empty() {
        set_enabled(ctx, &inst.id, &plan.enable, Some(true)).await?;
    }
    Ok(InstallOutcome { installed, plan })
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SwitchVersionParams {
    pub instance: String,
    pub path: String,
    /// A version of the same project, from `content.versions`.
    pub version_id: String,
}

/// Go to any version of a project, newer or older. Pinned files may be switched too: it is a
/// deliberate choice.
pub fn switch_version(ctx: &Ctx, p: SwitchVersionParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let spec =
        TaskSpec::new("content.switchVersion", text!("task.content.switchVersion", "Changing a version in {name}", name = inst.name))
            .subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move {
        let path = normal(&[p.path]).remove(0);
        let lock = scan::scan(&ctx, &inst.id).await?;
        let entry = lock.get(&path).ok_or_else(|| Error::not_found(format!("{path} is not installed")))?.clone();
        stopped(&ctx, &inst.id, std::slice::from_ref(&path))?;
        let origin = entry.origin.clone().ok_or_else(|| {
            Error::unsupported(format!("Nobody knows where {} came from", entry.name)).hint("Let the launcher recognise the file first.")
        })?;
        let pick = Pick { provider: origin.provider, project_id: origin.project_id.clone(), version_id: p.version_id };
        let mut items = install::lookup(&ctx, &[pick]).await?;
        if items.iter().any(|i| i.version.project_id != origin.project_id) {
            return Err(Error::invalid("That version belongs to another project"));
        }
        for i in &mut items {
            i.replaces = Some(path.clone());
        }
        hooks::before_change(
            &ctx,
            &inst.id,
            text!("timeline.content.switchVersion", "Before changing the version of {name}", name = entry.name),
        )
        .await;
        install::apply(&ctx, &inst.id, items, &task).await?.pop().ctx("Nothing was installed")
    }))
}
