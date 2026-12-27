//! Starting the game over and over, always under the same conditions, and always cleaning up.

use super::patch;
use super::stats::{Metric, schedule};
use super::{Experiment, LabRun, RunState, save};
use crate::{scratch, timeline};
use futures_util::future::BoxFuture;
use pumice_base::events::{GamePhase, GameState, QuickPlay};
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use pumice_insight::perf::{self, math};
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

pub type Sample = BTreeMap<Metric, f64>;

/// What the lab needs from the game. Replaced in tests.
pub trait Launcher: Send + Sync {
    /// Start the game, into a world when one is given. Returns once the process runs.
    fn launch<'a>(&'a self, ctx: &'a Ctx, instance: &'a str, world: Option<&'a str>) -> BoxFuture<'a, Result<String>>;
    /// Ask the game to stop. It ends some moments later.
    fn kill(&self, ctx: &Ctx, session: &str) -> Result<()>;
    /// Numbers of a finished run. Frame rate and pauses only count between `from` and `to`.
    fn measure(&self, ctx: &Ctx, instance: &str, session: &str, from: i64, to: i64) -> Result<Sample>;
}

/// Whichever launcher is in use: the real one, unless a test replaced it.
#[derive(Clone)]
pub struct Installed(pub Arc<dyn Launcher>);

impl Default for Installed {
    fn default() -> Self {
        Self(Arc::new(Game))
    }
}

/// The real game.
pub struct Game;

impl Launcher for Game {
    fn launch<'a>(&'a self, ctx: &'a Ctx, instance: &'a str, world: Option<&'a str>) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let target = world.map(|w| QuickPlay::World { folder: w.to_string() });
            let req = pumice_game::launch::LaunchRequest { instance: instance.to_string(), target, ..Default::default() };
            Ok(pumice_game::launch::launch(ctx, req).await?.session)
        })
    }

    fn kill(&self, ctx: &Ctx, session: &str) -> Result<()> {
        pumice_game::launch::kill(ctx, session)
    }

    fn measure(&self, ctx: &Ctx, instance: &str, session: &str, from: i64, to: i64) -> Result<Sample> {
        let mut out = Sample::new();
        let mut put = |m: Metric, v: Option<f64>| {
            if let Some(v) = v.filter(|v| v.is_finite()) {
                out.insert(m, v);
            }
        };
        const MB: f64 = 1024.0 * 1024.0;
        if let Some(r) = pumice_insight::stats::db::get(ctx, session)? {
            put(Metric::Startup, r.startup_ms.map(|v| v as f64));
            put(Metric::Memory, r.rss_peak.map(|v| v as f64 / MB));
        }
        if to > from
            && let Some(r) = perf::load_recording(&perf::run_dir(ctx, instance, session))?
        {
            let within = |v: &[perf::jfr::Sample]| v.iter().filter(|s| s.t >= from && s.t <= to).map(|s| s.v).collect::<Vec<f64>>();
            // Zero is a minimised window, not a slow one.
            let fps: Vec<f64> = within(&r.fps).into_iter().filter(|v| *v > 0.0).collect();
            if fps.len() >= 10 {
                put(Metric::Fps, math::median(&fps));
                put(Metric::FpsLow, math::low_1pct(&fps));
            }
            put(Metric::Tick, math::median(&within(&r.tick_ms)));
            let pauses = math::sorted(&within(&r.gc_pause_ms));
            put(Metric::GcPause, math::quantile(&pauses, 0.99));
            put(Metric::GcTime, Some(pauses.iter().sum::<f64>() * 100.0 / (to - from) as f64));
            put(Metric::LiveMemory, math::median(&within(&r.heap_after_gc)).map(|v| v / MB));
        }
        Ok(out)
    }
}

/// Longest wait for a menu or a world. Large packs install and compile for minutes.
const READY: Duration = Duration::from_secs(20 * 60);
const END: Duration = Duration::from_secs(90);

/// Mod loaders that refuse to start show a window or a screen and wait for a click, so the game
/// neither gets ready nor ends. These lines come before it.
const REFUSED: &[&str] = &[
    "Incompatible mods found!",
    "Incompatible mod set!",
    "Some of your mods are incompatible with the game or each other",
    "ModSolvingError",
    "Missing or unsupported mandatory dependencies",
    "Mod loading failures have occurred",
    "Loading errors encountered",
];
/// Seconds of silence without any work after which a game that is not ready waits for somebody.
const IDLE: u32 = 60;

enum News {
    State(GameState),
    /// It waits for a click that nobody will make.
    Stuck,
}

#[derive(Default)]
struct Start {
    refused: Option<u32>,
    idle: u32,
}

impl Start {
    async fn next(&mut self, rx: &mut Receiver<Event>, id: &str) -> Result<News> {
        loop {
            match rx.recv().await {
                Ok(Event::Game { state }) if state.instance == id => return Ok(News::State(state)),
                Ok(Event::GameLog { instance, lines, .. }) if instance == id => {
                    self.idle = 0;
                    if lines.iter().any(|l| REFUSED.iter().any(|r| l.msg.contains(r))) {
                        self.refused.get_or_insert(0);
                    }
                }
                // Once a second.
                Ok(Event::GameMetrics { instance, cpu, .. }) if instance == id => {
                    self.idle = if cpu < 0.5 { self.idle + 1 } else { 0 };
                    if let Some(n) = &mut self.refused {
                        *n += 1;
                    }
                    // Some loaders end on their own after the message.
                    if self.idle >= IDLE || self.refused.is_some_and(|n| n >= 5) {
                        return Ok(News::Stuck);
                    }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return Err(Error::internal("The launcher is closing")),
            }
        }
    }
}

/// Next state of the game in `instance`. The bus drops old messages when a reader is slow; the
/// later ones still say where the game is.
async fn next(rx: &mut Receiver<Event>, instance: &str) -> Result<GameState> {
    loop {
        match rx.recv().await {
            Ok(Event::Game { state }) if state.instance == instance => return Ok(state),
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return Err(Error::internal("The launcher is closing")),
        }
    }
}

fn over(s: &GameState) -> bool {
    matches!(s.phase, GamePhase::Exited | GamePhase::Crashed)
}

/// Stops the game if whoever waits for it goes away.
struct Stopper {
    ctx: Ctx,
    launcher: Arc<dyn Launcher>,
    session: Option<String>,
    start: tokio::task::JoinHandle<Result<String>>,
}

impl Drop for Stopper {
    fn drop(&mut self) {
        if let Some(s) = self.session.take() {
            if let Err(e) = self.launcher.kill(&self.ctx, &s) {
                tracing::warn!("stopping a test run: {e}");
            }
        } else if !self.start.is_finished()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            // Nobody has said yet which run it is; the start itself will.
            let (ctx, l) = (self.ctx.clone(), self.launcher.clone());
            let start = std::mem::replace(&mut self.start, rt.spawn(async { Err(Error::cancelled()) }));
            rt.spawn(async move {
                if let Ok(Ok(s)) = start.await {
                    let _ = l.kill(&ctx, &s);
                }
            });
        }
    }
}

/// Start the game, let it run `hold` seconds after it is ready, stop it, and return its last
/// state. A crash ends it early and is not an error.
pub async fn play(
    ctx: &Ctx,
    launcher: &Arc<dyn Launcher>,
    instance: &str,
    world: Option<&str>,
    hold: u64,
    task: &TaskCtx,
) -> Result<GameState> {
    let mut rx = ctx.events.subscribe();
    // On its own, so that a cancelled test never leaves a half-started process behind.
    let (c, l, i, w) = (ctx.clone(), launcher.clone(), instance.to_string(), world.map(str::to_string));
    let start = tokio::spawn(async move { l.launch(&c, &i, w.as_deref()).await });
    let mut running = Stopper { ctx: ctx.clone(), launcher: launcher.clone(), session: None, start };
    let (mut started, mut start, mut stuck) = (false, Start::default(), false);
    let limit = tokio::time::sleep(READY);
    tokio::pin!(limit);
    let (mut last, ready) = loop {
        tokio::select! {
            s = start.next(&mut rx, instance) => {
                let News::State(s) = s? else {
                    if let Some(s) = running.session.as_ref().filter(|_| !stuck) {
                        launcher.kill(ctx, s)?;
                        stuck = true;
                    }
                    continue;
                };
                running.session = (!over(&s)).then(|| s.session.clone());
                if over(&s) || s.ready_at.is_some() {
                    let ready = s.ready_at;
                    break (s, ready);
                }
            }
            r = &mut running.start, if !started => {
                started = true;
                r??;
            }
            _ = task.cancelled() => return Err(Error::cancelled()),
            _ = &mut limit => return Err(Error::external("The game did not get ready in time")),
        }
    };
    if over(&last) {
        if !started && last.spawned_at.is_none() {
            // It ended before there was a process: say why.
            (&mut running.start).await??;
        }
        if stuck {
            // Closed by the lab, but it had failed before that.
            return Ok(GameState { phase: GamePhase::Crashed, killed: false, ready_at: None, ..last });
        }
        return Ok(last);
    }
    let until = ready.unwrap_or_else(now_ms) + hold as i64 * 1000;
    let hold = tokio::time::sleep(Duration::from_millis((until - now_ms()).max(0) as u64));
    tokio::pin!(hold);
    loop {
        tokio::select! {
            s = next(&mut rx, instance) => {
                last = s?;
                if over(&last) {
                    running.session = None;
                    return Ok(last);
                }
            }
            _ = task.cancelled() => return Err(Error::cancelled()),
            _ = &mut hold => break,
        }
    }
    launcher.kill(ctx, &last.session)?;
    let end = tokio::time::timeout(END, async {
        loop {
            let s = next(&mut rx, instance).await?;
            if over(&s) {
                return Ok::<_, Error>(s);
            }
        }
    });
    let end = end.await.map_err(|_| Error::external("The game did not close"))??;
    running.session = None;
    // Closed by the lab after holding out: whatever its exit code, it worked.
    Ok(GameState { ready_at: end.ready_at.or(ready), killed: true, ..end })
}

/// Deletes the scratch copies, also when the task is aborted.
struct Forks {
    ctx: Ctx,
    ids: Vec<String>,
}

impl Forks {
    fn remove(ctx: &Ctx, ids: &[String]) {
        for id in ids {
            if let Err(e) = scratch::remove(ctx, id) {
                tracing::warn!("a test copy could not be deleted now: {e}");
            }
        }
    }
    async fn done(mut self) {
        let (ctx, ids) = (self.ctx.clone(), std::mem::take(&mut self.ids));
        let _ = fsx::blocking(move || {
            Self::remove(&ctx, &ids);
            Ok(())
        })
        .await;
    }
}

impl Drop for Forks {
    fn drop(&mut self) {
        let (ctx, ids) = (self.ctx.clone(), std::mem::take(&mut self.ids));
        if ids.is_empty() {
            return;
        }
        // The game was told to stop just now; give it time to let go of its files.
        std::thread::spawn(move || {
            for _ in 0..60 {
                if !ids.iter().any(|i| pumice_game::launch::is_running(&ctx, i)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            Self::remove(&ctx, &ids);
        });
    }
}

/// Worlds larger than this are copied once per variant instead of once per run.
const BIG_WORLD: u64 = 2 * 1024 * 1024 * 1024;

/// Give a copy its own fresh world. The original is only read.
fn reset_world(ctx: &Ctx, from: &str, to: &str, world: &str, again: bool) -> Result<()> {
    let rel = format!("saves/{world}");
    let source = fsx::safe_join(&ctx.paths.game_dir(from), &rel)?;
    let dest = fsx::safe_join(&ctx.paths.game_dir(to), &rel)?;
    if dest.exists() {
        if !again {
            return Ok(());
        }
        fsx::remove_all(&dest)?;
    }
    fsx::copy_dir_filtered(&source, &dest, &|p| p != Path::new("session.lock"))?;
    Ok(())
}

/// Options that would hide a difference, such as a frame limit, or stop a run.
const UNCAPPED: &[(&str, &str)] = &[
    ("maxFps", "260"),
    ("enableVsync", "false"),
    ("pauseOnLostFocus", "false"),
    ("inactivityFpsLimit", "\"minimized\""),
    ("tutorialStep", "none"),
    // The first start of a new instance otherwise waits for a click before it opens the world.
    ("onboardAccessibility", "false"),
];

/// Wait until the statistics have read the files of a run.
async fn reports(rx: &mut Receiver<Event>, session: &str) {
    let wait = async {
        loop {
            match rx.recv().await {
                Ok(Event::Custom { topic, payload }) if topic == "insight.session" && payload["session"] == session => return,
                Err(RecvError::Closed) => return,
                _ => {}
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(20), wait).await;
}

/// Run what is left of an experiment. Finished runs are kept, so a cancelled one can go on.
pub async fn run(ctx: &Ctx, mut e: Experiment, task: &TaskCtx) -> Result<Experiment> {
    let launcher = super::launcher(ctx);
    let source = ctx.instances.get(&e.instance)?;
    if pumice_game::launch::is_running(ctx, &source.id) {
        return Err(Error::conflict("The game is running").hint("Close it first: a second copy would slow the test down."));
    }
    let leftovers = scratch::list(ctx, "lab");
    if !leftovers.is_empty() {
        let c = ctx.clone();
        fsx::blocking(move || {
            Forks::remove(&c, &leftovers);
            Ok(())
        })
        .await?;
    }
    let mut again = true;
    if let Some(w) = &e.world {
        let dir = fsx::safe_join(&ctx.paths.game_dir(&source.id), &format!("saves/{w}"))?;
        if !dir.is_dir() {
            return Err(Error::not_found(format!("There is no world called \"{w}\"")));
        }
        again = fsx::blocking(move || Ok(fsx::dir_size(&dir))).await? < BIG_WORLD;
    }

    task.stage(text!("lab.stage.copies", "Making a test copy per variant"));
    let mut forks = Forks { ctx: ctx.clone(), ids: vec![] };
    for v in &e.variants {
        task.check()?;
        let from = v.patches.iter().find_map(|p| match p {
            patch::Patch::Snapshot { id } => Some(id.as_str()),
            _ => None,
        });
        let name = format!("{} ({})", source.name, v.name);
        let copy =
            timeline::fork(ctx, &source.id, from.unwrap_or("current"), name, scratch::mark("lab", &source.id), &TaskCtx::silent()).await?;
        forks.ids.push(copy.id.clone());
        ctx.instances.update(&copy.id, |i| {
            i.overrides.record_performance = Some(true);
            i.overrides.fullscreen = Some(false);
            // Scripts of the player are not part of the measurement, and may not expect a copy.
            (i.overrides.pre_launch, i.overrides.post_exit) = (Some(String::new()), Some(String::new()));
        })?;
        let free: BTreeMap<String, String> = UNCAPPED.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        patch::options(ctx, &copy.id, &free, true).await?;
        patch::apply(ctx, &copy.id, &v.patches, task).await?;
    }

    // One start per variant that does not count: it fills caches and writes missing files.
    let mut plan: Vec<(usize, Option<u32>)> = (0..e.variants.len()).map(|v| (v, None)).collect();
    plan.extend(schedule(e.variants.len(), e.repetitions, e.created_at as u64).into_iter().map(|(v, r)| (v, Some(r))));
    task.total(plan.len() as u64, Unit::Items);
    let total = plan.len();
    let mut outcome = Ok(());
    for (n, (v, round)) in plan.into_iter().enumerate() {
        let finished = |x: &LabRun| x.variant == e.variants[v].id && Some(x.round) == round && x.state != RunState::Failed;
        let broken = e.runs.iter().filter(|x| x.variant == e.variants[v].id && x.state == RunState::Failed).count() >= 2;
        if e.runs.iter().any(finished) || broken {
            task.advance(1);
            continue;
        }
        let name = e.variants[v].name.clone();
        task.stage(match round {
            None => text!("lab.stage.warm", "Warming up {name} ({n} of {total})", name = name, n = n + 1, total = total),
            Some(r) => text!("lab.stage.run", "{name}, run {round} ({n} of {total})", name = name, round = r + 1, n = n + 1, total = total),
        });
        match one(ctx, &launcher, &e, &source.id, &forks.ids[v], round, again, task).await {
            Ok(Some(mut r)) => {
                r.variant = e.variants[v].id.clone();
                e.runs.push(r);
                let (c, x) = (ctx.clone(), e.clone());
                fsx::blocking(move || save(&c, &x)).await?;
            }
            Ok(None) => {}
            Err(x) => {
                outcome = Err(x);
                break;
            }
        }
        task.advance(1);
    }
    task.stage(text!("lab.stage.cleaning", "Deleting the test copies"));
    if outcome.is_ok() {
        forks.done().await;
    }
    outcome.map(|_| e)
}

#[allow(clippy::too_many_arguments)]
async fn one(
    ctx: &Ctx,
    launcher: &Arc<dyn Launcher>,
    e: &Experiment,
    source: &str,
    copy: &str,
    round: Option<u32>,
    again: bool,
    task: &TaskCtx,
) -> Result<Option<LabRun>> {
    if let Some(w) = e.world.clone() {
        let (c, from, to) = (ctx.clone(), source.to_string(), copy.to_string());
        fsx::blocking(move || reset_world(&c, &from, &to, &w, again)).await?;
    }
    let warm = round.is_none();
    let hold = match (&e.world, warm) {
        (Some(_), false) => e.warmup_secs + e.duration_secs,
        (Some(_), true) => 10,
        // A moment at the menu, so that a crash right after it is not missed.
        (None, _) => 3,
    };
    let mut rx = ctx.events.subscribe();
    let end = play(ctx, launcher, copy, e.world.as_deref(), hold as u64, task).await?;
    let mut run = LabRun {
        variant: String::new(),
        round: round.unwrap_or(0),
        session: end.session.clone(),
        at: end.started_at,
        state: RunState::Done,
        problem: None,
        metrics: Sample::new(),
    };
    let Some(ready) = end.ready_at.filter(|_| end.phase != GamePhase::Crashed || end.killed) else {
        run.state = RunState::Failed;
        run.problem = Some(match end.phase {
            GamePhase::Crashed => text!("lab.problem.crash", "The game crashed"),
            _ => text!("lab.problem.closed", "The game was closed before it was ready"),
        });
        return Ok(Some(run));
    };
    if warm {
        return Ok(None);
    }
    let ended = end.ended_at.unwrap_or_else(now_ms);
    if ended - ready < hold as i64 * 1000 - 1500 {
        run.state = RunState::Failed;
        run.problem = Some(text!("lab.problem.short", "The game was closed too early"));
        return Ok(Some(run));
    }
    reports(&mut rx, &end.session).await;
    let from = ready + e.warmup_secs as i64 * 1000;
    let to = if e.world.is_some() { from + e.duration_secs as i64 * 1000 } else { from };
    let (c, l, i) = (ctx.clone(), launcher.clone(), copy.to_string());
    run.metrics = fsx::blocking(move || l.measure(&c, &i, &end.session, from, to)).await?;
    Ok(Some(run))
}
