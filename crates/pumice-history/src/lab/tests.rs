use super::runner::*;
use super::*;
use crate::scratch;
use crate::testkit::*;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use pumice_base::events::{GamePhase, GameState, LogLevel, LogLine};
use pumice_base::settings::MemoryChoice;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// A game made of events. Its speed depends on the files it was started with.
#[derive(Default)]
struct Fake {
    n: AtomicU32,
    log: Mutex<Vec<String>>,
    killed: Mutex<Vec<String>>,
    /// Crash when this file is there.
    crash_on: Mutex<Option<String>>,
    /// Show an error and wait for a click when this file is there.
    refuse_on: Mutex<Option<String>>,
    hang: AtomicBool,
    live: Mutex<std::collections::HashMap<String, GameState>>,
}

fn state(session: &str, instance: &str) -> GameState {
    let now = now_ms();
    GameState {
        session: session.into(),
        instance: instance.into(),
        phase: GamePhase::Preparing,
        pid: None,
        started_at: now,
        spawned_at: None,
        ready_at: None,
        ended_at: None,
        exit_code: None,
        account: None,
        target: None,
        crash_report: None,
        killed: false,
    }
}

struct Shared(Arc<Fake>);

impl Launcher for Shared {
    fn launch<'a>(&'a self, ctx: &'a Ctx, instance: &'a str, world: Option<&'a str>) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let f = &self.0;
            let session = format!("s{}", f.n.fetch_add(1, Ordering::SeqCst));
            let mut s = state(&session, instance);
            let game = ctx.paths.game_dir(instance);
            if let Some(w) = world {
                assert_eq!(
                    std::fs::read_to_string(game.join("saves").join(w).join("level.dat")).unwrap(),
                    "fresh",
                    "every run starts from the same world"
                );
                std::fs::write(game.join("saves").join(w).join("level.dat"), "played").unwrap();
            }
            f.log.lock().push(ctx.instances.get(instance).unwrap().name.clone());
            ctx.events.emit(Event::Game { state: s.clone() });
            s.spawned_at = Some(now_ms());
            s.phase = GamePhase::Starting;
            f.live.lock().insert(session.clone(), s.clone());
            ctx.events.emit(Event::Game { state: s.clone() });
            if f.hang.load(Ordering::SeqCst) {
                return Ok(session);
            }
            if f.refuse_on.lock().as_ref().is_some_and(|c| game.join(c).exists()) {
                let line = LogLine { t: now_ms(), level: LogLevel::Error, src: None, msg: "Incompatible mods found!".into() };
                let (s, i) = (session.clone(), instance.to_string());
                ctx.events.emit(Event::GameLog { session: s.clone(), instance: i.clone(), lines: Arc::new(vec![line]) });
                for _ in 0..5 {
                    let (session, instance) = (s.clone(), i.clone());
                    ctx.events.emit(Event::GameMetrics { session, instance, cpu: 0.0, rss: 1, heap_used: None, heap_max: None });
                }
                return Ok(session);
            }
            let crash = f.crash_on.lock().as_ref().is_some_and(|c| game.join(c).exists());
            s.phase = if crash { GamePhase::Crashed } else { GamePhase::Running };
            if crash {
                s.ended_at = Some(now_ms());
            } else {
                // Pretend that it has been up for long, so that nobody has to wait.
                s.ready_at = Some(now_ms() - 3_600_000);
            }
            f.live.lock().insert(session.clone(), s.clone());
            ctx.events.emit(Event::Game { state: s });
            Ok(session)
        })
    }

    fn kill(&self, ctx: &Ctx, session: &str) -> Result<()> {
        self.0.killed.lock().push(session.into());
        let Some(mut s) = self.0.live.lock().remove(session) else { return Err(Error::not_found("not running")) };
        (s.phase, s.killed, s.ended_at) = (GamePhase::Exited, true, Some(now_ms()));
        ctx.events.emit(Event::Game { state: s });
        ctx.events.emit(Event::Custom { topic: "insight.session".into(), payload: json!({ "session": session }) });
        Ok(())
    }

    fn measure(&self, ctx: &Ctx, instance: &str, session: &str, from: i64, to: i64) -> Result<Sample> {
        assert!(to >= from);
        let game = ctx.paths.game_dir(instance);
        let noise = session[1..].parse::<f64>().unwrap() % 3.0;
        let fps = if game.join("mods/slow.jar").exists() { 60.0 } else { 90.0 };
        let mb = if let Some(MemoryChoice::Fixed { max_mb, .. }) = ctx.instances.get(instance)?.overrides.memory {
            max_mb as f64
        } else {
            4000.0
        };
        Ok([(Metric::Fps, fps + noise), (Metric::Memory, mb + noise), (Metric::Startup, 20_000.0 + noise * 10.0)].into())
    }
}

fn setup() -> (tempfile::TempDir, Ctx, Arc<Fake>) {
    let d = tempfile::tempdir().unwrap();
    let ctx = app(d.path());
    instance(&ctx, "a", "1.21.11");
    jar(&ctx, "a", "mods/slow.jar", "slow", "1", &[]);
    put(&ctx, "a", "saves/W/level.dat", "fresh");
    put(&ctx, "a", "options.txt", "maxFps:60\nenableVsync:true\n");
    let f = Arc::new(Fake::default());
    ctx.set_ext(Installed(Arc::new(Shared(f.clone()))));
    (d, ctx, f)
}

fn plan(world: bool) -> LabCreateParams {
    let off = Patch::Mods { enable: vec![], disable: vec!["mods/slow.jar".into()] };
    let v = |name: &str, patches| Variant { id: String::new(), name: name.into(), patches };
    LabCreateParams {
        instance: "a".into(),
        world: world.then(|| "W".into()),
        variants: vec![v("With", vec![]), v("Without", vec![off])],
        repetitions: 4,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_whole_experiment() {
    let (_d, ctx, f) = setup();
    let before = tree(&ctx, "a");
    let e = create(&ctx, plan(true)).unwrap();
    let done = run(&ctx, e, &TaskCtx::silent()).await.unwrap();
    assert_eq!(tree(&ctx, "a"), before, "the real instance is only read");
    assert_eq!(ctx.instances.list().len(), 1, "the copies are gone");
    assert_eq!(f.log.lock().len(), 2 + 8, "one warm-up per variant and four rounds");
    assert_eq!(f.killed.lock().len(), 10);
    assert_eq!(done.runs.len(), 8, "warm-ups are not kept");

    let r = result(Experiment { finished_at: Some(1), ..load(&ctx, &done.id).unwrap() });
    let fps = r.variants[1].compared.iter().find(|c| c.metric == Metric::Fps).unwrap();
    assert_eq!((fps.better, fps.certainty), (Some(true), Certainty::VeryLikely));
    assert!(
        r.summary[0].en.starts_with("Without is ") && r.summary[0].en.ends_with("% faster than With, very likely real."),
        "{}",
        r.summary[0].en
    );
    assert_eq!(r.winner.as_deref(), Some("v2"));
    let start = r.variants[1].compared.iter().find(|c| c.metric == Metric::Startup).unwrap();
    assert_eq!(start.better, None);

    apply(&ctx, "a", &done.variants[1], &TaskCtx::silent()).await.unwrap();
    assert!(get(&ctx, "a", "mods/slow.jar").is_none() && get(&ctx, "a", "mods/slow.jar.disabled").is_some());
    assert!(get(&ctx, "a", "options.txt").unwrap().contains("maxFps:60"), "test settings stay in the test");
    let l = timeline::list(&ctx, "a").unwrap();
    assert_eq!((l.entries.len(), l.pending.is_some()), (1, true), "and it can be undone");
}

#[tokio::test]
async fn a_search_goes_past_games_that_wait_at_an_error() {
    let (_d, ctx, f) = setup();
    *f.refuse_on.lock() = Some("mods/bad.jar".into());
    let shot = |n: &str| timeline::ops::take(&ctx, "a", timeline::ops::Take::auto(Text::raw(n))).unwrap().0.id;
    let good = shot("good");
    for m in ["one", "bad", "two", "three"] {
        jar(&ctx, "a", &format!("mods/{m}.jar"), m, "1", &[]);
        shot(m);
    }
    let p =
        timeline::bisect::TimelineBisectParams { instance: "a".into(), good: Some(good), bad: None, survive_secs: Some(1), world: None };
    timeline::bisect::start(&ctx, "a", &p).unwrap();
    let done = timeline::bisect::run(&ctx, "a", &TaskCtx::silent()).await.unwrap();
    assert_eq!(done.result.unwrap().changes[0].paths, ["mods/bad.jar"]);
    assert!(scratch::list(&ctx, "bisect").is_empty());
}

#[tokio::test]
async fn cancelling_leaves_nothing_behind() {
    let (_d, ctx, f) = setup();
    f.hang.store(true, Ordering::SeqCst);
    let e = create(&ctx, plan(false)).unwrap();
    let info = ctx.tasks.spawn(&ctx, TaskSpec::new("lab.run", Text::raw("x")), move |ctx, t| async move { run(&ctx, e, &t).await });
    for _ in 0..200 {
        if !f.live.lock().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(scratch::list(&ctx, "lab").len(), 2);
    ctx.tasks.cancel(&info.id).unwrap();
    let t = ctx.tasks.wait(&info.id).await.unwrap();
    assert_eq!(t.state, pumice_base::tasks::TaskState::Cancelled);
    assert!(f.live.lock().is_empty(), "the game it started is stopped");
    for _ in 0..200 {
        if scratch::list(&ctx, "lab").is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the copies are still there");
}

#[tokio::test]
async fn a_variant_that_crashes_is_dropped() {
    let (_d, ctx, f) = setup();
    *f.crash_on.lock() = Some("mods/slow.jar".into());
    let e = create(&ctx, plan(false)).unwrap();
    let done = run(&ctx, e, &TaskCtx::silent()).await.unwrap();
    let count = |s| done.runs.iter().filter(|r| r.state == s).count();
    assert_eq!((count(RunState::Failed), count(RunState::Done)), (2, 4));
    let r = result(done);
    assert_eq!((r.variants[0].failed, r.winner), (2, None));
    assert!(r.notes.iter().any(|n| n.key == "lab.note.failed"));
}

#[tokio::test]
async fn a_stopped_experiment_goes_on() {
    let (_d, ctx, f) = setup();
    let mut e = create(&ctx, plan(false)).unwrap();
    e.runs = vec![LabRun {
        variant: "v1".into(),
        round: 2,
        session: "old".into(),
        at: 0,
        state: RunState::Done,
        problem: None,
        metrics: Sample::new(),
    }];
    let done = run(&ctx, e, &TaskCtx::silent()).await.unwrap();
    assert_eq!((done.runs.len(), f.log.lock().len()), (8, 2 + 7));
}

#[test]
fn the_smallest_of_equals_wins() {
    let (_d, ctx, _) = setup();
    let memory = |mb: u32| vec![Patch::Memory { memory: MemoryChoice::Fixed { min_mb: 512, max_mb: mb } }];
    let mut p = plan(true);
    p.variants = [2, 4, 6].map(|gb| Variant { id: String::new(), name: format!("{gb} GB"), patches: memory(gb * 1024) }).into();
    let e = create(&ctx, p).unwrap();
    let with = |fps: [f64; 3]| {
        let one = |v: usize, round: u32| LabRun {
            variant: format!("v{}", v + 1),
            round,
            session: format!("{v}-{round}"),
            at: 0,
            state: RunState::Done,
            problem: None,
            metrics: [(Metric::Fps, fps[v] + [-3.0, 1.0, 0.0, 3.0, -1.0][round as usize])].into(),
        };
        let runs = (0..5).flat_map(|r| (0..3).map(move |v| (v, r))).map(|(v, r)| one(v, r)).collect();
        result(Experiment { finished_at: Some(1), runs, ..e.clone() })
    };
    let r = with([106.0, 130.0, 132.0]);
    assert_eq!(r.winner.as_deref(), Some("v2"), "6 GB is not clearly better than 4 GB");
    assert_eq!(r.summary.len(), 3);
    assert!(r.summary[2].en.contains("6 GB") && r.summary[2].en.contains("4 GB"), "{}", r.summary[2].en);
    let r = with([106.0, 130.0, 160.0]);
    assert_eq!((r.winner.as_deref(), r.summary.len()), (Some("v3"), 2));
}

#[test]
fn plans_are_checked() {
    let (_d, ctx, _) = setup();
    let bad = |f: &dyn Fn(&mut LabCreateParams)| {
        let mut p = plan(true);
        f(&mut p);
        create(&ctx, p).unwrap_err()
    };
    bad(&|p| p.variants.truncate(1));
    bad(&|p| p.variants[1].patches.clear());
    bad(&|p| p.world = Some("../..".into()));
    bad(&|p| p.world = Some("Nope".into()));
    bad(&|p| p.repetitions = 1);
    bad(&|p| p.variants[0].patches = vec![Patch::Snapshot { id: "123".into() }]);
    assert!(load(&ctx, "../settings").is_err());
    let e = create(&ctx, plan(true)).unwrap();
    assert_eq!(all(&ctx).unwrap(), std::slice::from_ref(&e));
    let i = info(&ctx, e);
    assert_eq!((i.runs_total, i.runs_done), (8, 0));
    assert!(i.estimate_secs > 8 * 90);
}

#[test]
fn suggestions_can_be_created() {
    let (_d, ctx, _) = setup();
    pumice_insight::stats::db::latest(&ctx, "a").unwrap();
    timeline::ops::take(&ctx, "a", timeline::ops::Take::auto(Text::raw("one"))).unwrap();
    jar(&ctx, "a", "mods/new.jar", "fresh", "1", &[]);
    timeline::ops::take(&ctx, "a", timeline::ops::Take::auto(Text::raw("two"))).unwrap();
    let mut lock = pumice_base::content::ContentLock::default();
    let mut e = pumice_content::scan::entry_from("mods/new.jar", pumice_base::content::ContentKind::Mod, None, None);
    e.enabled = true;
    lock.upsert(e);
    lock.save(&ctx, "a").unwrap();
    let s = suggest::suggest(&ctx, &ctx.instances.get("a").unwrap()).unwrap();
    assert!(s.iter().any(|x| x.id == "recent"), "{s:?}");
    for x in s {
        create(&ctx, x.experiment).unwrap();
    }
}

#[tokio::test]
async fn the_history_search_can_play_by_itself() {
    let (_d, ctx, f) = setup();
    let shot = |s: &str| timeline::ops::take(&ctx, "a", timeline::ops::Take::auto(Text::raw(s))).unwrap().0;
    let good = shot("good");
    for i in 0..5 {
        put(&ctx, "a", &format!("config/{i}.txt"), "x");
        shot("step");
    }
    *f.crash_on.lock() = Some("config/3.txt".into());
    let p =
        timeline::bisect::TimelineBisectParams { instance: "a".into(), good: Some(good.id), bad: None, survive_secs: Some(1), world: None };
    timeline::bisect::start(&ctx, "a", &p).unwrap();
    let r = timeline::bisect::run(&ctx, "a", &TaskCtx::silent()).await.unwrap().result.unwrap();
    assert_eq!(r.changes[0].paths, ["config/3.txt"]);
    assert_eq!(ctx.instances.list().len(), 1);
}

/// The real thing: `PUMICE_HOME=C:/pumice-live cargo test -p pumice-history --lib live_lab -- --ignored --nocapture`
///
/// `LAB_INSTANCE` names the instance (the most recent one by default) and `LAB_WORLD` a world of
/// it. Without a world only the start-up is measured.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "starts the real game several times"]
async fn live_lab() {
    let home = std::env::var_os("PUMICE_HOME").is_none().then(|| "C:/pumice-live".into());
    let ctx = App::new(pumice_base::paths::Paths::resolve(home)).unwrap();
    pumice_insight::init(&ctx);
    let inst = match std::env::var("LAB_INSTANCE") {
        Ok(i) => ctx.instances.find(&i).unwrap(),
        Err(_) => ctx.instances.list().first().expect("an installed instance").clone(),
    };
    let preset = |p: &str| Variant { id: String::new(), name: p.into(), patches: vec![Patch::Jvm { preset: Some(p.into()), args: None }] };
    let p = LabCreateParams {
        instance: inst.id.clone(),
        name: "Live test".into(),
        world: std::env::var("LAB_WORLD").ok(),
        variants: vec![preset("balanced"), preset("low-latency")],
        repetitions: 2,
        duration_secs: 30,
        warmup_secs: 15,
    };
    let e = create(&ctx, p).unwrap();
    let id = e.id.clone();
    let info = ctx.tasks.spawn(&ctx, TaskSpec::new("lab.run", Text::raw("live")), move |ctx, t| async move { run(&ctx, e, &t).await });
    let mut rx = ctx.events.subscribe();
    let c = ctx.clone();
    tokio::spawn(async move {
        let mut last = String::new();
        while let Ok(e) = rx.recv().await {
            if let Event::Task { task } = e
                && let Some(s) = task.stage.filter(|s| s.en != last)
            {
                eprintln!("{} {}", task.kind, s.en);
                last = s.en;
            }
        }
        drop(c);
    });
    let t = ctx.tasks.wait(&info.id).await.unwrap();
    assert!(t.error.is_none(), "{:?}", t.error);
    let r = result(load(&ctx, &id).unwrap());
    eprintln!("{}", serde_json::to_string_pretty(&r).unwrap());
    assert!(scratch::list(&ctx, "lab").is_empty());
}
