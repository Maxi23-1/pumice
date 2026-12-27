//! `sync.*`: share exactly what the player chooses between instances, piece by piece.
//!
//! ```text
//! <data>/sync/<id>.json          a group: members, chosen items, mode
//! <data>/sync/state/<id>.json    what the group agreed on, and what each member had last time
//! <data>/sync/history/<id>.json  one sync: every change with the value before and after
//! <data>/sync/index/<instance>.cache  file hashes by size and time
//! ```
//!
//! Files are kept in the shared store, so an old value can always be brought back. Nothing is
//! ever linked between two instances, and `options.txt` and `servers.dat` are edited in place.

pub mod catalog;
pub mod live;
pub mod merge;
pub mod units;

use crate::files::{StoreGate, keep_bytes};
use crate::textdiff;
use catalog::OptionCategory;
use merge::{Clash, GroupState, Rules};
use pumice_base::content::{ContentEntry, ContentLock};
use pumice_base::prelude::*;
use pumice_content::install::{Pick, install_exact};
use pumice_content::source::{self, VersionQuery};
use pumice_game::tuning::options::Options;
use std::collections::BTreeMap;
use units::{Side, Step, SyncItem, Units, Val, show, step, title};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    /// Before every launch and after every exit. The newest change wins, setting by setting.
    #[default]
    Live,
    /// Only when `sync.apply` is called: copy from the source to the others.
    Once,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncGroup {
    pub id: String,
    pub name: String,
    pub mode: SyncMode,
    /// Instance ids.
    pub members: Vec<String>,
    /// Every instance is a member, also the ones made later. `members` then lists them all.
    #[serde(default)]
    pub everyone: bool,
    /// The member whose values the others start from.
    pub source: String,
    pub items: Vec<SyncItem>,
    /// Keep the group but do nothing on its own.
    #[serde(default)]
    pub paused: bool,
    /// Remove a server, a pack or a file everywhere when it is removed in one member. Off by
    /// default: then it only disappears where it was removed.
    #[serde(default)]
    pub deletes: bool,
    pub created_at: i64,
}

/// Something both sides changed. The newer change was kept; the other one can be brought back
/// with `sync.undo`, or by setting it again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub at: i64,
    pub key: String,
    pub title: String,
    pub kept: Option<String>,
    pub kept_from: String,
    pub lost: Option<String>,
    pub lost_from: String,
    /// SHA-1 of the losing file in the store, for files.
    pub lost_sha1: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncGroupInfo {
    #[serde(flatten)]
    pub group: SyncGroup,
    pub last_sync: Option<i64>,
    /// Newest first, 20 at most.
    pub conflicts: Vec<SyncConflict>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncChange {
    /// Stable key, such as `options/fov`, `servers/play.example.org`, `files/config/a.toml` or
    /// `mods/modrinth:AANobbMI`.
    pub key: String,
    pub title: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Why this one is left out. Null when it is or will be done.
    pub skipped: Option<Text>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncInstanceChanges {
    pub instance: String,
    pub name: String,
    pub changes: Vec<SyncChange>,
    /// Why the whole instance is left out.
    pub skipped: Option<Text>,
}

/// What a sync did, or would do.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SyncReport {
    pub instances: Vec<SyncInstanceChanges>,
    pub conflicts: Vec<SyncConflict>,
    /// Entry for `sync.undo`. Null when nothing changed.
    pub history: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Done {
    unit: String,
    before: Option<Val>,
    after: Option<Val>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    at: i64,
    group: Option<String>,
    title: Text,
    instances: BTreeMap<String, Vec<Done>>,
    conflicts: Vec<SyncConflict>,
    #[serde(default)]
    undone: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SyncHistoryEntry {
    pub id: String,
    pub at: i64,
    pub group: Option<String>,
    pub title: Text,
    pub instances: Vec<SyncInstanceChanges>,
    pub conflicts: Vec<SyncConflict>,
    pub undone: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncCatalogParams {
    pub instance: String,
}

/// One setting of `options.txt`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SyncOption {
    /// Newest name of the setting; use it in `keys` and `except`.
    pub key: String,
    pub value: String,
    pub category: OptionCategory,
}

/// Something an instance can share.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SyncCatalogItem {
    /// Ready for `sync.create`, `sync.copy` and `sync.preview`.
    pub item: SyncItem,
    pub title: Text,
    /// Settings, servers, files or mods in it.
    pub count: u32,
    pub bytes: u64,
    /// Only for groups of settings.
    pub options: Vec<SyncOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SyncCatalog {
    pub instance: String,
    pub items: Vec<SyncCatalogItem>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncCreateParams {
    pub name: String,
    #[serde(default)]
    pub mode: SyncMode,
    /// At least two instances, unless `everyone` is set.
    #[serde(default)]
    pub members: Vec<String>,
    /// Every instance, also the ones made later.
    #[serde(default)]
    pub everyone: bool,
    /// The member whose values the others start from. The first one by default.
    #[serde(default)]
    pub source: Option<String>,
    pub items: Vec<SyncItem>,
    #[serde(default)]
    pub deletes: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncUpdateParams {
    pub group: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mode: Option<SyncMode>,
    #[serde(default)]
    pub members: Option<Vec<String>>,
    #[serde(default)]
    pub everyone: Option<bool>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub items: Option<Vec<SyncItem>>,
    #[serde(default)]
    pub paused: Option<bool>,
    #[serde(default)]
    pub deletes: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncGroupParams {
    /// Id of the group.
    pub group: String,
}

/// Either a group, or a one-time copy with `from`, `to` and `items`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SyncPreviewParams {
    pub group: Option<String>,
    pub from: Option<String>,
    pub to: Vec<String>,
    pub items: Vec<SyncItem>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncCopyParams {
    pub from: String,
    pub to: Vec<String>,
    pub items: Vec<SyncItem>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SyncHistoryParams {
    pub group: Option<String>,
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SyncUndoParams {
    /// Id from `sync.history`.
    pub id: String,
}

/// One sync at a time: they read and write the same instances.
#[derive(Default)]
struct Turn(tokio::sync::Mutex<()>);

fn root(ctx: &App) -> PathBuf {
    ctx.paths.root().join("sync")
}

fn id_ok(id: &str) -> Result<&str> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if ok { Ok(id) } else { Err(Error::invalid(format!("\"{id}\" is not a sync id"))) }
}

pub fn load(ctx: &Ctx, id: &str) -> Result<SyncGroup> {
    let mut g: SyncGroup = fsx::read_json_opt(&root(ctx).join(format!("{}.json", id_ok(id)?)))?
        .ok_or_else(|| Error::not_found("This sync group does not exist any more"))?;
    gather(ctx, &mut g);
    Ok(g)
}

/// Fill in who belongs to a group of everyone. The instance played last speaks first.
fn gather(ctx: &Ctx, g: &mut SyncGroup) {
    if !g.everyone {
        return;
    }
    let all: Vec<_> = ctx.instances.list().into_iter().filter(|i| !crate::scratch::is(ctx, &i.id)).collect();
    if !all.iter().any(|i| i.id == g.source) {
        g.source = all.iter().max_by_key(|i| i.last_played).map(|i| i.id.clone()).unwrap_or_default();
    }
    g.members = all.iter().map(|i| i.id.clone()).collect();
}

fn save(ctx: &App, g: &SyncGroup) -> Result<()> {
    fsx::write_json(&root(ctx).join(format!("{}.json", g.id)), g)?;
    announce(ctx);
    Ok(())
}

fn announce(ctx: &App) {
    ctx.events.emit(Event::Custom { topic: "sync".into(), payload: Value::Null });
}

pub fn groups(ctx: &Ctx) -> Result<Vec<SyncGroup>> {
    let mut out: Vec<SyncGroup> = json_files::<SyncGroup>(&root(ctx));
    out.iter_mut().for_each(|g| gather(ctx, g));
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(out)
}

fn json_files<T: serde::de::DeserializeOwned>(dir: &Path) -> Vec<T> {
    let mut out = vec![];
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "json")) {
        match fsx::read_json(&f.path()) {
            Ok(v) => out.push(v),
            Err(e) => tracing::warn!("skipping a sync file: {e}"),
        }
    }
    out
}

fn state_file(ctx: &App, id: &str) -> PathBuf {
    root(ctx).join("state").join(format!("{id}.json"))
}

fn state(ctx: &App, id: &str) -> Result<GroupState> {
    Ok(fsx::read_json_opt(&state_file(ctx, id))?.unwrap_or_default())
}

fn records(ctx: &App) -> Vec<Record> {
    let mut r: Vec<Record> = json_files(&root(ctx).join("history"));
    r.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
    r
}

const KEEP_RECORDS: usize = 100;

fn keep_record(ctx: &App, r: &Record) -> Result<()> {
    let dir = root(ctx).join("history");
    fsx::write_json(&dir.join(format!("{}.json", r.id)), r)?;
    for old in records(ctx).into_iter().skip(KEEP_RECORDS) {
        let _ = std::fs::remove_file(dir.join(format!("{}.json", old.id)));
    }
    announce(ctx);
    Ok(())
}

fn members(ctx: &Ctx, list: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![];
    for m in list {
        let i = ctx.instances.find(m)?;
        if crate::scratch::is(ctx, &i.id) {
            return Err(Error::invalid(format!("{} is a temporary test copy", i.name)));
        }
        if !out.contains(&i.id) {
            out.push(i.id.clone());
        }
    }
    Ok(out)
}

fn valid(g: &SyncGroup) -> Result<()> {
    if g.name.trim().is_empty() {
        return Err(Error::invalid("The group needs a name"));
    }
    if g.items.is_empty() {
        return Err(Error::invalid("Choose something to share"));
    }
    g.items.iter().try_for_each(SyncItem::check)?;
    if g.everyone {
        // There may be no instance yet. The first one played sets the start.
        return Ok(());
    }
    if g.members.len() < 2 {
        return Err(Error::invalid("A group needs at least two instances"));
    }
    if !g.members.contains(&g.source) {
        return Err(Error::invalid("The source has to be one of the members"));
    }
    Ok(())
}

pub fn create(ctx: &Ctx, p: SyncCreateParams) -> Result<SyncGroup> {
    let list = members(ctx, &p.members)?;
    let source = match &p.source {
        Some(s) => ctx.instances.find(s)?.id.clone(),
        None => list.first().cloned().unwrap_or_default(),
    };
    let now = now_ms();
    let base = fsx::slug(&p.name);
    let id = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .map(|i| i.replace('.', "-"))
        .find(|i| !root(ctx).join(format!("{i}.json")).exists())
        .ctx("No free id")?;
    let mut g = SyncGroup {
        id,
        name: p.name.trim().into(),
        mode: p.mode,
        members: list,
        everyone: p.everyone,
        source,
        items: p.items,
        paused: false,
        deletes: p.deletes,
        created_at: now,
    };
    gather(ctx, &mut g);
    valid(&g)?;
    // A deleted group with the same name may have left something behind.
    fsx::remove_all(&state_file(ctx, &g.id))?;
    save(ctx, &g)?;
    Ok(g)
}

pub fn update(ctx: &Ctx, p: SyncUpdateParams) -> Result<SyncGroup> {
    let mut g = load(ctx, &p.group)?;
    g.name = p.name.map_or(g.name, |n| n.trim().to_string());
    g.mode = p.mode.unwrap_or(g.mode);
    g.items = p.items.unwrap_or(g.items);
    g.paused = p.paused.unwrap_or(g.paused);
    g.deletes = p.deletes.unwrap_or(g.deletes);
    g.everyone = p.everyone.unwrap_or(g.everyone);
    if let Some(m) = p.members {
        g.members = members(ctx, &m)?;
        let mut st = state(ctx, &g.id)?;
        // Whoever comes back later joins like a newcomer.
        st.members.retain(|k, _| g.members.contains(k));
        fsx::write_json(&state_file(ctx, &g.id), &st)?;
    }
    if let Some(s) = p.source {
        g.source = ctx.instances.find(&s)?.id.clone();
    } else if !g.members.contains(&g.source) {
        g.source = g.members.first().cloned().unwrap_or_default();
    }
    gather(ctx, &mut g);
    valid(&g)?;
    save(ctx, &g)?;
    Ok(g)
}

fn conflict(ctx: &App, c: &Clash, at: i64) -> SyncConflict {
    let name = |id: &str| ctx.instances.get(id).map_or_else(|_| id.to_string(), |i| i.name.clone());
    let file = c.unit.starts_with("files/");
    SyncConflict {
        at,
        key: c.unit.clone(),
        title: title(&c.unit, c.kept.as_ref()),
        kept: c.kept.as_ref().map(|v| show(&c.unit, v)),
        kept_from: name(&c.kept_from),
        lost: c.lost.as_ref().map(|v| show(&c.unit, v)),
        lost_from: name(&c.lost_from),
        lost_sha1: c.lost.as_ref().filter(|_| file).map(|v| v.v.clone()),
    }
}

/// Join two versions of a config file by the lines each side changed.
fn join_text(ctx: &App, unit: &str, base: &str, winner: &Val, loser: &Val) -> Option<(Val, bool)> {
    let path = unit.strip_prefix("files/")?;
    let read = |h: &str| textdiff::as_text(ctx.store.read(h).ok()?);
    let m = textdiff::merge3(&read(base)?, &read(&winner.v)?, &read(&loser.v)?);
    // Joining lines can break a format; whoever wins is at least a file that worked.
    if textdiff::settings(path, &read(&winner.v)?).is_some() && textdiff::settings(path, &m.text).is_none() {
        return None;
    }
    let v = keep_bytes(ctx, m.text.as_bytes()).ok()?;
    Some((Val { v, size: m.text.len() as u64, at: winner.at, info: winner.info.clone() }, m.conflicts > 0))
}

/// Work for one instance, decided but not done.
struct Job {
    side: Side,
    here: Units,
    steps: Vec<(String, Option<Val>, Step)>,
}

fn job(ctx: &App, id: &str, here: Units, due: Vec<(String, Option<Val>)>) -> Result<Job> {
    let side = Side::of(&*ctx.instances.get(id)?);
    let options = Options::load(&ctx.paths.game_dir(id).join("options.txt"))?;
    let steps = due
        .into_iter()
        .map(|(u, v)| {
            let s = step(&side, &u, v.as_ref(), &options, &here);
            (u, v, s)
        })
        .collect();
    Ok(Job { side, here, steps })
}

/// The version of a mod made for an instance, when it differs from what is there.
async fn resolve(ctx: &Ctx, side: &Side, unit: &str, val: &Val, here: &Units) -> Result<Result<(Pick, String), Text>> {
    let e: ContentEntry = serde_json::from_value(val.info["entry"].clone())?;
    let Some(o) = e.origin else {
        return Ok(Err(text!("sync.skip.localMod", "Nobody knows where this mod came from, and the file is for another version.")));
    };
    if here.contains_key(unit) {
        // Updating is the job of the updates page; syncing only makes sure that the mod is there.
        return Ok(Err(text!("sync.skip.hasMod", "It is already installed, in the version for this instance.")));
    }
    let q = VersionQuery { game_versions: vec![side.mc.clone()], loaders: side.accepts.clone() };
    let list = source::get(ctx, &o.provider)?.versions(ctx, &o.project_id, &q).await?;
    // Some catalogues answer with more than what was asked for.
    Ok(match source::best(list.into_iter().filter(|v| q.accepts(v)).collect()) {
        Some(v) => Ok((Pick { provider: o.provider, project_id: o.project_id, version_id: v.id.clone() }, v.number)),
        None => Err(text!(
            "sync.skip.noVersion",
            "There is no version for Minecraft {version} with {loader}.",
            version = side.mc,
            loader = side.loader.clone().unwrap_or_default()
        )),
    })
}

/// Mods that have to be downloaded, and what the plan looks like to a person.
struct Ready {
    job: Job,
    picks: Vec<(String, Pick)>,
    changes: Vec<SyncChange>,
}

/// `online`: ask the catalogues for versions of mods. Without it those mods wait for the next
/// `sync.apply`, because a game that is starting must not wait for the network.
async fn ready(ctx: &Ctx, mut job: Job, online: bool) -> Result<Ready> {
    let mut picks = vec![];
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    for i in 0..job.steps.len() {
        if job.steps[i].2 != Step::OtherMod {
            continue;
        }
        let (unit, val) = (job.steps[i].0.clone(), job.steps[i].1.clone().unwrap_or_default());
        let answer = if !online && !job.here.contains_key(&unit) {
            Err(text!("sync.skip.later", "It has to be downloaded. Use \"Update now\"."))
        } else {
            match resolve(ctx, &job.side, &unit, &val, &job.here).await {
                Ok(a) => a,
                Err(e) => Err(text!("sync.skip.failed", "The catalogue did not answer: {reason}", reason = e.message)),
            }
        };
        match answer {
            Ok((p, number)) => {
                found.insert(unit.clone(), number);
                picks.push((unit, p));
            }
            Err(t) => job.steps[i].2 = Step::Skip(t),
        }
    }
    let changes = job
        .steps
        .iter()
        .filter(|(u, v, s)| !(matches!(s, Step::Clear) && v.is_none() && !job.here.contains_key(u)))
        .map(|(u, v, s)| {
            let after = match s {
                Step::Set { raw, .. } => Some(raw.clone()),
                Step::OtherMod => found.get(u).cloned(),
                _ => v.as_ref().map(|v| show(u, v)),
            };
            // Settings read best as the file has them, on both sides.
            let raw = |v: &Val| v.info["raw"].as_str().map_or_else(|| show(u, v), str::to_string);
            SyncChange {
                key: u.clone(),
                title: title(u, v.as_ref().or(job.here.get(u))),
                before: job.here.get(u).map(raw),
                after,
                skipped: if let Step::Skip(t) = s { Some(t.clone()) } else { None },
            }
        })
        .filter(|c| c.skipped.is_some() || c.before != c.after || !c.key.starts_with("options/"))
        .collect();
    Ok(Ready { job, picks, changes })
}

fn running(ctx: &Ctx, id: &str) -> bool {
    crate::timeline::ops::not_running(ctx, id).is_err()
}

/// Do the work in one instance. Returns what changed, read back from the disk.
async fn perform(ctx: &Ctx, r: Ready, items: &[SyncItem], reason: Text, task: &TaskCtx) -> Result<(SyncInstanceChanges, Vec<Done>, Units)> {
    let Ready { job, picks, mut changes } = r;
    let id = job.side.id.clone();
    let real = changes.iter().any(|c| c.skipped.is_none());
    let out = |changes, skipped| SyncInstanceChanges { instance: id.clone(), name: job.side.name.clone(), changes, skipped };
    if !real {
        return Ok((out(changes, None), vec![], job.here));
    }
    if running(ctx, &id) {
        return Err(Error::conflict(format!("{} is running", job.side.name)).hint("Close the game first."));
    }
    pumice_base::hooks::before_change(ctx, &id, reason).await;
    let (c, items) = (ctx.clone(), items.to_vec());
    let steps = job.steps.clone();
    let side = Side {
        accepts: job.side.accepts.clone(),
        id: id.clone(),
        name: job.side.name.clone(),
        mc: job.side.mc.clone(),
        loader: job.side.loader.clone(),
    };
    let touched_mods = steps.iter().any(|(u, _, s)| u.starts_with("mods/") && matches!(s, Step::SameMod | Step::Clear));
    let side = fsx::blocking(move || {
        let gate = c.ext::<StoreGate>();
        let _g = gate.0.read();
        units::write(&c, &side, &steps)?;
        Ok(side)
    })
    .await?;
    for (unit, p) in &picks {
        task.check()?;
        if let Err(e) = install_exact(ctx, &id, vec![p.clone()], task).await {
            if e.is_cancelled() {
                return Err(e);
            }
            if let Some(c) = changes.iter_mut().find(|c| c.key == *unit) {
                c.skipped = Some(text!("sync.skip.download", "It could not be installed: {reason}", reason = e.message));
            }
        }
    }
    if touched_mods {
        pumice_content::scan::scan(ctx, &id).await?;
    }
    let c = ctx.clone();
    let now = fsx::blocking(move || units::read(&c, &side, &items)).await?;
    let done = job
        .steps
        .iter()
        .filter(|(_, _, s)| !matches!(s, Step::Skip(_)))
        .map(|(u, ..)| Done { unit: u.clone(), before: job.here.get(u).cloned(), after: now.get(u).cloned() })
        .filter(|d| d.before.as_ref().map(|v| &v.v) != d.after.as_ref().map(|v| &v.v))
        .collect();
    Ok((out(changes, None), done, now))
}

async fn read(ctx: &Ctx, id: &str, items: &[SyncItem]) -> Result<Units> {
    if items.iter().any(|i| matches!(i, SyncItem::Mods { .. })) {
        pumice_content::scan::scan(ctx, id).await?;
    }
    let (c, id, items) = (ctx.clone(), id.to_string(), items.to_vec());
    fsx::blocking(move || {
        let gate = c.ext::<StoreGate>();
        let _g = gate.0.read();
        units::read(&c, &Side::of(&*c.instances.get(&id)?), &items)
    })
    .await
}

fn left_out(ctx: &App, id: &str, why: Text) -> SyncInstanceChanges {
    let name = ctx.instances.get(id).map_or_else(|_| id.to_string(), |i| i.name.clone());
    SyncInstanceChanges { instance: id.into(), name, changes: vec![], skipped: Some(why) }
}

/// Copy the values of one instance into others.
#[allow(clippy::too_many_arguments)] // Two callers; a struct would only repeat the names.
async fn copy(
    ctx: &Ctx,
    from: &str,
    to: &[String],
    items: &[SyncItem],
    group: Option<String>,
    name: Text,
    dry: bool,
    task: &TaskCtx,
) -> Result<SyncReport> {
    items.iter().try_for_each(SyncItem::check)?;
    let source = read(ctx, from, items).await?;
    let mut rep = SyncReport::default();
    let mut rec = new_record(ctx, group, name.clone());
    task.total(to.len() as u64, pumice_base::tasks::Unit::Items);
    for id in to.iter().filter(|t| *t != from) {
        task.check()?;
        let side = ctx.instances.get(id)?.name.clone();
        task.stage(text!("sync.stage.instance", "Syncing {name}", name = side));
        let here = read(ctx, id, items).await?;
        let due =
            source.iter().filter(|(u, v)| here.get(*u).map(|h| &h.v) != Some(&v.v)).map(|(u, v)| (u.clone(), Some(v.clone()))).collect();
        let (c, i) = (ctx.clone(), id.clone());
        let job = fsx::blocking(move || job(&c, &i, here, due)).await?;
        let r = ready(ctx, job, true).await?;
        if dry {
            rep.instances.push(SyncInstanceChanges { instance: id.clone(), name: side, changes: r.changes, skipped: None });
        } else if running(ctx, id) {
            rep.instances.push(left_out(ctx, id, text!("sync.skip.running", "Its game is running.")));
        } else {
            let (x, done, _) = perform(ctx, r, items, name.clone(), task).await?;
            rep.instances.push(x);
            rec.instances.insert(id.clone(), done);
        }
        task.advance(1);
    }
    finish(ctx, rec, &mut rep).await?;
    Ok(rep)
}

fn new_record(ctx: &App, group: Option<String>, title: Text) -> Record {
    let at = now_ms();
    let dir = root(ctx).join("history");
    let id = (at..).map(|n| format!("{n:x}")).find(|i| !dir.join(format!("{i}.json")).exists()).unwrap_or_default();
    Record { id, at, group, title, instances: BTreeMap::new(), conflicts: vec![], undone: false }
}

async fn finish(ctx: &Ctx, mut rec: Record, rep: &mut SyncReport) -> Result<()> {
    rec.instances.retain(|_, v| !v.is_empty());
    rec.conflicts = rep.conflicts.clone();
    if rec.instances.is_empty() && rec.conflicts.is_empty() {
        return Ok(());
    }
    if !rec.instances.is_empty() {
        rep.history = Some(rec.id.clone());
    }
    let c = ctx.clone();
    fsx::blocking(move || keep_record(&c, &rec)).await
}

/// Which parts of a live sync to do.
#[derive(Debug, Clone, Default)]
struct Plan {
    /// Members whose changes are taken in.
    pull: Vec<String>,
    /// Members that are given what they lack.
    push: Vec<String>,
    /// Changes happened now, not when the disk says.
    just_now: bool,
    online: bool,
    dry: bool,
}

async fn merge_group(ctx: &Ctx, g: &SyncGroup, plan: Plan, task: &TaskCtx) -> Result<SyncReport> {
    let (c, id) = (ctx.clone(), g.id.clone());
    let mut st = fsx::blocking(move || state(&c, &id)).await?;
    let mut rep = SyncReport::default();
    let name = text!("sync.reason", "Before syncing \"{name}\"", name = g.name);
    let mut rec = new_record(ctx, Some(g.id.clone()), name.clone());
    let exists = |i: &&String| ctx.instances.get(i).is_ok();
    // The source speaks first, whoever starts the sync.
    let mut order: Vec<String> = vec![];
    if !st.members.get(&g.source).is_some_and(|m| m.joined) {
        order.push(g.source.clone());
    }
    for i in plan.pull.iter().chain(&plan.push) {
        if !order.contains(i) {
            order.push(i.clone());
        }
    }
    let mut seen: BTreeMap<String, Units> = BTreeMap::new();
    for id in order.iter().filter(exists) {
        let here = read(ctx, id, &g.items).await?;
        let (c, i, deletes, now) = (ctx.clone(), id.clone(), g.deletes, plan.just_now.then(now_ms));
        let (next, clashes, here) = fsx::blocking(move || {
            let join = |u: &str, base: &str, w: &Val, l: &Val| join_text(&c, u, base, w, l);
            let clashes = merge::pull(&mut st, &i, &here, &Rules { deletes, now, join: &join });
            Ok((st, clashes, here))
        })
        .await?;
        st = next;
        rep.conflicts.extend(clashes.iter().map(|x| conflict(ctx, x, rec.at)));
        seen.insert(id.clone(), here);
    }
    task.total(plan.push.len() as u64, pumice_base::tasks::Unit::Items);
    let mut problem = Ok(());
    for id in plan.push.iter().filter(exists) {
        if let Err(e) = task.check() {
            problem = Err(e);
            break;
        }
        if running(ctx, id) && !plan.dry {
            rep.instances.push(left_out(ctx, id, text!("sync.skip.running", "Its game is running.")));
            continue;
        }
        let here = seen.remove(id).unwrap_or_default();
        let due = merge::due(&st, id, &here, |u| g.items.iter().any(|i| i.covers(u)));
        if due.is_empty() {
            task.advance(1);
            continue;
        }
        let (c, i) = (ctx.clone(), id.clone());
        let job = fsx::blocking(move || job(&c, &i, here, due)).await?;
        task.stage(text!("sync.stage.instance", "Syncing {name}", name = job.side.name));
        let r = ready(ctx, job, plan.online).await?;
        if plan.dry {
            rep.instances.push(SyncInstanceChanges {
                instance: id.clone(),
                name: r.job.side.name.clone(),
                changes: r.changes,
                skipped: None,
            });
            continue;
        }
        // Mods left for later must be offered again; everything else had its chance.
        let later: Vec<String> = r
            .changes
            .iter()
            .filter(|c| c.skipped.as_ref().is_some_and(|t| matches!(t.key.as_str(), "sync.skip.later" | "sync.skip.failed")))
            .map(|c| c.key.clone())
            .collect();
        let offered: Vec<String> = r.job.steps.iter().map(|s| s.0.clone()).filter(|u| !later.contains(u)).collect();
        match perform(ctx, r, &g.items, name.clone(), task).await {
            Ok((x, done, now)) => {
                let failed: Vec<&str> = x
                    .changes
                    .iter()
                    .filter(|c| c.skipped.as_ref().is_some_and(|t| t.key == "sync.skip.download"))
                    .map(|c| c.key.as_str())
                    .collect();
                let offered: Vec<String> = offered.into_iter().filter(|u| !failed.contains(&u.as_str())).collect();
                merge::settle(&mut st, id, &offered, &now);
                rec.instances.insert(id.clone(), done);
                rep.instances.push(x);
            }
            Err(e) => {
                // One instance with a problem does not stop the others.
                rep.instances.push(left_out(ctx, id, text!("sync.skip.error", "{reason}", reason = e.message)));
                if e.is_cancelled() {
                    problem = Err(e);
                    break;
                }
            }
        }
        task.advance(1);
    }
    if plan.dry {
        return Ok(rep);
    }
    st.last_sync = Some(now_ms());
    let (c, id) = (ctx.clone(), g.id.clone());
    fsx::blocking(move || fsx::write_json(&state_file(&c, &id), &st)).await?;
    finish(ctx, rec, &mut rep).await?;
    problem.map(|_| rep)
}

/// Sync a whole group now.
pub async fn apply(ctx: &Ctx, group: &str, dry: bool, task: &TaskCtx) -> Result<SyncReport> {
    let turn = ctx.ext::<Turn>();
    let _t = turn.0.lock().await;
    let g = load(ctx, group)?;
    match g.mode {
        SyncMode::Once => {
            let title = text!("sync.reason", "Before syncing \"{name}\"", name = g.name);
            let to: Vec<String> = g.members.iter().filter(|m| ctx.instances.get(m).is_ok()).cloned().collect();
            copy(ctx, &g.source, &to, &g.items, Some(g.id.clone()), title, dry, task).await
        }
        SyncMode::Live => {
            merge_group(ctx, &g, Plan { pull: g.members.clone(), push: g.members.clone(), just_now: false, online: true, dry }, task).await
        }
    }
}

pub async fn copy_once(ctx: &Ctx, p: &SyncCopyParams, dry: bool, task: &TaskCtx) -> Result<SyncReport> {
    let turn = ctx.ext::<Turn>();
    let _t = turn.0.lock().await;
    let from = ctx.instances.find(&p.from)?;
    let to = members(ctx, &p.to)?;
    if p.items.is_empty() || !to.iter().any(|t| *t != from.id) {
        return Err(Error::invalid("Choose what to copy and at least one other instance"));
    }
    copy(ctx, &from.id, &to, &p.items, None, text!("sync.reason.copy", "Before copying from {name}", name = from.name), dry, task).await
}

/// Put back what a sync replaced. Things changed since then are left alone and reported.
pub async fn undo(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<SyncReport> {
    let turn = ctx.ext::<Turn>();
    let _t = turn.0.lock().await;
    let file = root(ctx).join("history").join(format!("{}.json", id_ok(id)?));
    let mut rec: Record = fsx::read_json_opt(&file)?.ok_or_else(|| Error::not_found("This sync is not in the history any more"))?;
    if rec.undone {
        return Err(Error::conflict("This sync was already undone"));
    }
    if let Some(i) = rec.instances.keys().find(|i| running(ctx, i)) {
        return Err(Error::conflict(format!("{} is running", ctx.instances.get(i)?.name)).hint("Close the game first."));
    }
    let mut rep = SyncReport::default();
    let mut st = match &rec.group {
        Some(g) if load(ctx, g).is_ok() => Some((g.clone(), state(ctx, g)?)),
        _ => None,
    };
    for (inst, done) in &rec.instances {
        if ctx.instances.get(inst).is_err() {
            rep.instances.push(left_out(ctx, inst, text!("sync.skip.deleted", "The instance was deleted.")));
            continue;
        }
        let items: Vec<SyncItem> = done.iter().map(|d| only(&d.unit)).collect();
        let here = read(ctx, inst, &items).await?;
        let (side, now) = (Side::of(&*ctx.instances.get(inst)?), &here);
        let steps: Vec<(String, Option<Val>, Step)> = done
            .iter()
            .map(|d| {
                let same = now.get(&d.unit).map(|v| &v.v) == d.after.as_ref().map(|v| &v.v);
                let step = match &d.before {
                    _ if !same => Step::Skip(text!("sync.skip.changed", "It was changed again since then.")),
                    None => Step::Clear,
                    Some(v) => match (d.unit.split_once('/').map_or("", |(k, _)| k), v.info["key"].as_str(), v.info["raw"].as_str()) {
                        ("options", Some(k), Some(r)) => Step::Set { key: k.into(), raw: r.into() },
                        ("servers", ..) => Step::Server,
                        ("mods", ..) => Step::SameMod,
                        _ => Step::File,
                    },
                };
                (d.unit.clone(), d.before.clone(), step)
            })
            .collect();
        let units: Vec<String> = done.iter().map(|d| d.unit.clone()).collect();
        let r = ready(ctx, Job { side, here, steps }, false).await?;
        let (x, _, now) = perform(ctx, r, &items, text!("sync.reason.undo", "Before undoing a sync"), task).await?;
        if let Some((_, st)) = &mut st {
            // The group's value counts as refused here, or the next launch would bring it back.
            merge::settle(st, inst, &units, &now);
        }
        rep.instances.push(x);
    }
    if let Some((g, st)) = &st {
        fsx::write_json(&state_file(ctx, g), st)?;
    }
    rec.undone = true;
    fsx::write_json(&file, &rec)?;
    announce(ctx);
    Ok(rep)
}

/// A choice that covers exactly one piece.
fn only(unit: &str) -> SyncItem {
    match unit.split_once('/') {
        Some(("options", k)) => SyncItem::Options { categories: vec![], keys: vec![k.into()], except: vec![] },
        Some(("servers", _)) => SyncItem::Servers,
        Some(("mods", p)) => SyncItem::Mods { projects: vec![p.into()] },
        Some((_, p)) => SyncItem::Path { path: p.into() },
        None => SyncItem::Path { path: unit.into() },
    }
}

pub fn history(ctx: &App, p: &SyncHistoryParams) -> Result<Vec<SyncHistoryEntry>> {
    let inst = p.instance.as_ref().map(|i| ctx.instances.find(i).map(|i| i.id.clone())).transpose()?;
    Ok(records(ctx)
        .into_iter()
        .filter(|r| p.group.is_none() || r.group == p.group)
        .filter(|r| inst.as_ref().is_none_or(|i| r.instances.contains_key(i)))
        .map(|r| SyncHistoryEntry {
            instances: r
                .instances
                .iter()
                .map(|(i, done)| SyncInstanceChanges {
                    instance: i.clone(),
                    name: ctx.instances.get(i).map_or_else(|_| i.clone(), |x| x.name.clone()),
                    changes: done
                        .iter()
                        .map(|d| SyncChange {
                            key: d.unit.clone(),
                            title: title(&d.unit, d.after.as_ref().or(d.before.as_ref())),
                            before: d.before.as_ref().map(|v| show(&d.unit, v)),
                            after: d.after.as_ref().map(|v| show(&d.unit, v)),
                            skipped: None,
                        })
                        .collect(),
                    skipped: None,
                })
                .collect(),
            id: r.id,
            at: r.at,
            group: r.group,
            title: r.title,
            conflicts: r.conflicts,
            undone: r.undone,
        })
        .collect())
}

/// What an instance can share, with sizes. Reads names and sizes, not contents.
pub fn catalogue(ctx: &App, inst: &Instance) -> Result<SyncCatalog> {
    let game = ctx.paths.game_dir(&inst.id);
    let side = Side::of(inst);
    let mut items = vec![];
    let every = SyncItem::Options { categories: OptionCategory::ALL.to_vec(), keys: vec![], except: vec![] };
    let options = units::read(ctx, &side, &[every])?;
    for cat in OptionCategory::ALL {
        let list: Vec<SyncOption> = options
            .iter()
            .filter_map(|(u, v)| Some((u.strip_prefix("options/")?, v)))
            .filter(|(k, _)| catalog::canonical(k).is_some_and(|(_, c)| c == cat))
            .map(|(k, v)| SyncOption { key: k.into(), value: v.v.clone(), category: cat })
            .collect();
        if !list.is_empty() {
            let item = SyncItem::Options { categories: vec![cat], keys: vec![], except: vec![] };
            items.push(SyncCatalogItem { item, title: cat.title(), count: list.len() as u32, bytes: 0, options: list });
        }
    }
    let mut add = |item: SyncItem, title: Text, count: usize, bytes: u64| {
        if count > 0 {
            items.push(SyncCatalogItem { item, title, count: count as u32, bytes, options: vec![] });
        }
    };
    let servers = units::read(ctx, &side, &[SyncItem::Servers]).unwrap_or_default();
    add(SyncItem::Servers, text!("sync.item.servers", "Multiplayer servers"), servers.len(), 0);
    let lock = ContentLock::load(ctx, &inst.id)?;
    let mods: Vec<&ContentEntry> =
        lock.entries.iter().filter(|e| e.kind == pumice_base::content::ContentKind::Mod && units::mod_key(e).is_some()).collect();
    add(SyncItem::Mods { projects: vec![] }, text!("sync.item.mods", "All mods"), mods.len(), mods.iter().map(|m| m.size).sum());

    // One entry per pack: that is how people think of them.
    let packs = |top: &str| -> Vec<(String, usize, u64)> {
        let mut out: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        for s in crate::files::walk(&game, top).unwrap_or_default() {
            let rest = s.path[top.len()..].trim_start_matches('/');
            let name = rest.split('/').next().unwrap_or(rest).to_string();
            let e = out.entry(name).or_default();
            *e = (e.0 + 1, e.1 + s.size);
        }
        out.into_iter().map(|(k, (n, b))| (k, n, b)).collect()
    };
    let sum = |v: &[(String, usize, u64)]| (v.len(), v.iter().map(|x| x.2).sum::<u64>());
    let res = packs("resourcepacks");
    let (n, b) = sum(&res);
    add(SyncItem::ResourcePacks { names: vec![] }, text!("sync.item.resourcePacks", "All resource packs"), n, b);
    if n > 1 {
        res.iter().for_each(|(k, _, b)| add(SyncItem::ResourcePacks { names: vec![k.clone()] }, Text::raw(k.clone()), 1, *b));
    }
    let shaders: Vec<_> = packs("shaderpacks").into_iter().filter(|(k, ..)| !k.ends_with(".txt")).collect();
    let (n, b) = sum(&shaders);
    add(SyncItem::ShaderPacks { names: vec![] }, text!("sync.item.shaderPacks", "All shader packs and their settings"), n, b);
    if n > 1 {
        shaders.iter().for_each(|(k, _, b)| add(SyncItem::ShaderPacks { names: vec![k.clone()] }, Text::raw(k.clone()), 1, *b));
    }
    for (item, title, tops) in [
        (SyncItem::Datapacks, text!("sync.item.datapacks", "Shared data packs"), &["datapacks", "global_packs"][..]),
        (SyncItem::Screenshots, text!("sync.item.screenshots", "Screenshots"), &["screenshots"]),
        (SyncItem::Schematics, text!("sync.item.schematics", "Schematics"), &["schematics", "config/worldedit/schematics"]),
    ] {
        let all: Vec<_> = tops.iter().flat_map(|t| packs(t)).collect();
        add(item, title, all.iter().map(|x| x.1).sum(), all.iter().map(|x| x.2).sum());
    }
    let configs = packs("config");
    let (_, b) = sum(&configs);
    add(
        SyncItem::Config { paths: vec!["config".into()] },
        text!("sync.item.config", "Settings of all mods"),
        configs.iter().map(|c| c.1).sum(),
        b,
    );
    for (k, n, b) in configs {
        // `sodium-options.json` and `iris.properties` belong to the mod whose id they start with.
        let stem = pumice_content::model::squash(k.split('.').next().unwrap_or(&k));
        let owner = mods
            .iter()
            .flat_map(|m| m.mod_ids.first().map(|i| (pumice_content::model::squash(i), &m.name)))
            .filter(|(i, _)| i.len() > 2 && stem.starts_with(i.as_str()))
            .max_by_key(|(i, _)| i.len());
        let title = match owner {
            Some((_, name)) => text!("sync.item.modConfig", "{mod} ({file})", mod = name, file = k),
            None => Text::raw(k.clone()),
        };
        add(SyncItem::Config { paths: vec![format!("config/{k}")] }, title, n, b);
    }
    for (path, title) in [
        ("hotbar.nbt", text!("sync.item.hotbars", "Saved creative hotbars")),
        ("command_history.txt", text!("sync.item.commands", "Command history")),
        ("XaeroWaypoints", text!("sync.item.xaero", "Xaero's waypoints")),
        ("xaero", text!("sync.item.xaeroMaps", "Xaero's maps and waypoints")),
        ("journeymap", text!("sync.item.journeymap", "JourneyMap maps and waypoints")),
    ] {
        let s = crate::files::walk(&game, path)?;
        add(SyncItem::Path { path: path.into() }, title, s.len(), s.iter().map(|x| x.size).sum());
    }
    Ok(SyncCatalog { instance: inst.id.clone(), items })
}

pub fn register(r: &mut Registry) {
    use Scope::{InstancesRead, InstancesWrite};
    r.add(
        "sync.catalog",
        InstancesRead,
        "What an instance can share with others, with names and sizes.",
        |ctx, p: SyncCatalogParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            fsx::blocking(move || catalogue(&ctx, &inst)).await
        },
    );
    r.add("sync.groups", InstancesRead, "Groups of instances that share settings or files.", |ctx, _: NoParams| async move {
        fsx::blocking(move || {
            let all = records(&ctx);
            groups(&ctx)?
                .into_iter()
                .map(|g| {
                    let conflicts =
                        all.iter().filter(|r| r.group.as_ref() == Some(&g.id)).flat_map(|r| r.conflicts.clone()).take(20).collect();
                    Ok(SyncGroupInfo { last_sync: state(&ctx, &g.id)?.last_sync, conflicts, group: g })
                })
                .collect::<Result<Vec<_>>>()
        })
        .await
    });
    r.add(
        "sync.create",
        InstancesWrite,
        "Create a sync group. Nothing is copied until `sync.apply` or the next launch of a member.",
        |ctx, p: SyncCreateParams| async move { fsx::blocking(move || create(&ctx, p)).await },
    );
    r.add("sync.update", InstancesWrite, "Change a sync group. Absent fields stay as they are.", |ctx, p: SyncUpdateParams| async move {
        let turn = ctx.ext::<Turn>();
        let _t = turn.0.lock().await;
        let c = ctx.clone();
        fsx::blocking(move || update(&c, p)).await
    });
    r.add("sync.delete", InstancesWrite, "Delete a sync group. The instances keep what they have.", |ctx, p: SyncGroupParams| async move {
        let turn = ctx.ext::<Turn>();
        let _t = turn.0.lock().await;
        let c = ctx.clone();
        fsx::blocking(move || {
            let g = load(&c, &p.group)?;
            fsx::remove_all(&state_file(&c, &g.id))?;
            fsx::remove_all(&root(&c).join(format!("{}.json", g.id)))?;
            announce(&c);
            Ok(Ok_::Yes)
        })
        .await
    });
    r.add(
        "sync.preview",
        InstancesRead,
        "Exactly what a sync would change in each instance, without doing it.",
        |ctx, p: SyncPreviewParams| async move {
            match (p.group, p.from) {
                (Some(g), None) => apply(&ctx, &g, true, &TaskCtx::silent()).await,
                (None, Some(from)) => copy_once(&ctx, &SyncCopyParams { from, to: p.to, items: p.items }, true, &TaskCtx::silent()).await,
                _ => Err(Error::invalid("Give either a group, or `from`, `to` and `items`")),
            }
        },
    );
    r.add("sync.apply", InstancesWrite, "Sync a group now. The result is a SyncReport.", |ctx, p: SyncGroupParams| async move {
        let g = load(&ctx, &p.group)?;
        let spec = TaskSpec::new("sync.apply", text!("task.sync.apply", "Syncing \"{name}\"", name = g.name)).subject(&g.id);
        Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { apply(&ctx, &g.id, false, &t).await }))
    });
    r.add(
        "sync.copy",
        InstancesWrite,
        "Copy chosen things from one instance to others, once. The result is a SyncReport.",
        |ctx, p: SyncCopyParams| async move {
            let from = ctx.instances.find(&p.from)?;
            p.items.iter().try_for_each(SyncItem::check)?;
            let spec = TaskSpec::new("sync.copy", text!("task.sync.copy", "Copying from {name}", name = from.name)).subject(&from.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { copy_once(&ctx, &p, false, &t).await }))
        },
    );
    r.add(
        "sync.history",
        InstancesRead,
        "Past syncs with every value they changed, newest first.",
        |ctx, p: SyncHistoryParams| async move { fsx::blocking(move || history(&ctx, &p)).await },
    );
    r.add(
        "sync.undo",
        InstancesWrite,
        "Put back what a sync changed, except for things changed again since. The result is a SyncReport.",
        |ctx, p: SyncUndoParams| async move {
            let spec = TaskSpec::new("sync.undo", text!("task.sync.undo", "Undoing a sync"));
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { undo(&ctx, &p.id, &t).await }))
        },
    );
}

#[cfg(test)]
mod tests;
