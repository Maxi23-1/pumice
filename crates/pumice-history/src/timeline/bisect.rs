//! Which change in the history broke the instance?
//!
//! First a binary search over the snapshots between one that works and one that does not. Then a
//! search among the changes of the guilty step, and, when the culprit is a text file, among the
//! places that changed inside it. Every test runs in a scratch copy; the instance itself is only
//! read.

use super::diff::{self, ChangeOp, Diff};
use super::ops::{self, Take, become_moment, compare};
use super::repo::*;
use crate::files::{FileKind, FileRef, base_path, keep_bytes};
use crate::textdiff::{self, KeyChange};
use crate::{lab, scratch};
use pumice_base::content::ContentKind;
use pumice_base::events::{GamePhase, GameState, LogLevel, NoticeAction};
use pumice_base::prelude::*;
use pumice_insight::bisect::search::{self, Problem, Set, Step};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBisectParams {
    pub instance: String,
    /// A snapshot that worked. By default the last one with a run that ended well.
    #[serde(default)]
    pub good: Option<String>,
    /// A snapshot that does not work. By default the present.
    #[serde(default)]
    pub bad: Option<String>,
    /// Seconds after reaching the menu that a run must survive to count as good. 30 by default.
    #[serde(default)]
    pub survive_secs: Option<u32>,
    /// Copy this world into the test instance, for problems that only appear while playing.
    #[serde(default)]
    pub world: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TimelineBisectAnswerParams {
    pub instance: String,
    /// True when the problem is there in the current test.
    pub bad: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HistoryPhase {
    #[default]
    Idle,
    /// Looking for the step.
    Steps,
    /// Looking for the change inside the step.
    Changes,
    /// Looking for the place inside the file.
    Lines,
    Done,
}

/// One change under suspicion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Suspect {
    pub label: Text,
    /// Files it stands for. Empty for launch settings.
    pub paths: Vec<String>,
    /// Settings inside the file, once known.
    #[serde(default)]
    pub keys: Vec<KeyChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCulprit {
    /// The last snapshot that works and the first that does not.
    pub good: String,
    pub bad: String,
    pub at: i64,
    /// Changes that cause the problem together. Empty when no single one could be named.
    pub changes: Vec<Suspect>,
    pub explanation: Text,
    /// Undo only the guilty change, or go back to the last good snapshot.
    pub fixes: Vec<NoticeAction>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBisectState {
    pub instance: String,
    pub phase: HistoryPhase,
    /// What to do now.
    pub instruction: Text,
    /// Test instance to launch.
    pub scratch: Option<String>,
    /// The snapshot being tested, in the first phase.
    pub testing: Option<String>,
    /// What is applied in this test, in the later phases.
    pub applied: Vec<Suspect>,
    pub steps_done: u32,
    pub steps_expected: u32,
    pub result: Option<HistoryCulprit>,
}

/// What a suspect does to the good state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Unit {
    /// Take these files from the bad side; a path missing there is removed.
    Files {
        paths: Vec<String>,
    },
    Setup {
        key: String,
    },
    /// One block of changed lines of a file.
    Hunk {
        path: String,
        index: usize,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Search {
    units: Vec<(Unit, Suspect)>,
    deps: Vec<Vec<usize>>,
    answers: Vec<(Set, bool)>,
    /// Changes that are always on: the companions of the file searched in the last phase.
    always: Vec<Unit>,
}

impl Search {
    fn step(&self) -> Step {
        let mut h = vec![((0..self.units.len()).collect::<Set>(), true), (Set::new(), false)];
        h.extend(self.answers.iter().cloned());
        Problem { count: self.units.len(), deps: self.deps.clone() }.next(&h)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    version: u32,
    /// From good to bad.
    path: Vec<String>,
    /// Indices into `path` of the closest pair known.
    good: usize,
    bad: usize,
    survive_secs: u32,
    scratch: String,
    /// When the current test was prepared; older runs say nothing about it.
    since: i64,
    done: u32,
    #[serde(default)]
    changes: Option<Search>,
    #[serde(default)]
    lines: Option<Search>,
    #[serde(default)]
    result: Option<HistoryCulprit>,
}

impl Saved {
    fn middle(&self) -> usize {
        (self.good + self.bad) / 2
    }
}

fn file(repo: &Repo) -> PathBuf {
    repo.dir.join("bisect.json")
}

fn load(repo: &Repo) -> Result<Option<Saved>> {
    fsx::read_json_opt(&file(repo))
}

/// Snapshots an open search still needs.
pub fn uses(repo: &Repo) -> Vec<String> {
    load(repo).ok().flatten().map(|s| s.path).unwrap_or_default()
}

fn save(repo: &Repo, s: &Saved) -> Result<()> {
    fsx::write_json(&file(repo), s)?;
    repo.ctx.events.emit(Event::Custom { topic: "timeline.bisect".into(), payload: json!({ "instance": repo.id }) });
    Ok(())
}

/// Callers hold the lock of the instance.
pub fn start(ctx: &Ctx, id: &str, p: &TimelineBisectParams) -> Result<TimelineBisectState> {
    let repo = Repo::new(ctx, id);
    if load(&repo)?.is_some_and(|s| s.result.is_none()) {
        return Err(Error::conflict("A search is already open for this instance").hint("Go on with it, or stop it first."));
    }
    clear(&repo)?;
    let bad = match p.bad.as_deref().filter(|b| *b != "current") {
        Some(b) => repo.get(b)?.id,
        None => ops::take(ctx, id, Take::auto(text!("timeline.reason.bisect", "Before searching the history")))?.0.id,
    };
    let all = repo.all()?;
    let line = repo.ancestors(&all, &bad);
    let good = match &p.good {
        Some(g) => repo.get(g)?.id,
        None => line[1..]
            .iter()
            .find(|i| all.iter().any(|s| s.id == **i && s.worked()))
            .cloned()
            .ok_or_else(|| Error::not_found("No earlier snapshot is known to work").hint("Pick one that worked yourself."))?,
    };
    if good == bad {
        return Err(Error::invalid("The good and the bad point are the same"));
    }
    // On different branches there is no line between them; the two ends are the only step.
    let path = match line.iter().position(|i| *i == good) {
        Some(n) => line[..=n].iter().rev().cloned().collect(),
        None => vec![good, bad],
    };
    let first = repo.get(&path[(path.len() - 1) / 2])?;
    let name = format!("{} (test)", ctx.instances.get(id)?.name);
    let copy = ops::fork(ctx, id, &Moment::load(&repo, &first)?, &name, scratch::mark("bisect", id), &TaskCtx::silent())?;
    let mut s = Saved {
        version: 1,
        good: 0,
        bad: path.len() - 1,
        path,
        survive_secs: p.survive_secs.unwrap_or(30),
        scratch: copy.id.clone(),
        since: now_ms(),
        done: 0,
        changes: None,
        lines: None,
        result: None,
    };
    save(&repo, &s)?;
    if let Some(w) = &p.world {
        let rel = format!("saves/{w}");
        let from = fsx::safe_join(&ctx.paths.game_dir(id), &rel)?;
        if !from.is_dir() {
            clear(&repo)?;
            return Err(Error::not_found(format!("There is no world called \"{w}\"")));
        }
        fsx::copy_dir(&from, &fsx::safe_join(&ctx.paths.game_dir(&copy.id), &rel)?)?;
    }
    advance(&repo, &mut s)?;
    Ok(view(&repo, &s))
}

pub fn answer(ctx: &Ctx, id: &str, bad: bool) -> Result<TimelineBisectState> {
    let repo = Repo::new(ctx, id);
    let mut s = load(&repo)?.ok_or_else(|| Error::not_found("No search is open for this instance"))?;
    if s.result.is_some() {
        return Err(Error::conflict("The search is finished"));
    }
    ops::not_running(ctx, &s.scratch)?;
    if let Some(x) = s.lines.as_mut().or(s.changes.as_mut()) {
        if let Step::Test { on, .. } = x.step() {
            x.answers.push((on, bad));
        }
    } else {
        let m = s.middle();
        if bad { s.bad = m } else { s.good = m }
    }
    s.done += 1;
    save(&repo, &s)?;
    advance(&repo, &mut s)?;
    Ok(view(&repo, &s))
}

pub fn state(ctx: &Ctx, id: &str) -> Result<TimelineBisectState> {
    let repo = Repo::new(ctx, id);
    Ok(match load(&repo)? {
        Some(s) => view(&repo, &s),
        None => TimelineBisectState {
            instance: id.into(),
            instruction: text!("timeline.bisect.idle", "No search is open."),
            ..Default::default()
        },
    })
}

/// End a search and delete its test instance.
pub fn clear(repo: &Repo) -> Result<bool> {
    let Some(s) = load(repo)? else { return Ok(false) };
    if repo.ctx.instances.get(&s.scratch).is_ok() {
        ops::not_running(repo.ctx, &s.scratch)?;
        scratch::remove(repo.ctx, &s.scratch)?;
    }
    fsx::remove_all(&file(repo))?;
    repo.ctx.events.emit(Event::Custom { topic: "timeline.bisect".into(), payload: json!({ "instance": repo.id }) });
    Ok(true)
}

struct Pair {
    good: Moment,
    bad: Moment,
    diff: Diff,
}

fn pair(repo: &Repo, s: &Saved) -> Result<Pair> {
    let (g, b) = (repo.get(&s.path[s.good])?, repo.get(&s.path[s.bad])?);
    let (good, bad, diff) = compare(repo.ctx, Moment::load(repo, &g)?, Moment::load(repo, &b)?);
    Ok(Pair { good, bad, diff })
}

fn advance(repo: &Repo, s: &mut Saved) -> Result<()> {
    if let Some(changes) = prepare(repo, s)? {
        s.result = Some(conclude(repo, s, changes));
        scratch::remove(repo.ctx, &s.scratch)?;
    }
    s.since = now_ms();
    save(repo, s)
}

/// Put the next test in the scratch copy, moving on to the next phase when one is over. Returns
/// the guilty changes when nothing is left to test.
fn prepare(repo: &Repo, s: &mut Saved) -> Result<Option<Vec<Suspect>>> {
    let ctx = repo.ctx;
    if s.bad - s.good > 1 {
        become_moment(ctx, &s.scratch, &Moment::load(repo, &repo.get(&s.path[s.middle()])?)?)?;
        return Ok(None);
    }
    let p = pair(repo, s)?;
    let changes = s.changes.get_or_insert_with(|| suspects(ctx, &p)).clone();
    if changes.units.is_empty() {
        return Ok(Some(vec![]));
    }
    let found = match changes.step() {
        Step::Test { on, .. } => {
            let units: Vec<&Unit> = on.iter().map(|i| &changes.units[*i].0).collect();
            become_moment(ctx, &s.scratch, &mix(ctx, &p, &units)?)?;
            return Ok(None);
        }
        Step::Found(g) => g.into_iter().next().unwrap_or_default(),
        Step::NotMods => return Ok(Some(vec![])),
    };
    let mut guilty: Vec<Suspect> = found.iter().map(|i| changes.units[*i].1.clone()).collect();
    if s.lines.is_none() {
        s.lines = inside(ctx, &p, &changes, &found);
    }
    let Some(lines) = &s.lines else { return Ok(Some(guilty)) };
    match lines.step() {
        Step::Test { on, .. } => {
            let units: Vec<&Unit> = lines.always.iter().chain(on.iter().map(|i| &lines.units[*i].0)).collect();
            become_moment(ctx, &s.scratch, &mix(ctx, &p, &units)?)?;
            return Ok(None);
        }
        Step::Found(g) => {
            let places = g.into_iter().next().unwrap_or_default();
            let path = lines.units.first().and_then(|(_, x)| x.paths.first());
            for x in guilty.iter_mut().filter(|x| x.paths.first() == path) {
                x.keys = places.iter().flat_map(|n| lines.units[*n].1.keys.clone()).collect();
            }
        }
        Step::NotMods => {}
    }
    Ok(Some(guilty))
}

/// Break a step into the pieces that can be applied one by one.
fn suspects(ctx: &Ctx, p: &Pair) -> Search {
    let mut units: Vec<(Unit, Suspect)> = vec![];
    for c in &p.diff.items {
        let paths: Vec<String> = [&c.path_before, &c.path_after].into_iter().flatten().cloned().collect();
        let one = Diff { items: vec![c.clone()], ..Default::default() };
        let label = diff::summary(ctx, &p.good, &p.bad, &one).headline.into_iter().next().unwrap_or_default();
        let mut set = paths.clone();
        set.sort();
        set.dedup();
        units.push((Unit::Files { paths: set.clone() }, Suspect { label, paths: set, keys: vec![] }));
    }
    for f in &p.diff.files {
        let label = match f.op {
            ChangeOp::Added => text!("timeline.change.fileAdded", "{path} added", path = f.path),
            ChangeOp::Removed => text!("timeline.change.fileRemoved", "{path} removed", path = f.path),
            _ => text!("timeline.change.fileChanged", "{path} changed", path = f.path),
        };
        units.push((Unit::Files { paths: vec![f.path.clone()] }, Suspect { label, paths: vec![f.path.clone()], keys: vec![] }));
    }
    for k in &p.diff.setup {
        // A loader belongs to one game version, so those two move together.
        if k.key == "loader" && p.diff.setup.iter().any(|x| x.key == "mcVersion") {
            continue;
        }
        let top = k.key.split('.').take(2).collect::<Vec<_>>().join(".");
        if units.iter().any(|(u, _)| matches!(u, Unit::Setup { key } if *key == top)) {
            continue;
        }
        let show = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".into());
        let label = text!("timeline.change.setting", "{key}: {from} → {to}", key = k.key, from = show(&k.before), to = show(&k.after));
        units.push((Unit::Setup { key: top }, Suspect { label, paths: vec![], keys: vec![k.clone()] }));
    }
    let deps = needs(ctx, p, &units);
    Search { units, deps, answers: vec![], always: vec![] }
}

/// A new or updated mod may need a library that came or changed in the same step. Without it the
/// game would fail for another reason.
fn needs(ctx: &Ctx, p: &Pair, units: &[(Unit, Suspect)]) -> Vec<Vec<usize>> {
    let state = ctx.ext::<pumice_content::state::State>();
    let meta = |r: &FileRef| {
        state
            .ready(ctx)
            .and_then(|_| state.meta(ctx, &r.sha1))
            .ok()
            .flatten()
            .or_else(|| pumice_content::modfile::inspect(&ctx.store.path(&r.sha1)).ok().map(Arc::new))
    };
    let metas: Vec<Option<Arc<pumice_content::modfile::ModFile>>> = units
        .iter()
        .map(|(u, _)| match u {
            Unit::Files { paths } => paths.iter().filter(|x| FileKind::of(x) == FileKind::Mods).find_map(|x| p.bad.get(x)).and_then(meta),
            _ => None,
        })
        .collect();
    let loader = p.bad.setup.loader.as_ref().map(|l| l.kind.as_str());
    let provider = |id: &str| {
        metas.iter().position(|m| {
            m.as_ref().is_some_and(|m| {
                m.kind == Some(ContentKind::Mod) && m.mods_for(loader).iter().any(|x| x.id == id || x.provides.iter().any(|y| y == id))
            })
        })
    };
    metas
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let mods = m.as_ref().map(|m| m.mods_for(loader)).unwrap_or_default();
            let wanted = mods.iter().flat_map(|m| &m.dependencies).filter(|d| d.relation == pumice_content::modfile::Relation::Depends);
            let mut out: Vec<usize> = wanted.filter_map(|d| provider(&d.id)).filter(|j| *j != i).collect();
            out.sort();
            out.dedup();
            out
        })
        .collect()
}

/// When a single text file is among the culprits, its changed places are the next suspects.
fn inside(ctx: &Ctx, p: &Pair, all: &Search, found: &Set) -> Option<Search> {
    let texts = |path: &String| {
        let read = |m: &Moment| textdiff::as_text(ctx.store.read(&m.get(path).filter(|r| r.size <= textdiff::MAX_BYTES)?.sha1).ok()?);
        Some((path.clone(), read(&p.good)?, read(&p.bad)?))
    };
    let (at, path, a, b) = found.iter().find_map(|i| match &all.units[*i].0 {
        Unit::Files { paths } if paths.len() == 1 => texts(&paths[0]).map(|(p, a, b)| (*i, p, a, b)),
        _ => None,
    })?;
    let (la, lb) = (textdiff::lines(&a), textdiff::lines(&b));
    let h = textdiff::hunks(&la, &lb);
    if h.is_empty() {
        return None;
    }
    let units: Vec<(Unit, Suspect)> = (0..h.len())
        .map(|n| {
            let only = textdiff::apply(&la, &lb, &h, |i| i == n);
            let c = textdiff::compare(&path, &a, &only, 20);
            let keys = if c.keys.is_empty() {
                let old = la[h[n].a.clone()].concat();
                let new = lb[h[n].b.clone()].concat();
                let text = |s: String| (!s.trim().is_empty()).then(|| s.trim().chars().take(300).collect::<String>());
                vec![KeyChange { key: format!("line {}", h[n].b.start + 1), before: text(old), after: text(new) }]
            } else {
                c.keys
            };
            let label = text!("timeline.change.place", "{path}, change {n}", path = path, n = n + 1);
            (Unit::Hunk { path: path.clone(), index: n }, Suspect { label, paths: vec![path.clone()], keys })
        })
        .collect();
    let always = found.iter().filter(|i| **i != at).map(|i| all.units[*i].0.clone()).collect();
    Some(Search { deps: vec![vec![]; units.len()], units, answers: vec![], always })
}

/// The good state with some of the changes made.
fn mix(ctx: &Ctx, p: &Pair, units: &[&Unit]) -> Result<Moment> {
    let mut m = p.good.clone();
    let mut blocks: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
    for u in units {
        match u {
            Unit::Files { paths } => {
                for x in paths {
                    m.lock.entries.retain(|e| e.path != base_path(x));
                    match p.bad.get(x) {
                        Some(r) => drop(m.files.insert(x.clone(), r.clone())),
                        None => drop(m.files.remove(x)),
                    }
                }
                for x in paths.iter().filter(|x| p.bad.get(x).is_some()) {
                    if let Some(e) = p.bad.lock.get(base_path(x)) {
                        m.lock.upsert(e.clone());
                    }
                }
            }
            Unit::Setup { key } => take_setting(&mut m.setup, &p.bad.setup, key)?,
            Unit::Hunk { path, index } => blocks.entry(path).or_default().push(*index),
        }
    }
    for (path, on) in blocks {
        let read = |x: &Moment| {
            let r = x.get(path).ctx("The file is not in the snapshot")?;
            textdiff::as_text(ctx.store.read(&r.sha1)?).ctx("The file is not text")
        };
        let (a, b) = (read(&p.good)?, read(&p.bad)?);
        let (la, lb) = (textdiff::lines(&a), textdiff::lines(&b));
        let text = textdiff::apply(&la, &lb, &textdiff::hunks(&la, &lb), |i| on.contains(&i));
        let sha1 = keep_bytes(ctx, text.as_bytes())?;
        m.files.insert(path.clone(), FileRef { sha1, size: text.len() as u64, mode: 0 });
    }
    Ok(m)
}

/// Copy one launch setting. `key` has one or two levels, such as `overrides.memory`.
fn take_setting(to: &mut Setup, from: &Setup, key: &str) -> Result<()> {
    if key == "mcVersion" {
        to.loader = from.loader.clone();
    }
    let (mut a, b) = (serde_json::to_value(&*to)?, serde_json::to_value(from)?);
    match key.split_once('.') {
        Some((x, y)) if a[x].is_object() && b[x].is_object() => a[x][y] = b[x][y].clone(),
        Some((x, _)) => a[x] = b[x].clone(),
        None => a[key] = b[key].clone(),
    }
    *to = serde_json::from_value(a)?;
    Ok(())
}

fn conclude(repo: &Repo, s: &Saved, changes: Vec<Suspect>) -> HistoryCulprit {
    let (good, bad) = (s.path[s.good].clone(), s.path[s.bad].clone());
    let at = repo.get(&bad).map(|b| b.at).unwrap_or_default();
    let label = |c: &Suspect| match (&c.keys[..], c.paths.first()) {
        ([k], Some(p)) => format!("{p}: {} {} → {}", k.key, k.before.as_deref().unwrap_or("-"), k.after.as_deref().unwrap_or("-")),
        _ => c.label.en.clone(),
    };
    let explanation = match &changes[..] {
        [] => text!("timeline.bisect.unknown", "The problem started with this step, but none of its changes causes it on its own."),
        [one] => text!("timeline.bisect.one", "This change broke the instance: {change}", change = label(one)),
        many => text!(
            "timeline.bisect.several",
            "These changes only fail together: {changes}",
            changes = many.iter().map(label).collect::<Vec<_>>().join("; ")
        ),
    };
    let mut fixes = vec![];
    let paths: Vec<&String> = changes.iter().take(1).flat_map(|c| &c.paths).collect();
    let call = |label: Text, only: Value| NoticeAction {
        label,
        method: "timeline.restore".into(),
        params: json!({ "instance": repo.id, "snapshot": good, "only": only }),
    };
    if !paths.is_empty() {
        fixes.push(call(text!("timeline.bisect.fix.change", "Undo only this change"), json!(paths)));
    } else if !changes.is_empty() {
        fixes.push(call(text!("timeline.bisect.fix.setup", "Bring back the launch settings that worked"), json!(["setup"])));
    }
    fixes.push(call(text!("timeline.bisect.fix.all", "Go back to the last point that works"), json!([])));
    HistoryCulprit { good, bad, at, changes, explanation, fixes }
}

fn view(repo: &Repo, s: &Saved) -> TimelineBisectState {
    let mut v = TimelineBisectState { instance: repo.id.into(), steps_done: s.done, steps_expected: s.done, ..Default::default() };
    if let Some(r) = &s.result {
        v.phase = HistoryPhase::Done;
        v.instruction = r.explanation.clone();
        v.result = Some(r.clone());
        return v;
    }
    v.scratch = Some(s.scratch.clone());
    v.instruction = text!(
        "timeline.bisect.play",
        "Start the test copy and do what caused the problem. If it holds for {secs} seconds, close it normally.",
        secs = s.survive_secs
    );
    let mut left = s.bad - s.good;
    match s.lines.as_ref().or(s.changes.as_ref()) {
        Some(x) => {
            v.phase = if s.lines.is_some() { HistoryPhase::Lines } else { HistoryPhase::Changes };
            if let Step::Test { on, suspects } = x.step() {
                left = suspects;
                v.applied = on.iter().map(|i| x.units[*i].1.clone()).collect();
            }
        }
        None => {
            v.phase = HistoryPhase::Steps;
            v.testing = Some(s.path[s.middle()].clone());
        }
    }
    v.steps_expected += search::expected(left);
    v
}

/// What a finished run says. `None` when it says nothing.
pub fn verdict(g: &GameState, survive_secs: u32) -> Option<bool> {
    if g.phase == GamePhase::Crashed && !g.killed {
        return Some(true);
    }
    let ended = g.ended_at.unwrap_or_else(now_ms);
    // Closing a game that has already held out is an answer, however it was closed.
    let held = g.ready_at.is_some_and(|r| ended - r >= survive_secs as i64 * 1000);
    held.then_some(false)
}

/// Answers the open search a scratch instance belongs to. Called when its game ends.
pub fn on_exit(ctx: &Ctx, g: &GameState) -> Result<()> {
    let Ok(copy) = ctx.instances.get(&g.instance) else { return Ok(()) };
    let mark = &copy.ext.get("history").cloned().unwrap_or_default();
    let (Some("bisect"), Some(of)) = (mark["scratch"].as_str(), mark["of"].as_str()) else { return Ok(()) };
    if ctx.tasks.busy("timeline.bisect", of) {
        // The search without help answers itself.
        return Ok(());
    }
    let lock = ops::lock_of(ctx, of);
    let _l = lock.lock();
    let repo = Repo::new(ctx, of);
    let Some(s) = load(&repo)?.filter(|s| s.scratch == g.instance && s.result.is_none() && g.started_at >= s.since) else { return Ok(()) };
    let notice = |level, body| {
        ctx.events.emit(Event::Notice {
            level,
            title: text!("timeline.bisect.title", "Search in the history"),
            body: Some(body),
            action: None,
        });
    };
    match verdict(g, s.survive_secs) {
        Some(bad) => notice(LogLevel::Info, answer(ctx, of, bad)?.instruction),
        None => notice(
            LogLevel::Warn,
            text!(
                "timeline.bisect.inconclusive",
                "That run was too short to tell. Start the copy again and leave it open for {secs} seconds.",
                secs = s.survive_secs
            ),
        ),
    }
    Ok(())
}

/// Do the whole search without help: launch, wait, close, answer, repeat.
pub async fn run(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<TimelineBisectState> {
    let launcher = lab::launcher(ctx);
    loop {
        task.check()?;
        let (c, i) = (ctx.clone(), id.to_string());
        let v = fsx::blocking(move || state(&c, &i)).await?;
        let Some(copy) = v.scratch.clone().filter(|_| v.result.is_none()) else { return Ok(v) };
        let (c, i) = (ctx.clone(), id.to_string());
        let (survive, world) = fsx::blocking(move || {
            let s = load(&Repo::new(&c, &i))?.ctx("The search was closed")?;
            let saves = c.paths.game_dir(&s.scratch).join("saves");
            let world =
                std::fs::read_dir(saves).into_iter().flatten().flatten().next().map(|e| e.file_name().to_string_lossy().into_owned());
            Ok((s.survive_secs, world))
        })
        .await?;
        task.stage(text!(
            "timeline.stage.testing",
            "Test {n} of about {total}",
            n = v.steps_done + 1,
            total = v.steps_expected.max(v.steps_done + 1)
        ));
        if v.steps_expected > 0 {
            task.total(v.steps_expected as u64, pumice_base::tasks::Unit::Items);
            task.advance(v.steps_done as u64);
        }
        let end = lab::runner::play(ctx, &launcher, &copy, world.as_deref(), survive as u64, task).await?;
        let bad = match (end.phase, end.ready_at) {
            (GamePhase::Crashed, _) if !end.killed => true,
            (_, Some(_)) => false,
            _ => {
                return Err(Error::external("The test copy did not reach the menu, and it did not crash either")
                    .hint("Answer this test yourself: start the copy and look."));
            }
        };
        ops::finished(ctx, &copy).await;
        let (c, i, done) = (ctx.clone(), id.to_string(), v.steps_done);
        fsx::blocking(move || {
            let lock = ops::lock_of(&c, &i);
            let _l = lock.lock();
            // Somebody may have answered in the meantime.
            if state(&c, &i)?.steps_done == done { answer(&c, &i, bad).map(drop) } else { Ok(()) }
        })
        .await?;
    }
}
