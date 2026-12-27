//! Forgetting old snapshots and freeing the store.

use super::ops::{self, lock_of};
use super::repo::{Repo, Snapshot};
use crate::files::StoreGate;
use parking_lot::Mutex;
use pumice_base::content::ContentLock;
use pumice_base::prelude::*;
use pumice_base::store::Collecting;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, SystemTime};

/// Which snapshots to keep. Pinned and named ones, the end of every branch and the last one that
/// worked always stay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Retention {
    /// The newest ones, whatever their age.
    pub keep_last: u32,
    /// One per day for this many days.
    pub daily: u32,
    /// One per week for this many weeks after that.
    pub weekly: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self { keep_last: 40, daily: 14, weekly: 26 }
    }
}

const DAY: i64 = 86_400_000;

/// Snapshots the policy lets go of.
pub fn expired(all: &[Snapshot], tips: &HashSet<String>, p: &Retention, now: i64) -> Vec<String> {
    let mut keep: HashSet<&str> = tips.iter().map(String::as_str).collect();
    keep.extend(all.iter().filter(|s| s.pinned || s.label.is_some()).map(|s| s.id.as_str()));
    keep.extend(all.iter().rev().find(|s| s.worked()).map(|s| s.id.as_str()));
    keep.extend(all.iter().rev().take(p.keep_last as usize).map(|s| s.id.as_str()));
    // The last one of each period says how that period ended.
    let mut days = HashSet::new();
    let mut weeks = HashSet::new();
    for s in all.iter().rev() {
        let age = now - s.at;
        if age < p.daily as i64 * DAY {
            if days.insert(s.at.div_euclid(DAY)) {
                keep.insert(&s.id);
            }
        } else if age < p.daily as i64 * DAY + p.weekly as i64 * 7 * DAY && weeks.insert(s.at.div_euclid(7 * DAY)) {
            keep.insert(&s.id);
        }
    }
    all.iter().filter(|s| !keep.contains(s.id.as_str())).map(|s| s.id.clone()).collect()
}

type Extra = Arc<dyn Fn(&Ctx) -> Result<HashSet<String>> + Send + Sync>;

/// Crates that refer to objects from places the collector does not know.
#[derive(Default)]
pub struct Protectors(Mutex<Vec<Extra>>);

/// Name more objects that must never be collected. JSON files below the data folder and below
/// each instance are found without this.
pub fn protect(ctx: &Ctx, f: impl Fn(&Ctx) -> Result<HashSet<String>> + Send + Sync + 'static) {
    ctx.ext::<Protectors>().0.lock().push(Arc::new(f));
}

/// Folders of the data root that never refer to objects, or are too big to read.
const SKIP: &[&str] = &["store", "meta", "cache", "java", "tmp", "logs", "backups", "EBWebView"];

/// Instances folders used so far, each with the instances that have a history there. Another folder
/// in the settings does not move anything, so the histories in the old one still need their objects.
type Folders = BTreeMap<PathBuf, BTreeSet<String>>;

fn folders_file(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("history-folders.json")
}

/// What this process has written down already, so that it is not read again for every snapshot.
#[derive(Default)]
pub struct Noted(Mutex<HashSet<String>>);

/// Remember where the history of an instance is.
pub fn note(ctx: &Ctx, id: &str) -> Result<()> {
    let noted = ctx.ext::<Noted>();
    let mut noted = noted.0.lock();
    if noted.contains(id) {
        return Ok(());
    }
    let mut all: Folders = fsx::read_json_opt(&folders_file(ctx))?.unwrap_or_default();
    if all.entry(ctx.paths.instances().to_path_buf()).or_default().insert(id.to_string()) {
        fsx::write_json(&folders_file(ctx), &all)?;
    }
    noted.insert(id.to_string());
    Ok(())
}

/// Every instances folder whose histories count. Fails when one is out of reach, for example on a
/// drive that is not connected: nobody can tell what its histories need.
fn folders(ctx: &Ctx) -> Result<Vec<PathBuf>> {
    let mut known: Folders = fsx::read_json_opt(&folders_file(ctx))?.unwrap_or_default();
    let mut here: Vec<PathBuf> = vec![ctx.paths.instances().to_path_buf()];
    let usual = ctx.paths.root().join("instances");
    here.extend(Some(usual).into_iter().chain(known.keys().cloned()).filter(|d| d.is_dir()));
    here.sort();
    here.dedup();
    // Deleted instances must not hold up the clean-up once their folder is gone too.
    let before = known.clone();
    for (dir, ids) in known.iter_mut().filter(|(d, _)| here.contains(d)) {
        ids.retain(|id| std::fs::symlink_metadata(dir.join(id)).is_ok());
    }
    for (dir, ids) in before.iter().filter(|(d, _)| !here.contains(d)) {
        // Moved by hand: everything it had is somewhere else now.
        let found: Option<Vec<_>> =
            ids.iter().map(|id| here.iter().find(|h| h.join(id).join("timeline").is_dir()).map(|h| (h.clone(), id.clone()))).collect();
        let Some(found) = found else {
            return Err(Error::conflict(format!(
                "The instances folder {} is not available, and its histories need their files",
                dir.display()
            ))
            .key("error.timeline.folderMissing")
            .hint(format!("Connect the drive. If you deleted that folder for good, remove it from {}.", folders_file(ctx).display()))
            .details(json!({ "path": dir })));
        };
        known.remove(dir);
        for (home, id) in found {
            known.entry(home).or_default().insert(id);
        }
    }
    if known != before {
        ctx.ext::<Noted>().0.lock().clear();
        fsx::write_json(&folders_file(ctx), &known)?;
    }
    Ok(here)
}

/// Every SHA-1 written anywhere in a JSON file of the launcher. Reading the bytes instead of the
/// structure means that no file format can be forgotten or misread.
fn mentioned(ctx: &Ctx, out: &mut HashSet<String>) -> Result<()> {
    let folders = folders(ctx)?;
    for e in std::fs::read_dir(ctx.paths.root())? {
        let e = e?;
        // Names are only special at the top: an instance may well be called "java".
        if !folders.contains(&e.path()) && !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
            read_below(&e.path(), out)?;
        }
    }
    for folder in &folders {
        for inst in std::fs::read_dir(folder)? {
            let inst = inst?;
            // Follows links: people put big instances on another drive that way. A link that leads
            // nowhere is an error, because its history is out of reach.
            if !std::fs::metadata(inst.path()).with_ctx(|| format!("Looking into {}", inst.path().display()))?.is_dir() {
                continue;
            }
            for e in std::fs::read_dir(inst.path())? {
                let e = e?;
                if e.file_name() != "minecraft" {
                    read_below(&e.path(), out)?;
                }
            }
        }
    }
    Ok(())
}

fn read_below(path: &Path, out: &mut HashSet<String>) -> Result<()> {
    for e in walkdir::WalkDir::new(path).max_depth(5) {
        let e = e?;
        if !e.file_type().is_file() || e.path().extension().is_none_or(|x| x != "json") {
            continue;
        }
        let b = match std::fs::read(e.path()) {
            Ok(b) => b,
            Err(x) if x.kind() == std::io::ErrorKind::NotFound => continue,
            Err(x) => return Err(x).with_ctx(|| format!("Reading {}", e.path().display())),
        };
        hashes(&b, out);
    }
    Ok(())
}

fn hashes(b: &[u8], out: &mut HashSet<String>) {
    let mut start = 0;
    for i in 0..=b.len() {
        if b.get(i).is_some_and(u8::is_ascii_hexdigit) {
            continue;
        }
        if i - start == 40 {
            out.insert(String::from_utf8_lossy(&b[start..i]).to_ascii_lowercase());
        }
        start = i + 1;
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Collected {
    pub objects: u64,
    pub bytes: u64,
}

/// Objects added in the last hour may belong to an install that has not written its list yet.
pub const GRACE: Duration = Duration::from_secs(3600);

/// Delete the objects nothing refers to. Any doubt stops it before anything is deleted.
pub fn collect(ctx: &Ctx, grace: Duration) -> Result<Collected> {
    collect_with(ctx, grace, ctx.store.begin_collect()?)
}

fn collect_with(ctx: &Ctx, grace: Duration, collecting: Collecting) -> Result<Collected> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.write();
    let mut keep = HashSet::new();
    mentioned(ctx, &mut keep)?;
    let extra = ctx.ext::<Protectors>().0.lock().clone();
    for f in extra {
        keep.extend(f(ctx)?);
    }
    let now = SystemTime::now();
    let mut found = 0u64;
    for e in walkdir::WalkDir::new(ctx.paths.store()).min_depth(2).max_depth(2).into_iter().flatten() {
        let Ok(m) = e.metadata() else { continue };
        found += 1;
        // A copied file keeps its old modification time; its creation time is new.
        let newest = [m.modified().ok(), m.created().ok()].into_iter().flatten().max();
        if newest.is_none_or(|t| now.duration_since(t).unwrap_or_default() < grace) {
            keep.insert(e.file_name().to_string_lossy().into_owned());
        }
    }
    if found == 0 {
        return Ok(Collected::default());
    }
    let (objects, bytes) = collecting.sweep(&keep)?;
    Ok(Collected { objects, bytes })
}

/// Lists of files no snapshot uses any more.
fn sweep_trees(repo: &Repo) -> Result<()> {
    let used: HashSet<String> = repo.all()?.iter().flat_map(|s| s.trees.values().cloned()).collect();
    // A damaged snapshot is skipped by `all`; its lists must survive until it can be repaired.
    let files = std::fs::read_dir(repo.dir.join("snapshots")).map_or(0, |d| d.count());
    if files != repo.all()?.len() {
        return Ok(());
    }
    for e in std::fs::read_dir(repo.dir.join("trees")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(".json").is_some_and(|h| !used.contains(h)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Pruned {
    /// Snapshots forgotten, per instance.
    pub snapshots: BTreeMap<String, u32>,
    pub freed: Collected,
}

pub fn prune(ctx: &Ctx, ids: &[String], policy: &Retention, dry_run: bool, grace: Duration, task: &TaskCtx) -> Result<Pruned> {
    let mut out = Pruned::default();
    // Before anything is forgotten: snapshots without freed space would help nobody.
    let collecting = if dry_run {
        None
    } else {
        folders(ctx)?;
        Some(ctx.store.begin_collect()?)
    };
    for id in ids {
        task.check()?;
        let lock = lock_of(ctx, id);
        let _l = lock.lock();
        let repo = Repo::new(ctx, id);
        let all = repo.all()?;
        let mut keep: HashSet<String> = repo.state()?.branches.into_values().filter_map(|b| b.tip).collect();
        keep.extend(super::bisect::uses(&repo));
        let gone = expired(&all, &keep, policy, now_ms());
        if gone.is_empty() {
            continue;
        }
        out.snapshots.insert(id.clone(), gone.len() as u32);
        if !dry_run {
            ops::delete(ctx, id, &gone)?;
        }
    }
    let Some(collecting) = collecting else { return Ok(out) };
    task.stage(text!("timeline.stage.collecting", "Freeing space"));
    for i in ctx.instances.list() {
        let lock = lock_of(ctx, &i.id);
        let _l = lock.lock();
        sweep_trees(&Repo::new(ctx, &i.id))?;
    }
    out.freed = collect_with(ctx, grace, collecting)?;
    for i in ctx.instances.list() {
        let lock = lock_of(ctx, &i.id);
        let _l = lock.lock();
        let file = Repo::new(ctx, &i.id).index_file();
        if file.exists() {
            let mut ix = crate::files::Index::load(&file);
            ix.retain(|h| ctx.store.has(h));
            ix.save(&file)?;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub snapshots: u32,
    /// What the snapshots would take as full copies.
    pub full_bytes: u64,
    /// What the history of this instance really adds: files that nothing else uses today.
    pub extra_bytes: u64,
    /// Size of the lists themselves.
    pub list_bytes: u64,
    /// Snapshots the current policy would forget.
    pub prunable: u32,
}

pub fn usage(ctx: &Ctx, id: &str, policy: &Retention) -> Result<Usage> {
    let repo = Repo::new(ctx, id);
    let all = repo.all()?;
    let mut live: HashSet<String> = HashSet::new();
    for i in ctx.instances.list() {
        live.extend(ContentLock::load(ctx, &i.id).unwrap_or_default().entries.into_iter().map(|e| e.sha1));
    }
    live.extend(ops::capture(&repo, &[])?.moment.files.into_values().map(|r| r.sha1));
    let mut u = Usage { snapshots: all.len() as u32, list_bytes: fsx::dir_size(&repo.dir), ..Default::default() };
    let mut lists = HashSet::new();
    let mut seen = HashSet::new();
    for s in &all {
        u.full_bytes += s.bytes;
        for h in s.trees.values().filter(|h| lists.insert((*h).clone())) {
            for r in repo.tree(h)?.into_values() {
                if !live.contains(&r.sha1) && seen.insert(r.sha1) {
                    u.extra_bytes += r.size;
                }
            }
        }
    }
    let tips = repo.state()?.branches.into_values().filter_map(|b| b.tip).collect();
    u.prunable = expired(&all, &tips, policy, now_ms()).len() as u32;
    Ok(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_hashes_in_any_json() {
        let mut out = HashSet::new();
        let (a, b) = ("a".repeat(40), "0123456789ABCDEF0123456789abcdef01234567");
        hashes(format!(r#"{{"x":"{a}","y":["{b}"],"z":"{}"}}"#, "f".repeat(128)).as_bytes(), &mut out);
        assert_eq!(out, HashSet::from([a, b.to_lowercase()]));
        let mut out = HashSet::new();
        hashes("c".repeat(40).as_bytes(), &mut out);
        assert_eq!(out.len(), 1);
    }
}
