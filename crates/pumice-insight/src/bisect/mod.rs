//! `bisect.*`: finds the mod that breaks an instance by switching halves on and off.
//!
//! The search is saved after every answer in `<instance>/insight/bisect.json`, together with the
//! original state of every file, which is written before anything is renamed. That is what lets
//! [`stop`] put everything back whatever happened in between.

pub mod search;

use crate::crash::engine::{Fix, FixAction};
use crate::mods::ModIndex;
use crate::stats::tracker::{Ended, Live};
use parking_lot::Mutex;
use pumice_base::content::{ContentLock, DISABLED};
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use search::{Problem, Set, Step};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Symptom {
    /// Answered by the launcher itself when the game ends.
    #[default]
    Crash,
    Visual,
    Performance,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BisectStartParams {
    pub instance: String,
    #[serde(default)]
    pub symptom: Symptom,
    /// Mods that stay on, as paths such as `mods/sodium.jar`. What they need stays on too.
    #[serde(default)]
    pub keep: Vec<String>,
    /// Seconds after reaching the menu that a run must survive to count as good. 30 by default;
    /// raise it when the crash takes a while to happen.
    #[serde(default)]
    pub survive_secs: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BisectParams {
    pub instance: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BisectAnswerParams {
    pub instance: String,
    /// True when the problem is still there with the current mods.
    pub bad: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BisectMod {
    pub path: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BisectPhase {
    #[default]
    Idle,
    Testing,
    /// There is a result, and the mods are back as they were.
    Done,
}

/// Mods that cause the problem together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CulpritGroup {
    pub mods: Vec<BisectMod>,
    /// Libraries that were on because the culprits need them.
    pub needs: Vec<BisectMod>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BisectResult {
    /// False when the problem stays without any mod.
    pub mods_to_blame: bool,
    pub culprits: Vec<CulpritGroup>,
    pub explanation: Text,
    pub fixes: Vec<Fix>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BisectState {
    pub instance: String,
    pub phase: BisectPhase,
    pub symptom: Symptom,
    /// What the player has to do now.
    pub instruction: Text,
    /// Mods that are on in this test, kept ones included.
    pub enabled: Vec<BisectMod>,
    pub disabled: Vec<BisectMod>,
    pub steps_done: u32,
    /// Total tests when a single mod is to blame.
    pub steps_expected: u32,
    pub suspects_left: u32,
    /// The launcher answers by itself when the game ends.
    pub automatic: bool,
    /// The game has run long enough for this test and can be closed.
    pub can_close: bool,
    pub result: Option<BisectResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BisectStopped {
    /// False when no search was running.
    pub restored: bool,
    /// Files that disappeared during the search and could not be put back.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Original {
    path: String,
    enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Answer {
    on: Set,
    bad: bool,
    at: i64,
    automatic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Saved {
    version: u32,
    started_at: i64,
    symptom: Symptom,
    survive_secs: u32,
    original: Vec<Original>,
    /// Mods under suspicion, by number.
    suspects: Vec<BisectMod>,
    deps: Vec<Vec<usize>>,
    kept: Vec<BisectMod>,
    history: Vec<Answer>,
    /// The set that is on now, and since when.
    testing: Option<Set>,
    testing_since: i64,
    result: Option<BisectResult>,
}

/// One change at a time: answers arrive from the UI and from finished games.
#[derive(Default)]
struct Guard(Mutex<()>);

pub fn register(r: &mut Registry) {
    r.add(
        "bisect.start",
        Scope::ContentWrite,
        "Search for the mod that breaks an instance by switching halves of the mods on and off.",
        |ctx, p: BisectStartParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            fsx::blocking({
                let (ctx, id) = (ctx.clone(), inst.id.clone());
                move || check_can_start(&ctx, &id)
            })
            .await?;
            pumice_base::hooks::before_change(&ctx, &inst.id, text!("bisect.reason", "Before searching for a broken mod")).await;
            fsx::blocking(move || start(&ctx, &inst.id, &p)).await
        },
    );
    r.add("bisect.next", Scope::ContentWrite, "Prepare the current test again and say what to do.", |ctx, p: BisectParams| async move {
        fsx::blocking(move || next(&ctx, &ctx.instances.find(&p.instance)?.id)).await
    });
    r.add(
        "bisect.answer",
        Scope::ContentWrite,
        "Say whether the problem is still there, and prepare the next test.",
        |ctx, p: BisectAnswerParams| async move {
            fsx::blocking(move || answer(&ctx, &ctx.instances.find(&p.instance)?.id, p.bad, false)).await
        },
    );
    r.add("bisect.stop", Scope::ContentWrite, "End the search and put every mod back as it was.", |ctx, p: BisectParams| async move {
        fsx::blocking(move || stop(&ctx, &ctx.instances.find(&p.instance)?.id)).await
    });
    r.add("bisect.state", Scope::InstancesRead, "Progress or result of the search in an instance.", |ctx, p: BisectParams| async move {
        fsx::blocking(move || state(&ctx, &ctx.instances.find(&p.instance)?.id)).await
    });
}

fn file(ctx: &App, instance: &str) -> PathBuf {
    ctx.paths.instance(instance).join("insight/bisect.json")
}

fn load(ctx: &App, instance: &str) -> Result<Option<Saved>> {
    fsx::read_json_opt(&file(ctx, instance))
}

fn need(ctx: &App, instance: &str) -> Result<Saved> {
    load(ctx, instance)?.ok_or_else(|| Error::not_found("No search is running in this instance").hint("Start one with bisect.start."))
}

fn check_can_start(ctx: &App, instance: &str) -> Result<()> {
    if load(ctx, instance)?.is_some_and(|s| s.result.is_none()) {
        return Err(Error::conflict("A search is already running in this instance").hint("Go on with it, or stop it first."));
    }
    not_running(ctx, instance)
}

fn not_running(ctx: &App, instance: &str) -> Result<()> {
    if ctx.ext::<Live>().is_running(instance) {
        return Err(Error::conflict("The game is running").hint("Close it first: mods cannot be changed while the game uses them."));
    }
    Ok(())
}

impl Saved {
    fn problem(&self) -> Problem {
        Problem { count: self.suspects.len(), deps: self.deps.clone() }
    }
    fn step(&self) -> Step {
        self.problem().next(&self.history.iter().map(|a| (a.on.clone(), a.bad)).collect::<Vec<_>>())
    }
    fn named(&self, s: &Set) -> Vec<BisectMod> {
        s.iter().filter_map(|i| self.suspects.get(*i).cloned()).collect()
    }
}

pub fn start(ctx: &App, instance: &str, p: &BisectStartParams) -> Result<BisectState> {
    let guard = ctx.ext::<Guard>();
    let _g = guard.0.lock();
    check_can_start(ctx, instance)?;
    let index = ModIndex::load(ctx, instance)?;
    let mods = ctx.paths.game_dir(instance).join("mods");
    let on: Vec<_> = index.mods.iter().filter(|m| m.enabled).collect();
    let provider = |id: &str| on.iter().position(|m| m.ids.iter().any(|i| i == id));
    let deps: Vec<Vec<usize>> =
        on.iter().enumerate().map(|(i, m)| m.depends.iter().filter_map(|d| provider(&d.id)).filter(|j| *j != i).collect()).collect();
    let all = Problem { count: on.len(), deps };
    let wanted: Set = on
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            let twin = mods.join(format!("{}{DISABLED}", m.file()));
            // A disabled copy with the same name leaves no free name to rename to.
            p.keep.iter().any(|k| k.trim_end_matches(DISABLED) == m.path) || twin.exists()
        })
        .map(|(i, _)| i)
        .collect();
    let kept = all.closure(&wanted);
    let suspects: Vec<usize> = (0..on.len()).filter(|i| !kept.contains(i)).collect();
    if suspects.is_empty() {
        return Err(Error::invalid("There are no mods to search in")
            .hint("Turn on the mods you had when the problem appeared, and do not keep all of them."));
    }
    let number = |i: &usize| suspects.binary_search(i).ok();
    let entry = |i: &usize| BisectMod { path: on[*i].path.clone(), name: on[*i].name.clone() };
    let mut s = Saved {
        version: 1,
        started_at: now_ms(),
        symptom: p.symptom,
        survive_secs: p.survive_secs.unwrap_or(30),
        original: index.mods.iter().map(|m| Original { path: m.path.clone(), enabled: m.enabled }).collect(),
        deps: suspects.iter().map(|i| all.deps[*i].iter().filter_map(&number).collect()).collect(),
        suspects: suspects.iter().map(entry).collect(),
        kept: kept.iter().map(entry).collect(),
        history: vec![],
        testing: None,
        testing_since: 0,
        result: None,
    };
    fsx::write_json(&file(ctx, instance), &s)?;
    advance(ctx, instance, &mut s)?;
    Ok(view(ctx, instance, &s))
}

pub fn next(ctx: &App, instance: &str) -> Result<BisectState> {
    let guard = ctx.ext::<Guard>();
    let _g = guard.0.lock();
    let mut s = need(ctx, instance)?;
    if s.result.is_none() && !ctx.ext::<Live>().is_running(instance) {
        advance(ctx, instance, &mut s)?;
    }
    Ok(view(ctx, instance, &s))
}

pub fn answer(ctx: &App, instance: &str, bad: bool, automatic: bool) -> Result<BisectState> {
    let guard = ctx.ext::<Guard>();
    let _g = guard.0.lock();
    let mut s = need(ctx, instance)?;
    not_running(ctx, instance)?;
    let Some(on) = s.testing.take().filter(|_| s.result.is_none()) else {
        return Err(Error::conflict("There is no test waiting for an answer"));
    };
    s.history.push(Answer { on, bad, at: now_ms(), automatic });
    // Saved before the files move, so a failure below never loses the answer.
    fsx::write_json(&file(ctx, instance), &s)?;
    advance(ctx, instance, &mut s)?;
    Ok(view(ctx, instance, &s))
}

pub fn state(ctx: &App, instance: &str) -> Result<BisectState> {
    Ok(match load(ctx, instance)? {
        Some(s) => view(ctx, instance, &s),
        None => BisectState { instance: instance.into(), instruction: text!("bisect.idle", "No search is running."), ..Default::default() },
    })
}

pub fn stop(ctx: &App, instance: &str) -> Result<BisectStopped> {
    let guard = ctx.ext::<Guard>();
    let _g = guard.0.lock();
    let Some(s) = load(ctx, instance)? else { return Ok(BisectStopped { restored: false, missing: vec![] }) };
    // After a result the files are already back, and the player may have changed them since.
    let missing = if s.result.is_none() {
        not_running(ctx, instance)?;
        restore(ctx, instance, &s)?
    } else {
        vec![]
    };
    fsx::remove_all(&file(ctx, instance))?;
    announce(ctx, instance);
    Ok(BisectStopped { restored: true, missing })
}

/// Work out the next test and put the files in place, or finish.
fn advance(ctx: &App, instance: &str, s: &mut Saved) -> Result<()> {
    match s.step() {
        Step::Test { on, .. } => {
            let on_paths: Vec<&str> = on.iter().map(|i| s.suspects[*i].path.as_str()).collect();
            let plan: Vec<(String, bool)> = s.suspects.iter().map(|m| (m.path.clone(), on_paths.contains(&m.path.as_str()))).collect();
            if let Err(e) = apply(ctx, instance, &plan) {
                let _ = restore(ctx, instance, s);
                return Err(e.hint("Your mods were put back. Try again with bisect.next."));
            }
            if s.testing.as_ref() != Some(&on) {
                s.testing_since = now_ms();
            }
            s.testing = Some(on);
        }
        Step::Found(groups) => {
            let p = s.problem();
            let culprits: Vec<CulpritGroup> = groups
                .iter()
                .map(|g| {
                    let tops = p.tops(g);
                    CulpritGroup { needs: s.named(&g.difference(&tops).copied().collect()), mods: s.named(&tops) }
                })
                .collect();
            if s.symptom == Symptom::Crash {
                for g in &culprits {
                    let paths: Vec<String> = g.mods.iter().map(|m| m.path.clone()).collect();
                    if let Err(e) = crate::learned::blame(ctx, instance, &paths, true) {
                        tracing::warn!("the result of the search is not remembered: {e}");
                    }
                }
            }
            s.result = Some(found(instance, culprits));
        }
        Step::NotMods => {
            s.result = Some(BisectResult {
                mods_to_blame: false,
                culprits: vec![],
                explanation: text!(
                    "bisect.notMods",
                    "The problem is still there with the mods off, so they are not to blame. Repairing the game files is the next thing to try."
                ),
                fixes: vec![Fix {
                    id: "repair".into(),
                    label: text!("crash.fix.repair", "Repair the game files"),
                    detail: text!(
                        "crash.fix.repair.detail",
                        "Checks every file and downloads the broken ones again. Worlds and mods are not touched."
                    ),
                    action: FixAction::Call { method: "game.install".into(), params: json!({"instance": instance, "repair": true}) },
                    safe: true,
                    auto: true,
                }],
            });
        }
    }
    if s.result.is_some() {
        s.testing = None;
        restore(ctx, instance, s)?;
    }
    fsx::write_json(&file(ctx, instance), s)?;
    announce(ctx, instance);
    Ok(())
}

fn found(instance: &str, culprits: Vec<CulpritGroup>) -> BisectResult {
    let names = |g: &CulpritGroup| g.mods.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" + ");
    let explanation = match &culprits[..] {
        [one] if one.mods.len() == 1 => text!("bisect.one", "{mod} causes the problem. Without it, everything works.", mod = names(one)),
        [one] => text!("bisect.together", "These mods only fail together: {mods}. Turning one of them off is enough.", mods = names(one)),
        many => text!(
            "bisect.several",
            "More than one mod causes the problem: {mods}.",
            mods = many.iter().map(names).collect::<Vec<_>>().join(", ")
        ),
    };
    let fixes = culprits
        .iter()
        .flat_map(|g| &g.mods)
        .map(|m| Fix {
            id: format!("disable-mod:{}", m.path),
            label: text!("crash.fix.disableMod", "Turn off {mod}", mod = m.name),
            detail: text!("crash.fix.disableMod.detail", "The mod stays in the folder but does not load. You can turn it on again at any time. If another mod needs it, turn that one off too."),
            action: FixAction::Call { method: "content.toggle".into(), params: json!({"instance": instance, "paths": [m.path], "enabled": false}) },
            safe: true,
            auto: true,
        })
        .collect();
    BisectResult { mods_to_blame: true, culprits, explanation, fixes }
}

/// Rename files so that each path is on or off, and keep `content.json` in step. Returns the paths
/// that exist under neither name.
fn apply(ctx: &App, instance: &str, plan: &[(String, bool)]) -> Result<Vec<String>> {
    let game = ctx.paths.game_dir(instance);
    let mut missing = vec![];
    for (path, on) in plan {
        let live = fsx::safe_join(&game, path)?;
        let off = fsx::safe_join(&game, &format!("{path}{DISABLED}"))?;
        let (from, to) = if *on { (&off, &live) } else { (&live, &off) };
        match (from.exists(), to.exists()) {
            (true, false) => fsx::rename_retry(from, to).with_ctx(|| format!("Switching {path}"))?,
            (false, false) => missing.push(path.clone()),
            // Already in place, or both exist and touching either would lose one.
            _ => {}
        }
    }
    let mut lock = ContentLock::load(ctx, instance)?;
    let mut changed = false;
    for (path, on) in plan {
        if let Some(e) = lock.entries.iter_mut().find(|e| &e.path == path && e.enabled != *on) {
            e.enabled = *on;
            changed = true;
        }
    }
    if changed {
        lock.save(ctx, instance)?;
    }
    Ok(missing)
}

fn restore(ctx: &App, instance: &str, s: &Saved) -> Result<Vec<String>> {
    // Twins, a file on and a copy of it off, share one path: the enabled entry wins, and neither
    // was ever touched.
    let plan: Vec<(String, bool)> = s
        .original
        .iter()
        .filter(|o| o.enabled || !s.original.iter().any(|x| x.enabled && x.path == o.path))
        .map(|o| (o.path.clone(), o.enabled))
        .collect();
    apply(ctx, instance, &plan)
}

fn announce(ctx: &App, instance: &str) {
    ctx.events.emit(Event::Custom { topic: "insight.bisect".into(), payload: json!({"instance": instance}) });
}

fn view(ctx: &App, instance: &str, s: &Saved) -> BisectState {
    let done = s.history.len() as u32;
    let mut v = BisectState { instance: instance.into(), symptom: s.symptom, steps_done: done, ..Default::default() };
    if let Some(r) = &s.result {
        v.phase = BisectPhase::Done;
        v.steps_expected = done;
        v.instruction = r.explanation.clone();
        v.result = Some(r.clone());
        return v;
    }
    v.phase = BisectPhase::Testing;
    v.automatic = s.symptom == Symptom::Crash;
    let left = match s.step() {
        Step::Test { suspects, .. } => suspects,
        _ => 1,
    };
    v.suspects_left = left as u32;
    v.steps_expected = done + search::expected(left);
    let on = s.testing.clone().unwrap_or_default();
    v.enabled = s.kept.iter().cloned().chain(s.named(&on)).collect();
    v.disabled = s.suspects.iter().enumerate().filter(|(i, _)| !on.contains(i)).map(|(_, m)| m.clone()).collect();
    let ready = ctx.ext::<Live>().ready_since(instance);
    v.can_close = v.automatic && ready.is_some_and(|r| now_ms() - r >= s.survive_secs as i64 * 1000);
    v.instruction = if v.can_close {
        text!("bisect.canClose", "It works with these mods. Close the game to go on.")
    } else {
        match s.symptom {
            Symptom::Crash => text!(
                "bisect.playCrash",
                "Start the game and do what made it crash. If it holds for {secs} seconds in the menu or a world, close it normally.",
                secs = s.survive_secs
            ),
            Symptom::Visual => {
                text!("bisect.playVisual", "Start the game and look whether the problem is still there. Then close it and answer.")
            }
            Symptom::Performance => text!(
                "bisect.playPerformance",
                "Start the game, play in the same place for a minute and see whether it is still slow. Then close it and answer."
            ),
        }
    };
    v
}

/// What a finished run says about the current test. `None` when it says nothing.
fn verdict(s: &Saved, e: &Ended) -> Option<bool> {
    if e.killed {
        return None;
    }
    if e.crashed {
        return Some(true);
    }
    let survived = e.ready_at.is_some_and(|r| e.ended_at - r >= s.survive_secs as i64 * 1000);
    survived.then_some(false)
}

/// Called when a run ends.
pub async fn on_session(ctx: &Ctx, e: &Ended) -> Result<()> {
    let (c, e) = (ctx.clone(), e.clone());
    fsx::blocking(move || {
        let Some(s) = load(&c, &e.instance)? else { return Ok(()) };
        let started = crate::stats::db::get(&c, &e.session)?.map_or(0, |r| r.started_at);
        if s.symptom != Symptom::Crash || s.result.is_some() || s.testing.is_none() || started < s.testing_since {
            return Ok(());
        }
        let notice = |level, body: Text| {
            c.events.emit(Event::Notice {
                level,
                title: text!("bisect.title", "Search for the broken mod"),
                body: Some(body),
                action: None,
            });
        };
        match verdict(&s, &e) {
            Some(bad) => {
                let v = answer(&c, &e.instance, bad, true)?;
                notice(LogLevel::Info, v.instruction);
            }
            None => notice(
                LogLevel::Warn,
                text!(
                    "bisect.inconclusive",
                    "That run was too short to tell. Start the game again and leave it open for {secs} seconds.",
                    secs = s.survive_secs
                ),
            ),
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests;
