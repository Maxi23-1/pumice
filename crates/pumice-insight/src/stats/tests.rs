use super::*;
use crate::crash::CrashAnalyzeParams;
use db::{ContentItem, SessionRow};
use pumice_base::events::{GamePhase, GameState, LogLevel, LogLine, QuickPlay};
use tracker::{Live, handle};

fn state(session: &str, phase: GamePhase, start: i64) -> GameState {
    GameState {
        session: session.into(),
        instance: "pack".into(),
        phase,
        pid: Some(1),
        started_at: start,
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

fn game(ctx: &App) {
    ctx.instances.create(Instance::new("pack".into(), "Pack".into(), "1.21.1".into(), None)).unwrap();
}

fn log(session: &str, lines: &[(i64, &str)]) -> Event {
    let lines = lines
        .iter()
        .map(|(t, m)| LogLine { t: *t, level: LogLevel::Info, src: Some("Render thread".into()), msg: m.to_string() })
        .collect();
    Event::GameLog { session: session.into(), instance: "pack".into(), lines: Arc::new(lines) }
}

async fn send(ctx: &Ctx, now: i64, e: Event) -> Option<tracker::Ended> {
    handle(ctx, Some(e), now).await.unwrap()
}

/// The work after a run is detached; its last step is an event.
async fn settled(rx: &mut tokio::sync::broadcast::Receiver<Event>) {
    loop {
        if let Event::Custom { topic, .. } =
            tokio::time::timeout(std::time::Duration::from_secs(20), rx.recv()).await.expect("no end").unwrap()
            && topic == "insight.session"
        {
            return;
        }
    }
}

#[tokio::test]
async fn accounts_for_a_whole_run() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx);
    let mut rx = ctx.events.subscribe();
    let t0 = now_ms() - 3_600_000;
    let g = |p, f: fn(&mut GameState, i64)| {
        let mut s = state("s1", p, t0);
        f(&mut s, t0);
        Event::Game { state: s }
    };
    send(&ctx, t0, g(GamePhase::Preparing, |_, _| {})).await;
    assert!(ctx.ext::<Live>().sessions().is_empty(), "nothing runs yet");
    send(&ctx, t0 + 1000, g(GamePhase::Starting, |s, t| s.spawned_at = Some(t + 1000))).await;
    assert!(ctx.ext::<Live>().is_running("pack"));
    send(&ctx, t0 + 2000, log("s1", &[(t0 + 2000, "Loading Minecraft 1.21.1 with Fabric Loader 0.16")])).await;
    send(&ctx, t0 + 21_000, g(GamePhase::Running, |s, t| (s.spawned_at, s.ready_at) = (Some(t + 1000), Some(t + 21_000)))).await;
    for (cpu, rss) in [(10.0, 1000), (30.0, 3000)] {
        send(
            &ctx,
            t0 + 22_000,
            Event::GameMetrics { session: "s1".into(), instance: "pack".into(), cpu, rss, heap_used: Some(rss / 2), heap_max: Some(4000) },
        )
        .await;
    }
    // A world, whose folder is found through level.dat.
    send(&ctx, t0 + 30_000, log("s1", &[(t0 + 30_000, "Starting integrated minecraft server version 1.21.1")])).await;
    for m in 1..=5 {
        handle(&ctx, None, t0 + 30_000 + m * 60_000).await.unwrap();
    }
    fsx::write_atomic(&ctx.paths.game_dir("pack").join("saves/New World (2)/level.dat"), b"x").unwrap();
    // The computer sleeps for half an hour: not play time.
    let wake = t0 + 330_000 + 1_800_000;
    send(
        &ctx,
        wake,
        log(
            "s1",
            &[
                (wake, "Saving chunks for level 'ServerLevel[New World]'/minecraft:overworld"),
                (wake, "Stopping singleplayer server as player logged out"),
            ],
        ),
    )
    .await;
    handle(&ctx, None, wake).await.unwrap();
    send(&ctx, wake + 10_000, log("s1", &[(wake + 10_000, "Connecting to Play.Example.net., 25565")])).await;
    let end = wake + 60_000;
    let mut last = state("s1", GamePhase::Exited, t0);
    (last.ended_at, last.exit_code) = (Some(end), Some(0));
    let e = send(&ctx, end, Event::Game { state: last.clone() }).await.unwrap();
    assert_eq!((e.crashed, e.ready_at), (false, Some(t0 + 21_000)));
    settled(&mut rx).await;
    // A repeated final event must not count twice.
    send(&ctx, end, Event::Game { state: last }).await;

    let r = db::get(&ctx, "s1").unwrap().unwrap();
    assert_eq!(r.active_secs, (330_000 - 1000 + 90_000 + 60_000) / 1000);
    assert_eq!(
        (r.startup_ms, r.rss_peak, r.rss_avg, r.heap_avg, r.cpu_avg),
        (Some(20_000), Some(3000), Some(2000), Some(1000), Some(20.0))
    );
    assert_eq!((r.exit_code, r.crashed, r.ended_at, r.repaired), (Some(0), false, Some(end), false));
    let i = ctx.instances.get("pack").unwrap();
    assert_eq!((i.play_time_secs, i.launches, i.last_played), (r.active_secs, 1, Some(end)));

    let page = sessions(&ctx, StatsSessionsParams { instance: Some("Pack".into()), ..Default::default() }).unwrap();
    let v: Vec<_> = page.items[0].visits.iter().map(|v| (v.kind.as_str(), v.name.as_str(), v.ended_at.unwrap() - v.started_at)).collect();
    assert_eq!(v, [("world", "New World (2)", 2_100_000), ("server", "play.example.net", 50_000)]);
    // The report of the start is written in the background.
    let mut start = crate::perf::startup::load(&ctx, "pack", Some("s1"));
    for _ in 0..200 {
        if start.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        start = crate::perf::startup::load(&ctx, "pack", Some("s1"));
    }
    assert!(start.unwrap().complete);
    let o = overview(&ctx, StatsOverviewParams { days: 30 }).unwrap();
    assert_eq!(
        (o.totals.sessions, o.worlds[0].instance.as_deref(), o.servers[0].id.as_str(), o.instances[0].name.as_str()),
        (1, Some("pack"), "play.example.net", "Pack")
    );
    assert_eq!(o.streaks.current.min(1), 1);
}

#[tokio::test]
async fn a_crash_is_diagnosed_from_the_console() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx);
    let mut rx = ctx.events.subscribe();
    let t0 = now_ms();
    let mut s = state("s1", GamePhase::Starting, t0);
    s.spawned_at = Some(t0);
    s.target = Some(QuickPlay::World { folder: "Base".into() });
    send(&ctx, t0, Event::Game { state: s.clone() }).await;
    // The JVM says this before any log file exists.
    let raw = LogLine { t: t0, level: LogLevel::Error, src: None, msg: "Unrecognized VM option 'UseConcMarkSweepGC'".into() };
    send(&ctx, t0, Event::GameLog { session: "s1".into(), instance: "pack".into(), lines: Arc::new(vec![raw]) }).await;
    (s.phase, s.exit_code, s.ended_at) = (GamePhase::Crashed, Some(1), Some(t0 + 500));
    assert!(send(&ctx, t0 + 500, Event::Game { state: s }).await.unwrap().crashed);
    settled(&mut rx).await;
    assert_eq!(db::get(&ctx, "s1").unwrap().unwrap().rule_id.as_deref(), Some("bad-jvm-option"));
    let a = crate::crash::analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..Default::default() }).unwrap();
    assert_eq!((a.session.as_deref(), a.files.as_slice(), a.facts.exit_code), (Some("s1"), &["console".to_string()][..], Some(1)));
    assert_eq!(instance(&ctx, StatsInstanceParams { instance: "pack".into() }).unwrap().crash_causes["bad-jvm-option"], 1);

    // The player stops the next one.
    let mut s = state("s2", GamePhase::Exited, t0 + 1000);
    (s.spawned_at, s.ended_at, s.exit_code, s.killed) = (Some(t0 + 1000), Some(t0 + 9000), Some(1), true);
    send(&ctx, t0 + 9000, Event::Game { state: s }).await;
    settled(&mut rx).await;
    let a = crate::crash::analyze(
        &ctx,
        &CrashAnalyzeParams { instance: Some("pack".into()), session: Some("s2".into()), ..Default::default() },
    )
    .unwrap();
    assert_eq!(a.diagnoses[0].rule_id, "killed-by-user");
}

#[test]
fn runs_of_a_dead_launcher_are_closed_once() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx);
    let i = ctx.instances.get("pack").unwrap();
    let t0 = now_ms() - 10_000_000;
    db::begin(&ctx, "old", &i, t0, Some(t0), t0).unwrap();
    db::beat(&ctx, "old", &db::Beat { at: t0 + 600_000, active_ms: 600_000, ..Default::default() }).unwrap();
    db::visit_begin(&ctx, "old", "server", "a.net", t0 + 1000).unwrap();
    db::begin(&ctx, "now", &i, now_ms(), None, now_ms()).unwrap();
    db::begin(&ctx, "mine", &i, t0, None, t0).unwrap();
    assert_eq!(db::repair(&ctx, &["mine".into()], now_ms()).unwrap(), 1);
    assert_eq!(db::repair(&ctx, &["mine".into()], now_ms()).unwrap(), 0);
    let r = db::get(&ctx, "old").unwrap().unwrap();
    assert_eq!((r.ended_at, r.repaired, r.active_secs), (Some(t0 + 600_000), true, 600));
    let i = ctx.instances.get("pack").unwrap();
    assert_eq!((i.play_time_secs, i.launches), (600, 1));
    assert!(db::get(&ctx, "now").unwrap().unwrap().ended_at.is_none());
}

fn insert(ctx: &App, n: usize, hash: &str, startup: i64) {
    let i = ctx.instances.get("pack").unwrap();
    let t = 1_700_000_000_000 + n as i64 * 86_400_000;
    let id = format!("r{n}");
    db::begin(ctx, &id, &i, t, Some(t), t).unwrap();
    db::beat(
        ctx,
        &id,
        &db::Beat { at: t + 600_000, active_ms: 600_000, ready_at: Some(t + startup), rss: (Some(1 << 30), None), ..Default::default() },
    )
    .unwrap();
    db::finish(ctx, &id, &db::End { at: t + 600_000, exit_code: Some(0), ..Default::default() }).unwrap();
    ctx.db.with(|c| Ok(c.execute("UPDATE insight_sessions SET content_hash = ?2 WHERE session = ?1", (&id, hash))?)).unwrap();
}

#[test]
fn trends_name_the_guilty_change() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx);
    for n in 0..8 {
        insert(&ctx, n, "h1", 20_000 + (n as i64 * 7919) % 900);
    }
    for n in 8..16 {
        insert(&ctx, n, "h2", 34_000 + (n as i64 * 7919) % 900);
    }
    let item = |n: &str, v: &str| ContentItem { path: format!("mods/{n}-{v}.jar"), name: n.into(), version: v.into(), mark: v.into() };
    let put = |h: &str, i: &[ContentItem]| {
        ctx.db.with(|c| Ok(c.execute("INSERT INTO insight_content VALUES(?1, ?2)", (h, serde_json::to_string(i).unwrap()))?)).unwrap()
    };
    put("h1", &[item("Sodium", "1"), item("Gone", "1")]);
    put("h2", &[item("Sodium", "2"), item("Heavy", "1")]);
    let t = trends(&ctx, StatsTrendsParams { instance: "pack".into(), limit: None }).unwrap().trends;
    let s = &t[0];
    assert_eq!((s.verdict, s.points.len()), (trends::Verdict::Worse, 16));
    let r = s.regression.as_ref().unwrap();
    assert_eq!(r.session, "r8");
    assert_eq!(
        (r.content.added.as_slice(), r.content.removed.as_slice(), r.content.updated.as_slice()),
        (&["Heavy 1".to_string()][..], &["Gone 1".to_string()][..], &["Sodium 1 → 2".to_string()][..])
    );
    assert_eq!(t[1].verdict, trends::Verdict::NotEnoughData);
    assert_eq!((t[2].verdict, t[2].regression.is_none()), (trends::Verdict::Stable, true));

    let side = |h: &str| crate::perf::compare::CompareSide { content_hash: Some(h.into()), session: None };
    let c = crate::perf::compare::compare(
        &ctx,
        &crate::perf::compare::PerfCompareParams { instance: "pack".into(), a: side("h1"), b: side("h2") },
    )
    .unwrap();
    assert_eq!(
        (c.sessions_a, c.rows[0].verdict, c.rows[1].verdict),
        (8, crate::perf::compare::CompareVerdict::ABetter, crate::perf::compare::CompareVerdict::NotEnoughData)
    );
}

#[test]
fn export_and_delete() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx);
    (0..3).for_each(|n| insert(&ctx, n, "h", 1000));
    ctx.db.with(|c| Ok(c.execute("UPDATE insight_sessions SET loader = '=cmd,\"x\"' WHERE session = 'r0'", [])?)).unwrap();
    let e = export(&ctx, StatsExportParams { format: ExportFormat::Csv, instance: None }).unwrap();
    let rows: Vec<&str> = e.data.trim_end().split("\r\n").collect();
    assert_eq!((rows.len(), e.count), (4, 3));
    assert!(rows[0].starts_with("session,instance,startedAt") && rows[1].contains("\"'=cmd,\"\"x\"\"\""), "{}", e.data);
    let e = export(&ctx, StatsExportParams::default()).unwrap();
    assert_eq!(serde_json::from_str::<Vec<SessionItem>>(&e.data).unwrap().len(), 3);

    assert!(delete(&ctx, StatsDeleteParams::default()).is_err());
    assert_eq!(delete(&ctx, StatsDeleteParams { session: Some("r1".into()), ..Default::default() }).unwrap().deleted, 1);
    assert_eq!(delete(&ctx, StatsDeleteParams { before: Some(1_700_000_000_001), ..Default::default() }).unwrap().deleted, 1);
    assert_eq!(delete(&ctx, StatsDeleteParams { all: true, ..Default::default() }).unwrap().deleted, 1);
    let page = sessions(&ctx, StatsSessionsParams::default()).unwrap();
    assert_eq!((page.total, page.items.len()), (0, 0));
}

#[test]
fn days_and_streaks() {
    let day = |d: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
    let s = streaks([1, 2, 3, 10, 11].into_iter().map(day), day(12));
    assert_eq!(s, Streaks { current: 2, longest: 3 });
    assert_eq!(streaks([1, 2].into_iter().map(day), day(12)).current, 0);
    // Two hours around midnight.
    let midnight = Local.from_local_datetime(&day(5).and_hms_opt(0, 0, 0).unwrap()).unwrap().timestamp_millis();
    let r = SessionRow { started_at: midnight - 1_800_000, ended_at: Some(midnight + 5_400_000), active_secs: 7200, ..Default::default() };
    let m = day_stats(&[r]);
    assert_eq!((m[&day(4)], m[&day(5)]), ((1800.0, 1), (5400.0, 0)));
}
