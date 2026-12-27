//! Taking snapshots, going back to them, and making new instances from them.

use super::diff::{self, Diff, summary};
use super::repo::*;
use crate::files::{self, FileKind, FileRef, Index, StoreGate, Tree, base_path, glob, group_of};
use parking_lot::Mutex;
use pumice_base::content::{ContentEntry, ContentLock, DISABLED};
use pumice_base::instance::InstallState;
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use std::collections::{BTreeMap, HashMap};

/// Per-app memory of this module.
#[derive(Default)]
pub struct Timelines {
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// Last automatic snapshot per instance: kind, first and latest change.
    recent: Mutex<HashMap<String, (String, i64, i64)>>,
}

/// Only one operation at a time touches the history of an instance. Blocking; not re-entrant.
pub fn lock_of(ctx: &Ctx, id: &str) -> Arc<Mutex<()>> {
    ctx.ext::<Timelines>().locks.lock().entry(id.to_string()).or_default().clone()
}

/// Stops the plan after a number of files, as if the machine had lost power.
#[cfg(test)]
#[derive(Default)]
pub struct Faults(pub std::sync::atomic::AtomicUsize);

pub struct Captured {
    pub moment: Moment,
    trees: BTreeMap<String, (String, Vec<u8>)>,
    content: Option<String>,
}

impl Captured {
    /// Whether a snapshot already describes this state. `content.json` does not count: it only
    /// repeats what the files say.
    fn same_as(&self, s: &Snapshot) -> bool {
        let world = |k: &str| k.starts_with("saves/");
        self.moment.setup == s.setup
            && self.trees.iter().all(|(k, (h, _))| s.trees.get(k) == Some(h))
            && s.trees.keys().all(|k| world(k) || self.trees.contains_key(k))
    }
}

/// Read the present state. Costs a directory listing when nothing changed.
pub fn capture(repo: &Repo, worlds: &[String]) -> Result<Captured> {
    let game = repo.ctx.paths.game_dir(repo.id);
    let inst = repo.ctx.instances.get(repo.id)?;
    let stats = files::walk_tracked(&game, worlds)?;
    let mut index = Index::load(&repo.index_file());
    let (tree, unread) = index.hash(repo.ctx, &game, &stats)?;
    index.retain_paths(|p| tree.contains_key(p) || p.starts_with("saves/"));
    index.save(&repo.index_file())?;
    if let Some(p) = unread.first() {
        return Err(Error::conflict(format!("{p} cannot be read right now")).hint("Close the program that is using it and try again."));
    }
    let mut groups: BTreeMap<String, Tree> = BTreeMap::new();
    for (p, r) in &tree {
        groups.entry(group_of(p)).or_default().insert(p.clone(), r.clone());
    }
    let mut trees = BTreeMap::new();
    for (g, t) in groups {
        trees.insert(g, Repo::encode(&t)?);
    }
    let moment = Moment { files: tree, lock: ContentLock::load(repo.ctx, repo.id)?, setup: Setup::of(&inst) };
    Ok(Captured { moment, trees, content: repo.keep_lock()? })
}

/// Why and how a snapshot is taken.
pub struct Take {
    pub reason: Text,
    pub author: Author,
    pub label: Option<String>,
    pub pinned: bool,
    pub worlds: Vec<String>,
    pub restored_from: Option<String>,
}

impl Take {
    pub fn auto(reason: Text) -> Self {
        Self { reason, author: Author::Automatic, label: None, pinned: false, worlds: vec![], restored_from: None }
    }
}

/// Drop worlds that only one side recorded: that says nothing about whether they changed.
fn align(a: &mut Moment, b: &mut Moment) {
    let worlds = |m: &Moment| -> std::collections::BTreeSet<String> {
        m.files.keys().filter(|p| p.starts_with("saves/")).map(|p| group_of(p)).collect()
    };
    let (wa, wb) = (worlds(a), worlds(b));
    a.files.retain(|p, _| !p.starts_with("saves/") || wb.contains(&group_of(p)));
    b.files.retain(|p, _| !p.starts_with("saves/") || wa.contains(&group_of(p)));
}

pub fn compare(ctx: &Ctx, mut a: Moment, mut b: Moment) -> (Moment, Moment, Diff) {
    align(&mut a, &mut b);
    let d = diff::diff(ctx, &a, &b);
    (a, b, d)
}

/// Record the present. Returns the snapshot, and false when the last one already says the same.
pub fn take(ctx: &Ctx, id: &str, t: Take) -> Result<(Snapshot, bool)> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.read();
    let repo = Repo::new(ctx, id);
    recover(&repo)?;
    super::gc::note(ctx, id)?;
    let cap = capture(&repo, &t.worlds)?;
    record(&repo, &cap, t)
}

fn record(repo: &Repo, cap: &Captured, t: Take) -> Result<(Snapshot, bool)> {
    let mut state = repo.state()?;
    let head = state.head().and_then(|h| repo.get(h).ok());
    if let Some(mut h) = head.clone().filter(|h| cap.same_as(h)) {
        // A name for a state that is already recorded goes to that record.
        let named = t.label.is_some() && h.label != t.label;
        if named || t.pinned && !h.pinned || h.content != cap.content {
            if named {
                h.label = t.label;
            }
            h.pinned |= t.pinned;
            h.content = cap.content.clone();
            repo.save(&h)?;
        }
        return Ok((h, false));
    }
    for (hash, bytes) in cap.trees.values() {
        repo.put_tree(hash, bytes)?;
    }
    let changes = match &head {
        Some(h) => {
            let (a, b, d) = compare(repo.ctx, Moment::load(repo, h)?, cap.moment.clone());
            summary(repo.ctx, &a, &b, &d)
        }
        None => Default::default(),
    };
    let at = now_ms();
    let s = Snapshot {
        id: repo.free_id(at)?,
        parent: head.map(|h| h.id),
        branch: state.branch.clone(),
        at,
        reason: t.reason,
        author: t.author,
        label: t.label,
        pinned: t.pinned,
        restored_from: t.restored_from,
        setup: cap.moment.setup.clone(),
        content: cap.content.clone(),
        trees: cap.trees.iter().map(|(k, (h, _))| (k.clone(), h.clone())).collect(),
        files: cap.moment.files.len() as u32,
        bytes: cap.moment.files.values().map(|f| f.size).sum(),
        changes,
        outcomes: vec![],
    };
    repo.save(&s)?;
    state.set_head(Some(s.id.clone()));
    repo.save_state(&state)?;
    announce(repo.ctx, repo.id);
    Ok((s, true))
}

pub fn announce(ctx: &Ctx, id: &str) {
    ctx.events.emit(Event::Custom { topic: "timeline".into(), payload: json!({ "instance": id }) });
}

/// Changes of one kind that follow each other closely are one user action.
const COALESCE_MS: i64 = 20_000;
/// A long series still gets a point now and then.
const COALESCE_MAX_MS: i64 = 120_000;

/// Listener of `hooks::on_before_change`.
pub fn before_change(ctx: &Ctx, id: &str, reason: Text, now: i64) -> Result<Option<Snapshot>> {
    if !ctx.settings.get().game.auto_snapshots || crate::scratch::is(ctx, id) {
        return Ok(None);
    }
    let lock = lock_of(ctx, id);
    let _l = lock.lock();
    {
        let t = ctx.ext::<Timelines>();
        let mut recent = t.recent.lock();
        if let Some((key, first, last)) = recent.get_mut(id)
            && *key == reason.key
            && now - *last < COALESCE_MS
            && now - *first < COALESCE_MAX_MS
        {
            *last = now;
            return Ok(None);
        }
        recent.insert(id.to_string(), (reason.key.clone(), now, now));
    }
    let author = if reason.key.contains(".plugin") { Author::Plugin } else { Author::Automatic };
    let r = take(ctx, id, Take { author, ..Take::auto(reason) });
    if r.is_err() {
        ctx.ext::<Timelines>().recent.lock().remove(id);
    }
    r.map(|(s, new)| new.then_some(s))
}

/// What happens to the history once the files are in place.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Finish {
    Snapshot { reason: Text, restored_from: String },
    Switch { branch: String },
}

/// Everything needed to finish putting files back after a crash. Written before the first file
/// is touched; every step can be repeated.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Journal {
    version: u32,
    started_at: i64,
    writes: Tree,
    removes: Vec<String>,
    /// Null leaves `content.json` alone.
    lock: Option<ContentLock>,
    setup: Option<Setup>,
    finish: Finish,
}

fn journal_file(repo: &Repo) -> PathBuf {
    repo.dir.join("journal.json")
}

/// Finish what a crash interrupted.
pub fn recover(repo: &Repo) -> Result<bool> {
    let Some(j) = fsx::read_json_opt::<Journal>(&journal_file(repo))? else { return Ok(false) };
    tracing::info!(instance = repo.id, "finishing an interrupted restore");
    not_running(repo.ctx, repo.id)?;
    execute(repo, &j.writes, &j.removes, j.lock.clone(), j.setup.as_ref(), &TaskCtx::silent())?;
    finish(repo, &j)?;
    Ok(true)
}

fn finish(repo: &Repo, j: &Journal) -> Result<Option<Snapshot>> {
    let s = match &j.finish {
        Finish::Switch { branch } => {
            let mut st = repo.state()?;
            st.branch = branch.clone();
            repo.save_state(&st)?;
            None
        }
        Finish::Snapshot { reason, restored_from } => {
            let cap = capture(repo, &[])?;
            let t = Take { restored_from: Some(restored_from.clone()), author: Author::User, ..Take::auto(reason.clone()) };
            Some(record(repo, &cap, t)?.0)
        }
    };
    fsx::remove_all(&journal_file(repo))?;
    announce(repo.ctx, repo.id);
    Ok(s)
}

pub fn not_running(ctx: &Ctx, id: &str) -> Result<()> {
    if ctx.ext::<pumice_insight::stats::tracker::Live>().is_running(id) || pumice_game::launch::is_running(ctx, id) {
        return Err(Error::conflict("The game is running").hint("Close it first: files cannot be replaced while the game uses them."));
    }
    Ok(())
}

/// Wait for the end of a game that was just announced. The statistics keep it for a moment longer.
pub async fn finished(ctx: &Ctx, id: &str) {
    for _ in 0..200 {
        if not_running(ctx, id).is_ok() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

/// Put files in place and take others away. Repeating it gives the same result.
fn execute(repo: &Repo, writes: &Tree, removes: &[String], lock: Option<ContentLock>, setup: Option<&Setup>, task: &TaskCtx) -> Result<()> {
    let (ctx, game) = (repo.ctx, repo.ctx.paths.game_dir(repo.id));
    let mut index = Index::load(&repo.index_file());
    task.total((writes.len() + removes.len()) as u64, Unit::Items);
    #[cfg(test)]
    let fuse = ctx.ext::<Faults>();
    let list: Vec<(&String, &FileRef)> = writes.iter().collect();
    let mut failed = None;
    for chunk in list.chunks(64) {
        for ((_, r), done) in chunk.iter().zip(files::parallel(chunk, |(p, r)| {
            #[cfg(test)]
            {
                use std::sync::atomic::Ordering;
                if fuse.0.load(Ordering::SeqCst) == 1 {
                    return Err(Error::internal("power cut"));
                }
                let _ = fuse.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n > 1).then(|| n - 1));
            }
            files::place(ctx, &game, p, r)
        })) {
            match done {
                Ok(st) => index.put(&st, &r.sha1),
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        task.advance(chunk.len() as u64);
        if failed.is_some() {
            break;
        }
    }
    // Where `A` and `a` are one file, writing the one has replaced the other.
    let written: std::collections::HashSet<String> = writes.keys().map(|p| fsx::path_key(p)).collect();
    let failed = failed.or_else(|| {
        removes.iter().filter(|p| !written.contains(&fsx::path_key(p))).find_map(|p| {
            task.advance(1);
            files::take_away(&game, p).err()
        })
    });
    index.save(&repo.index_file())?;
    if let Some(e) = failed {
        return Err(e);
    }
    if let Some(mut l) = lock {
        l.save(ctx, repo.id)?;
    }
    if let Some(s) = setup {
        ctx.instances.update(repo.id, |i| s.apply(i))?;
    }
    Ok(())
}

/// Files to write and to remove to get from one state to another.
pub fn plan(from: &Tree, to: &Tree, wanted: impl Fn(&str) -> bool) -> (Tree, Vec<String>) {
    let writes = to
        .iter()
        .filter(|(p, r)| wanted(p) && from.get(*p).map(|x| &x.sha1) != Some(&r.sha1))
        .map(|(p, r)| (p.clone(), r.clone()))
        .collect();
    let removes = from.keys().filter(|p| wanted(p) && !to.contains_key(*p)).cloned().collect();
    (writes, removes)
}

/// The present `content.json` with the entries of the touched files taken from the past one.
fn merge_lock(now: &ContentLock, then: &ContentLock, writes: &Tree, removes: &[String]) -> ContentLock {
    let mut out = now.clone();
    for p in writes.keys().chain(removes) {
        out.entries.retain(|e| e.path != base_path(p));
    }
    for (p, r) in writes {
        if let Some(e) = then.get(base_path(p)).filter(|e| e.sha1.eq_ignore_ascii_case(&r.sha1)) {
            out.upsert(ContentEntry { enabled: !p.ends_with(DISABLED), ..e.clone() });
        }
    }
    out
}

/// Whether a path is part of what the caller asked for. Items are kinds or path patterns.
pub fn selected(only: &[String], path: &str) -> bool {
    only.iter().any(|o| *o == FileKind::of(path).name() || glob(o, path) || glob(o, base_path(path)))
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    /// Snapshot of the state before; restore it to take this back.
    pub before: String,
    /// The new end of the history. The same as `before` when there was nothing to change.
    pub snapshot: String,
    pub files_changed: u32,
}

/// Go back to a snapshot, or only bring some of its files back. The present is recorded first.
pub fn restore(ctx: &Ctx, id: &str, snapshot: &str, only: &[String], reason: Text, task: &TaskCtx) -> Result<Restored> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.read();
    let repo = Repo::new(ctx, id);
    not_running(ctx, id)?;
    recover(&repo)?;
    let target = repo.get(snapshot)?;
    // Worlds come back only when asked for by name: progress is worth more than consistency.
    let worlds: Vec<String> =
        target.worlds().into_iter().filter(|w| only.iter().any(|o| o == "world" || glob(o, &format!("saves/{w}")))).collect();
    task.stage(text!("timeline.stage.recording", "Recording the present"));
    let cap = capture(&repo, &worlds)?;
    let what = target.label.clone().unwrap_or_else(|| target.reason.en.clone());
    let safety = Take {
        worlds: worlds.clone(),
        ..Take::auto(text!("timeline.reason.beforeRestore", "Before going back to \"{name}\"", name = what))
    };
    let (before, _) = record(&repo, &cap, safety)?;
    let then = Moment::load(&repo, &target)?;
    let in_scope = |p: &str| match p.strip_prefix("saves/") {
        Some(r) => worlds.iter().any(|w| r.split('/').next() == Some(w)) && selected(only, p),
        None => only.is_empty() || selected(only, p),
    };
    let (writes, removes) = plan(&cap.moment.files, &then.files, in_scope);
    let setup = (only.is_empty() || only.iter().any(|o| o == "setup")).then(|| target.setup.clone()).filter(|s| *s != cap.moment.setup);
    let n = (writes.len() + removes.len()) as u32;
    if n == 0 && setup.is_none() {
        return Ok(Restored { snapshot: before.id.clone(), before: before.id, files_changed: 0 });
    }
    let lock = merge_lock(&cap.moment.lock, &then.lock, &writes, &removes);
    let j = Journal {
        version: 1,
        started_at: now_ms(),
        writes,
        removes,
        lock: Some(lock),
        setup,
        finish: Finish::Snapshot { reason, restored_from: target.id },
    };
    let new = run_journal(&repo, &cap.moment, &j, task)?;
    Ok(Restored { snapshot: new.map_or_else(|| before.id.clone(), |s| s.id), before: before.id, files_changed: n })
}

/// Check, write the journal, do it, and undo it when it fails half way.
fn run_journal(repo: &Repo, now: &Moment, j: &Journal, task: &TaskCtx) -> Result<Option<Snapshot>> {
    let lost = files::missing(repo.ctx, &j.writes.iter().collect::<Vec<_>>());
    if !lost.is_empty() {
        let names: Vec<&str> = lost.iter().take(5).map(|s| s.as_str()).collect();
        return Err(Error::corrupt(format!("The bytes of {} files are no longer stored: {}", lost.len(), names.join(", ")))
            .hint("Nothing was changed. Bring back other files only, or pick another point in the history.")
            .details(json!({ "missing": lost })));
    }
    fsx::write_json(&journal_file(repo), j)?;
    task.stage(text!("timeline.stage.restoring", "Putting files in place"));
    if let Err(e) = execute(repo, &j.writes, &j.removes, j.lock.clone(), j.setup.as_ref(), task) {
        if cfg!(test) && e.message == "power cut" {
            return Err(e);
        }
        // Every file that was replaced or removed is in the snapshot of the present.
        let touched = |p: &str| j.writes.contains_key(p) || j.removes.iter().any(|r| r == p);
        let back: Tree = now.files.iter().filter(|(p, _)| touched(p)).map(|(p, r)| (p.clone(), r.clone())).collect();
        let extra: Vec<String> = j.writes.keys().filter(|p| !now.files.contains_key(*p)).cloned().collect();
        execute(repo, &back, &extra, Some(now.lock.clone()), Some(&now.setup), &TaskCtx::silent()).map_err(|_| {
            e.clone().hint("Some files were already replaced. Close the game and open the history again: it will be finished.")
        })?;
        fsx::remove_all(&journal_file(repo))?;
        return Err(e);
    }
    finish(repo, j)
}

/// Go back one step. Repeating it goes further back.
pub fn undo(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<Restored> {
    let repo = Repo::new(ctx, id);
    recover(&repo)?;
    let nothing = || Error::not_found("There is nothing to undo").hint("The history of this instance starts here.");
    let state = repo.state()?;
    let head = repo.get(state.head().ok_or_else(nothing)?)?;
    let cap = capture(&repo, &[])?;
    let mut target = if cap.same_as(&head) {
        // After an undo the end of the history is a copy of an older point; go on from there.
        let from = head.restored_from.as_deref().and_then(|r| repo.get(r).ok()).unwrap_or(head);
        repo.get(&from.parent.ok_or_else(nothing)?)?
    } else {
        head
    };
    while cap.same_as(&target) {
        target = repo.get(&target.parent.ok_or_else(nothing)?)?;
    }
    restore(ctx, id, &target.id, &[], text!("timeline.reason.undo", "Undid the last change"), task)
}

/// Start a branch at a snapshot, or at the present.
pub fn branch(ctx: &Ctx, id: &str, name: &str, from: Option<&str>, switch: bool, task: &TaskCtx) -> Result<State> {
    let name = name.trim();
    if name.is_empty() || name.len() > 60 {
        return Err(Error::invalid("The branch needs a name of up to 60 characters"));
    }
    let repo = Repo::new(ctx, id);
    if repo.state()?.branches.contains_key(name) {
        return Err(Error::conflict(format!("There is already a branch called \"{name}\"")));
    }
    let tip = match from {
        Some(f) => repo.get(f)?.id,
        None => take(ctx, id, Take::auto(text!("timeline.reason.branch", "Before starting the branch {name}", name = name)))?.0.id,
    };
    let mut st = repo.state()?;
    st.branches.insert(name.to_string(), Branch { tip: Some(tip), created_at: now_ms() });
    repo.save_state(&st)?;
    if switch { switch_branch(ctx, id, name, task) } else { Ok(st) }
}

pub fn switch_branch(ctx: &Ctx, id: &str, name: &str, task: &TaskCtx) -> Result<State> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.read();
    let repo = Repo::new(ctx, id);
    not_running(ctx, id)?;
    recover(&repo)?;
    let st = repo.state()?;
    let target = st.branches.get(name).ok_or_else(|| Error::not_found(format!("There is no branch called \"{name}\"")))?;
    if st.branch == name {
        return Ok(st);
    }
    let cap = capture(&repo, &[])?;
    record(&repo, &cap, Take::auto(text!("timeline.reason.switch", "Before switching to the branch {name}", name = name)))?;
    let Some(tip) = &target.tip else {
        let mut st = repo.state()?;
        st.branch = name.to_string();
        repo.save_state(&st)?;
        return Ok(st);
    };
    let tip = repo.get(tip)?;
    let then = Moment::load(&repo, &tip)?;
    let (writes, removes) = plan(&cap.moment.files, &then.files, |p| !p.starts_with("saves/"));
    let lock = merge_lock(&cap.moment.lock, &then.lock, &writes, &removes);
    let j = Journal {
        version: 1,
        started_at: now_ms(),
        writes,
        removes,
        lock: Some(lock),
        setup: Some(tip.setup.clone()),
        finish: Finish::Switch { branch: name.to_string() },
    };
    run_journal(&repo, &cap.moment, &j, task)?;
    repo.state()
}

/// Remove a branch and the snapshots only it reaches.
pub fn delete_branch(ctx: &Ctx, id: &str, name: &str) -> Result<State> {
    let repo = Repo::new(ctx, id);
    let mut st = repo.state()?;
    if st.branch == name {
        return Err(Error::conflict("This is the current branch").hint("Switch to another branch first."));
    }
    let gone = st.branches.remove(name).ok_or_else(|| Error::not_found(format!("There is no branch called \"{name}\"")))?;
    let all = repo.all()?;
    let kept: std::collections::HashSet<String> =
        st.branches.values().filter_map(|b| b.tip.as_deref()).flat_map(|t| repo.ancestors(&all, t)).collect();
    repo.save_state(&st)?;
    for s in gone.tip.iter().flat_map(|t| repo.ancestors(&all, t)).filter(|s| !kept.contains(s)) {
        repo.remove(&s)?;
    }
    announce(ctx, id);
    Ok(st)
}

/// Forget snapshots. What came after them stays and is compared with what came before.
pub fn delete(ctx: &Ctx, id: &str, ids: &[String]) -> Result<u32> {
    let repo = Repo::new(ctx, id);
    recover(&repo)?;
    let mut all = repo.all()?;
    let mut st = repo.state()?;
    let gone: Vec<String> = ids.iter().filter(|i| all.iter().any(|s| s.id == **i)).cloned().collect();
    let parents: HashMap<String, Option<String>> = all.iter().map(|s| (s.id.clone(), s.parent.clone())).collect();
    let survivor = |mut p: Option<String>| {
        let mut hops = 0;
        while let Some(x) = p.as_ref().filter(|x| gone.contains(x)) {
            p = parents.get(x).cloned().flatten();
            hops += 1;
            if hops > parents.len() {
                return None;
            }
        }
        p
    };
    for b in st.branches.values_mut() {
        b.tip = survivor(b.tip.take());
    }
    let by_id: HashMap<String, Snapshot> = all.iter().map(|s| (s.id.clone(), s.clone())).collect();
    for s in all.iter_mut().filter(|s| !gone.contains(&s.id)) {
        let p = survivor(s.parent.clone());
        if p == s.parent {
            continue;
        }
        s.changes = match p.as_ref().and_then(|p| by_id.get(p)) {
            Some(p) => {
                let (a, b, d) = compare(ctx, Moment::load(&repo, p)?, Moment::load(&repo, s)?);
                summary(ctx, &a, &b, &d)
            }
            None => Default::default(),
        };
        s.parent = p;
        repo.save(s)?;
    }
    // Children first, then tips, then the snapshots: a crash leaves extra data, never a gap.
    repo.save_state(&st)?;
    for g in &gone {
        repo.remove(g)?;
    }
    announce(ctx, id);
    Ok(gone.len() as u32)
}

/// Make a new instance with the files and the setup of a moment. Costs links, not copies, for
/// mods and packs.
pub fn fork(ctx: &Ctx, source: &str, m: &Moment, name: &str, mark: Value, task: &TaskCtx) -> Result<Arc<Instance>> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.read();
    let src = ctx.instances.get(source)?;
    let wanted: Vec<(&String, &FileRef)> = m.files.iter().collect();
    let lost = files::missing(ctx, &wanted);
    if !lost.is_empty() {
        return Err(Error::corrupt(format!("The bytes of {} files are no longer stored, for example {}", lost.len(), lost[0]))
            .hint("Pick another point in the history."));
    }
    let mut inst = Instance::new(String::new(), name.to_string(), m.setup.mc_version.clone(), m.setup.loader.clone());
    m.setup.apply(&mut inst);
    inst.overrides.account = src.overrides.account.clone();
    let same = (src.game, &src.mc_version, &src.loader) == (inst.game, &inst.mc_version, &inst.loader);
    inst.state = if same { src.state } else { InstallState::NotInstalled };
    inst.look = src.look.clone();
    inst.group = src.group.clone();
    inst.ext.insert("history".into(), mark);
    let inst = ctx.instances.create(inst)?;
    let run = || -> Result<()> {
        for f in [&src.look.icon, &src.look.banner].into_iter().flatten().filter_map(|l| l.strip_prefix("file:")) {
            let from = fsx::safe_join(&ctx.paths.instance(source), f)?;
            if from.is_file() {
                fsx::copy_file(&from, &fsx::safe_join(&ctx.paths.instance(&inst.id), f)?)?;
            }
        }
        execute(&Repo::new(ctx, &inst.id), &m.files, &[], Some(m.lock.clone()), None, task)
    };
    if let Err(e) = run() {
        let _ = crate::scratch::discard(ctx, &inst.id);
        return Err(e);
    }
    Ok(inst)
}

/// Turn a scratch instance into another moment. No history, no journal: it can be thrown away.
pub fn become_moment(ctx: &Ctx, id: &str, m: &Moment) -> Result<()> {
    let gate = ctx.ext::<StoreGate>();
    let _g = gate.0.read();
    let repo = Repo::new(ctx, id);
    let now = capture(&repo, &[])?;
    let (writes, removes) = plan(&now.moment.files, &m.files, |p| !p.starts_with("saves/"));
    let lost = files::missing(ctx, &writes.iter().collect::<Vec<_>>());
    if let Some(p) = lost.first() {
        return Err(Error::corrupt(format!("The bytes of {p} are no longer stored")));
    }
    execute(&repo, &writes, &removes, Some(m.lock.clone()), Some(&m.setup), &TaskCtx::silent())
}

/// A snapshot by id, or the present for `current`.
pub fn moment(repo: &Repo, which: &str) -> Result<Moment> {
    if which == "current" { Ok(capture(repo, &[])?.moment) } else { Moment::load(repo, &repo.get(which)?) }
}

/// Changes since the last snapshot. `None` when there are none.
pub fn pending(repo: &Repo) -> Result<Option<diff::Changes>> {
    let Some(head) = repo.state()?.head().and_then(|h| repo.get(h).ok()) else { return Ok(None) };
    let cap = capture(repo, &[])?;
    if cap.same_as(&head) {
        return Ok(None);
    }
    let (a, b, d) = compare(repo.ctx, Moment::load(repo, &head)?, cap.moment);
    Ok(Some(summary(repo.ctx, &a, &b, &d)))
}

/// The snapshot that describes the present, when there is one.
pub fn head_if_clean(repo: &Repo) -> Result<Option<Snapshot>> {
    let Some(head) = repo.state()?.head().and_then(|h| repo.get(h).ok()) else { return Ok(None) };
    Ok(capture(repo, &[])?.same_as(&head).then_some(head))
}
