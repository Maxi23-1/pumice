//! `timeline.*`: the history of an instance, with branches. See [`repo`] for the files on disk.

pub mod bisect;
pub mod diff;
pub mod gc;
pub mod ops;
pub mod repo;

use bisect::*;
use diff::{Changes, FileChange, ItemChange};
use gc::{Retention, Usage};
use ops::{Take, lock_of};
use pumice_base::prelude::*;
use pumice_insight::stats;
use repo::*;
use std::collections::BTreeMap;

use crate::textdiff::KeyChange;

/// Name of this crate's section in the settings (`modules.history`).
const MODULE: &str = "history";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Prefs {
    retention: Retention,
}

pub fn retention(ctx: &Ctx) -> Retention {
    ctx.settings.module::<Prefs>(MODULE).retention
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineParams {
    pub instance: String,
}

/// A point in the history.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntry {
    pub id: String,
    pub parent: Option<String>,
    /// Branch on which it was taken.
    pub branch: String,
    pub at: i64,
    /// Why it was taken. For automatic ones, what was about to happen.
    pub reason: Text,
    pub author: Author,
    pub label: Option<String>,
    pub pinned: bool,
    /// Older snapshot whose state this one brought back.
    pub restored_from: Option<String>,
    pub mc_version: String,
    pub loader: Option<String>,
    pub files: u32,
    pub bytes: u64,
    /// Worlds recorded in it.
    pub worlds: Vec<String>,
    /// Compared with the parent.
    pub changes: Changes,
    pub outcomes: Vec<Outcome>,
    /// Sum of the outcomes. `crashed` wins only when no run worked.
    pub verdict: Option<OutcomeResult>,
}

impl From<Snapshot> for TimelineEntry {
    fn from(s: Snapshot) -> Self {
        let has = |r| s.outcomes.iter().any(|o| o.result == r);
        let verdict =
            [OutcomeResult::Worked, OutcomeResult::Crashed, OutcomeResult::Running, OutcomeResult::Unclear].into_iter().find(|r| has(*r));
        Self {
            worlds: s.worlds(),
            verdict,
            mc_version: s.setup.mc_version,
            loader: s.setup.loader.map(|l| format!("{} {}", l.kind.as_str(), l.version).trim().to_string()),
            id: s.id,
            parent: s.parent,
            branch: s.branch,
            at: s.at,
            reason: s.reason,
            author: s.author,
            label: s.label,
            pinned: s.pinned,
            restored_from: s.restored_from,
            files: s.files,
            bytes: s.bytes,
            changes: s.changes,
            outcomes: s.outcomes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBranch {
    pub name: String,
    pub tip: Option<String>,
    pub created_at: i64,
    pub current: bool,
    /// Snapshots from its tip back to the start.
    pub length: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Timeline {
    pub instance: String,
    pub branch: String,
    /// The snapshot the present grew from.
    pub head: Option<String>,
    /// What changed since `head`. Null when nothing did.
    pub pending: Option<Changes>,
    pub branches: Vec<TimelineBranch>,
    /// Newest first. Follow `parent` to draw the graph.
    pub entries: Vec<TimelineEntry>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineSnapshotParams {
    pub instance: String,
    /// Name shown in the history. Named snapshots are never cleaned up.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    /// Folders of worlds to record too. Large worlds take space every time they change.
    #[serde(default)]
    pub worlds: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SnapshotTaken {
    pub entry: TimelineEntry,
    /// False when the last snapshot already described the present.
    pub created: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineDiffParams {
    pub instance: String,
    /// Snapshot id, or `current`.
    pub from: String,
    /// Snapshot id, or `current`, which is the default.
    #[serde(default)]
    pub to: Option<String>,
    /// Settings or lines shown per file. 200 by default, 2000 at most.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TimelineDiff {
    pub from: String,
    pub to: String,
    pub changes: Changes,
    /// Mods, then resource packs, shader packs and data packs.
    pub items: Vec<ItemChange>,
    /// Every other file.
    pub files: Vec<FileChange>,
    /// Game version, loader and launch settings.
    pub setup: Vec<KeyChange>,
    /// Some files are listed without what changed inside, because there are too many.
    pub truncated: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineRestoreParams {
    pub instance: String,
    pub snapshot: String,
    /// Bring back only this: kinds (`mods`, `config`, `options`, `servers`, `resourcepacks`,
    /// `shaderpacks`, `datapacks`, `scripts`, `setup`), files, folders, or patterns such as
    /// `config/**/*.toml`. Worlds come back only when named here (`world` or `saves/<name>`).
    #[serde(default)]
    pub only: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineForkParams {
    pub instance: String,
    /// Snapshot id, or `current`.
    pub snapshot: String,
    /// Name of the new instance.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineBranchParams {
    pub instance: String,
    pub name: String,
    /// Where it starts. The present by default.
    #[serde(default)]
    pub from: Option<String>,
    /// Move to the new branch at once. Yes by default.
    #[serde(default)]
    pub switch: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineBranchNameParams {
    pub instance: String,
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineUpdateParams {
    pub instance: String,
    pub snapshot: String,
    /// Empty removes the name.
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineDeleteParams {
    pub instance: String,
    pub snapshots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TimelineDeleted {
    /// Their space is freed by the next `timeline.prune`.
    pub deleted: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePruneParams {
    /// All instances when absent.
    #[serde(default)]
    pub instance: Option<String>,
    /// Replaces the saved policy for this call.
    #[serde(default)]
    pub policy: Option<Retention>,
    /// Remember `policy` for the automatic clean-up as well.
    #[serde(default)]
    pub save_policy: bool,
    /// Only say what would go.
    #[serde(default)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TimelineUsage {
    #[serde(flatten)]
    pub usage: Usage,
    pub policy: Retention,
}

/// Run blocking work while holding the history of an instance.
async fn locked<T: Send + 'static>(ctx: &Ctx, id: &str, f: impl FnOnce(&Ctx, &str) -> Result<T> + Send + 'static) -> Result<T> {
    let (c, id) = (ctx.clone(), id.to_string());
    fsx::blocking(move || {
        let lock = lock_of(&c, &id);
        let _l = lock.lock();
        f(&c, &id)
    })
    .await
}

/// Bring `content.json` up to date, so that snapshots know mods by name. Never blocks for long.
async fn rescan(ctx: &Ctx, id: &str) {
    match tokio::time::timeout(std::time::Duration::from_secs(20), pumice_content::scan::scan(ctx, id)).await {
        Ok(Err(e)) => tracing::debug!(instance = id, "scan before a snapshot: {e}"),
        Err(_) => tracing::debug!(instance = id, "the scan took too long"),
        Ok(Ok(_)) => {}
    }
}

/// Take a snapshot. The entry point for other crates.
pub async fn snapshot(ctx: &Ctx, instance: &str, take: Take) -> Result<(Snapshot, bool)> {
    let id = ctx.instances.find(instance)?.id.clone();
    rescan(ctx, &id).await;
    locked(ctx, &id, move |c, i| ops::take(c, i, take)).await
}

/// Record what the instance looks like right before it starts, when it changed since last time.
pub async fn before_launch(ctx: &Ctx, id: &str) -> Result<()> {
    if crate::scratch::is(ctx, id) {
        return Ok(());
    }
    // An interrupted restore must be finished whatever the settings say.
    locked(ctx, id, |c, i| ops::recover(&Repo::new(c, i))).await?;
    if ctx.settings.get().game.auto_snapshots {
        snapshot(ctx, id, Take::auto(text!("timeline.reason.launch", "Before playing"))).await?;
    }
    Ok(())
}

/// Note that a run started on the present state. Returns the snapshot that describes it.
pub fn session_started(ctx: &Ctx, id: &str, session: &str, at: i64) -> Result<Option<String>> {
    let lock = lock_of(ctx, id);
    let _l = lock.lock();
    let repo = Repo::new(ctx, id);
    if !repo.dir.is_dir() {
        return Ok(None);
    }
    let Some(mut s) = ops::head_if_clean(&repo)? else { return Ok(None) };
    s.outcomes.push(Outcome { session: session.into(), at, result: OutcomeResult::Running, startup_ms: None, play_secs: 0, fps_avg: None });
    // The first runs and the latest say enough.
    if s.outcomes.len() > 20 {
        s.outcomes.remove(1);
    }
    repo.save(&s)?;
    ops::announce(ctx, id);
    Ok(Some(s.id))
}

pub fn set_outcome(ctx: &Ctx, id: &str, snapshot: &str, session: &str, f: impl FnOnce(&mut Outcome)) -> Result<()> {
    let lock = lock_of(ctx, id);
    let _l = lock.lock();
    let repo = Repo::new(ctx, id);
    let mut s = repo.get(snapshot)?;
    if let Some(o) = s.outcomes.iter_mut().find(|o| o.session == session) {
        f(o);
        repo.save(&s)?;
        ops::announce(ctx, id);
    }
    Ok(())
}

/// Copy what the statistics know about a run into its badge.
pub fn fill(o: &mut Outcome, r: &stats::db::SessionRow) {
    if r.ended_at.is_some() {
        o.result = if r.crashed {
            OutcomeResult::Crashed
        } else if r.ready_at.is_some() {
            OutcomeResult::Worked
        } else {
            OutcomeResult::Unclear
        };
    }
    o.startup_ms = r.startup_ms.or(o.startup_ms);
    o.play_secs = r.active_secs.max(o.play_secs);
    o.fps_avg = r.fps_avg.or(o.fps_avg);
}

/// Runs that outlived the launcher still say "running"; the statistics know better by now.
fn settle(repo: &Repo, s: &mut Snapshot) {
    let live = repo.ctx.ext::<stats::tracker::Live>().is_running(repo.id);
    let mut changed = false;
    for o in s.outcomes.iter_mut().filter(|o| o.result == OutcomeResult::Running && !live) {
        match stats::db::get(repo.ctx, &o.session) {
            Ok(Some(r)) if r.ended_at.is_some() => fill(o, &r),
            Ok(None) => o.result = OutcomeResult::Unclear,
            _ => continue,
        }
        changed = true;
    }
    if changed {
        let _ = repo.save(s);
    }
}

pub fn list(ctx: &Ctx, id: &str) -> Result<Timeline> {
    let repo = Repo::new(ctx, id);
    let st = repo.state()?;
    let mut all = repo.all()?;
    all.iter_mut().for_each(|s| settle(&repo, s));
    // A locked file must not hide the history.
    let pending = ops::pending(&repo).unwrap_or_else(|e| {
        tracing::debug!("comparing with the present: {e}");
        None
    });
    let branches = st
        .branches
        .iter()
        .map(|(name, b)| TimelineBranch {
            name: name.clone(),
            tip: b.tip.clone(),
            created_at: b.created_at,
            current: *name == st.branch,
            length: b.tip.as_ref().map_or(0, |t| repo.ancestors(&all, t).len() as u32),
        })
        .collect();
    let head = st.head().map(str::to_string);
    let entries = all.into_iter().rev().map(TimelineEntry::from).collect();
    Ok(Timeline { instance: id.into(), branch: st.branch, head, pending, branches, entries })
}

/// Files whose insides are compared in one answer.
const DEEP_FILES: usize = 300;

pub fn diff_of(ctx: &Ctx, id: &str, from: &str, to: &str, limit: usize) -> Result<TimelineDiff> {
    let repo = Repo::new(ctx, id);
    let (a, b, mut d) = ops::compare(ctx, ops::moment(&repo, from)?, ops::moment(&repo, to)?);
    let changes = diff::summary(ctx, &a, &b, &d);
    let truncated = d.files.len() > DEEP_FILES;
    for f in d.files.iter_mut().take(DEEP_FILES) {
        f.text = diff::text_change(ctx, &a, &b, &f.path, limit);
    }
    Ok(TimelineDiff { from: from.into(), to: to.into(), changes, items: d.items, files: d.files, setup: d.setup, truncated })
}

/// The bytes of a moment as a new instance. For the bisector and the lab.
pub async fn fork(ctx: &Ctx, instance: &str, snapshot: &str, name: String, mark: Value, task: &TaskCtx) -> Result<Arc<Instance>> {
    let id = ctx.instances.find(instance)?.id.clone();
    if snapshot == "current" {
        rescan(ctx, &id).await;
    }
    let (snap, t) = (snapshot.to_string(), task.clone());
    let m = locked(ctx, &id, move |c, i| ops::moment(&Repo::new(c, i), &snap)).await?;
    let c = ctx.clone();
    fsx::blocking(move || ops::fork(&c, &id, &m, &name, mark, &t)).await
}

fn branches(st: State) -> BTreeMap<String, Option<String>> {
    st.branches.into_iter().map(|(k, b)| (k, b.tip)).collect()
}

/// Result of the branch methods.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BranchChanged {
    pub branch: String,
    /// Every branch and its last snapshot.
    pub branches: BTreeMap<String, Option<String>>,
}

impl From<State> for BranchChanged {
    fn from(st: State) -> Self {
        Self { branch: st.branch.clone(), branches: branches(st) }
    }
}

pub fn register(r: &mut Registry) {
    use Scope::{GameLaunch, InstancesRead, InstancesWrite};
    r.add(
        "timeline.list",
        InstancesRead,
        "The history of an instance: snapshots, branches, what changed in each step and how the runs on it went.",
        |ctx, p: TimelineParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, list).await
        },
    );
    r.add(
        "timeline.snapshot",
        InstancesWrite,
        "Record the present state. The result is a SnapshotTaken.",
        |ctx, p: TimelineSnapshotParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            for w in &p.worlds {
                let dir = fsx::safe_join(&ctx.paths.game_dir(&inst.id), &format!("saves/{w}"))?;
                if w.contains(['/', '\\']) || !dir.is_dir() {
                    return Err(Error::not_found(format!("There is no world called \"{w}\"")));
                }
            }
            let spec =
                TaskSpec::new("timeline.snapshot", text!("task.timeline.snapshot", "Recording {name}", name = inst.name)).subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, _| async move {
                let label = p.label.map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
                let take = Take {
                    author: Author::User,
                    label,
                    pinned: p.pinned,
                    worlds: p.worlds,
                    ..Take::auto(text!("timeline.reason.manual", "Taken by hand"))
                };
                let (s, created) = snapshot(&ctx, &inst.id, take).await?;
                Ok(SnapshotTaken { entry: s.into(), created })
            }))
        },
    );
    r.add(
        "timeline.diff",
        InstancesRead,
        "What is different between two points: mods by version, settings by key, other files.",
        |ctx, p: TimelineDiffParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, move |c, i| {
                diff_of(c, i, &p.from, p.to.as_deref().unwrap_or("current"), p.limit.unwrap_or(200).min(2000) as usize)
            })
            .await
        },
    );
    r.add(
        "timeline.restore",
        InstancesWrite,
        "Go back to a snapshot, or bring back only some of its files. The present is recorded first. The result is a Restored.",
        |ctx, p: TimelineRestoreParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            let spec = TaskSpec::new("timeline.restore", text!("task.timeline.restore", "Going back in {name}", name = inst.name))
                .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let out = locked(&ctx, &inst.id, move |c, i| {
                    let s = Repo::new(c, i).get(&p.snapshot)?;
                    let name = s.label.unwrap_or(s.reason.en);
                    let reason = if p.only.is_empty() {
                        text!("timeline.reason.restore", "Went back to \"{name}\"", name = name)
                    } else {
                        text!("timeline.reason.restorePart", "Brought back {what} from \"{name}\"", what = p.only.join(", "), name = name)
                    };
                    ops::restore(c, i, &p.snapshot, &p.only, reason, &t)
                })
                .await?;
                rescan(&ctx, &inst.id).await;
                Ok(out)
            }))
        },
    );
    r.add(
        "timeline.undo",
        InstancesWrite,
        "Take back the last change. Call it again to go further back. The result is a Restored.",
        |ctx, p: TimelineParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            let spec = TaskSpec::new("timeline.undo", text!("task.timeline.undo", "Undoing the last change in {name}", name = inst.name))
                .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let out = locked(&ctx, &inst.id, move |c, i| ops::undo(c, i, &t)).await?;
                rescan(&ctx, &inst.id).await;
                Ok(out)
            }))
        },
    );
    r.add(
        "timeline.fork",
        InstancesWrite,
        "Make a new instance from any point in the history. The result is an Instance.",
        |ctx, p: TimelineForkParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            if p.name.trim().is_empty() {
                return Err(Error::invalid("The new instance needs a name"));
            }
            let spec = TaskSpec::new("timeline.fork", text!("task.timeline.fork", "Creating {name}", name = p.name)).subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let mark = json!({ "forkedFrom": { "instance": inst.id, "snapshot": p.snapshot } });
                let new = fork(&ctx, &inst.id, &p.snapshot, p.name.trim().to_string(), mark, &t).await?;
                snapshot(&ctx, &new.id, Take::auto(text!("timeline.reason.fork", "Created from {name}", name = inst.name))).await?;
                Ok((*new).clone())
            }))
        },
    );
    r.add(
        "timeline.branch",
        InstancesWrite,
        "Start a branch, to try something risky and come back. The result is a BranchChanged.",
        |ctx, p: TimelineBranchParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            let spec = TaskSpec::new("timeline.branch", text!("task.timeline.branch", "Starting the branch {name}", name = p.name))
                .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let st =
                    locked(&ctx, &inst.id, move |c, i| ops::branch(c, i, &p.name, p.from.as_deref(), p.switch.unwrap_or(true), &t)).await?;
                rescan(&ctx, &inst.id).await;
                Ok(BranchChanged::from(st))
            }))
        },
    );
    r.add(
        "timeline.switchBranch",
        InstancesWrite,
        "Record the present on this branch and move to the end of another. The result is a BranchChanged.",
        |ctx, p: TimelineBranchNameParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            let spec =
                TaskSpec::new("timeline.switchBranch", text!("task.timeline.switch", "Switching to the branch {name}", name = p.name))
                    .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let st = locked(&ctx, &inst.id, move |c, i| ops::switch_branch(c, i, &p.name, &t)).await?;
                rescan(&ctx, &inst.id).await;
                Ok(BranchChanged::from(st))
            }))
        },
    );
    r.add(
        "timeline.deleteBranch",
        InstancesWrite,
        "Remove a branch and the snapshots that only it has.",
        |ctx, p: TimelineBranchNameParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, move |c, i| Ok(BranchChanged::from(ops::delete_branch(c, i, &p.name)?))).await
        },
    )
    .destructive();
    r.add(
        "timeline.update",
        InstancesWrite,
        "Name or pin a snapshot. Named and pinned ones are never cleaned up.",
        |ctx, p: TimelineUpdateParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, move |c, i| {
                let repo = Repo::new(c, i);
                let mut s = repo.get(&p.snapshot)?;
                if let Some(l) = p.label {
                    s.label = Some(l.trim().to_string()).filter(|l| !l.is_empty());
                }
                s.pinned = p.pinned.unwrap_or(s.pinned);
                repo.save(&s)?;
                ops::announce(c, i);
                Ok(TimelineEntry::from(s))
            })
            .await
        },
    );
    r.add(
        "timeline.delete",
        InstancesWrite,
        "Forget snapshots. The instance itself does not change.",
        |ctx, p: TimelineDeleteParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, move |c, i| {
                let open = bisect::uses(&Repo::new(c, i));
                if p.snapshots.iter().any(|s| open.contains(s)) {
                    return Err(Error::conflict("A search in the history is using these snapshots").hint("Stop the search first."));
                }
                Ok(TimelineDeleted { deleted: ops::delete(c, i, &p.snapshots)? })
            })
            .await
        },
    )
    .destructive();
    r.add(
        "timeline.prune",
        InstancesWrite,
        "Thin out old snapshots and free the space of files nothing uses. The result is a Pruned.",
        |ctx, p: TimelinePruneParams| async move {
            let ids: Vec<String> = match &p.instance {
                Some(i) => vec![ctx.instances.find(i)?.id.clone()],
                None => ctx.instances.list().iter().map(|i| i.id.clone()).collect(),
            };
            let policy = p.policy.clone().unwrap_or_else(|| retention(&ctx));
            if p.save_policy {
                ctx.settings.set_module(MODULE, &Prefs { retention: policy.clone() })?;
            }
            let spec = TaskSpec::new("timeline.prune", text!("task.timeline.prune", "Cleaning up the timeline"));
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                fsx::blocking(move || gc::prune(&ctx, &ids, &policy, p.dry_run, gc::GRACE, &t)).await
            }))
        },
    )
    .destructive();
    r.add("timeline.usage", InstancesRead, "Space taken by the history of an instance.", |ctx, p: TimelineParams| async move {
        let id = ctx.instances.find(&p.instance)?.id.clone();
        locked(&ctx, &id, |c, i| {
            let policy = retention(c);
            Ok(TimelineUsage { usage: gc::usage(c, i, &policy)?, policy })
        })
        .await
    });
    r.add(
        "timeline.bisect",
        InstancesWrite,
        "Find which change in the history broke the instance. Tests run in a copy; the instance is not touched.",
        |ctx, p: TimelineBisectParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            rescan(&ctx, &id).await;
            locked(&ctx, &id, move |c, i| bisect::start(c, i, &p)).await
        },
    );
    r.add("timeline.bisectState", InstancesRead, "Progress or result of the search in the history.", |ctx, p: TimelineParams| async move {
        let id = ctx.instances.find(&p.instance)?.id.clone();
        locked(&ctx, &id, bisect::state).await
    });
    r.add(
        "timeline.bisectAnswer",
        InstancesWrite,
        "Say whether the problem is there in the current test, and prepare the next one.",
        |ctx, p: TimelineBisectAnswerParams| async move {
            let id = ctx.instances.find(&p.instance)?.id.clone();
            locked(&ctx, &id, move |c, i| bisect::answer(c, i, p.bad)).await
        },
    );
    r.add(
        "timeline.bisectRun",
        GameLaunch,
        "Do the search without help: start and close the test copy until the change is found. The result is a TimelineBisectState.",
        |ctx, p: TimelineParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            if ctx.tasks.busy("timeline.bisect", &inst.id) {
                return Err(Error::conflict("This search is already running"));
            }
            let spec = TaskSpec::new("timeline.bisect", text!("task.timeline.bisect", "Searching the history of {name}", name = inst.name))
                .subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { bisect::run(&ctx, &inst.id, &t).await }))
        },
    );
    r.add("timeline.bisectStop", InstancesWrite, "End the search and delete its test copy.", |ctx, p: TimelineParams| async move {
        let id = ctx.instances.find(&p.instance)?.id.clone();
        locked(&ctx, &id, |c, i| bisect::clear(&Repo::new(c, i))).await?;
        Ok(Ok_::Yes)
    });
}

#[cfg(test)]
mod tests;
