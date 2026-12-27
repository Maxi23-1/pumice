//! Turns the event stream of running games into sessions.
//!
//! [`Run`] is a plain state machine that only sees messages and a clock, which is what makes it
//! testable. The loop around it does the database work.

use crate::logs;
use crate::stats::db::{self, Beat, End};
use parking_lot::Mutex;
use pumice_base::events::{GamePhase, GameState, LogLevel, LogLine, QuickPlay};
use pumice_base::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

const BEAT: Duration = Duration::from_secs(60);
/// A longer silence means that the computer was asleep, and that is not play time.
const MAX_GAP: i64 = 90_000;
const TAIL_LINES: usize = 600;
/// Lines kept for the start-up report.
const STARTUP_LINES: usize = 30_000;

#[derive(Default, Clone, Copy)]
struct Gauge {
    peak: f64,
    sum: f64,
    n: u64,
}

impl Gauge {
    fn add(&mut self, v: f64) {
        self.peak = self.peak.max(v);
        self.sum += v;
        self.n += 1;
    }
    fn ints(&self) -> (Option<u64>, Option<u64>) {
        let (p, a) = self.get();
        (p.map(|v| v as u64), a.map(|v| v as u64))
    }
    fn get(&self) -> (Option<f64>, Option<f64>) {
        if self.n == 0 { (None, None) } else { (Some(self.peak), Some(self.sum / self.n as f64)) }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// `None` until the name shows up in the log or on disk.
    World(Option<String>),
    Server(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Move {
    Enter(Place, i64),
    /// Better name for the current world.
    Name(String),
    Leave(i64),
}

pub struct Run {
    pub instance: String,
    pub spawned_at: Option<i64>,
    pub ready_at: Option<i64>,
    last_tick: i64,
    active_ms: i64,
    rss: Gauge,
    heap: Gauge,
    heap_max: Option<u64>,
    cpu: Gauge,
    inside: Option<Place>,
    /// Folder asked for on the command line, used for the first world.
    quick_world: Option<String>,
    startup: Vec<Arc<Vec<LogLine>>>,
    startup_lines: usize,
    tail: VecDeque<Arc<Vec<LogLine>>>,
    tail_lines: usize,
}

impl Run {
    pub fn new(s: &GameState, now: i64) -> Self {
        let from = s.spawned_at.unwrap_or(now).min(now);
        Self {
            instance: s.instance.clone(),
            spawned_at: s.spawned_at,
            ready_at: None,
            // The process may have started a moment before the event was handled.
            last_tick: from.max(now - MAX_GAP),
            active_ms: 0,
            rss: Gauge::default(),
            heap: Gauge::default(),
            heap_max: None,
            cpu: Gauge::default(),
            inside: None,
            quick_world: match &s.target {
                Some(QuickPlay::World { folder }) => Some(folder.clone()),
                _ => None,
            },
            startup: vec![],
            startup_lines: 0,
            tail: VecDeque::new(),
            tail_lines: 0,
        }
    }

    pub fn tick(&mut self, now: i64) {
        let gap = now - self.last_tick;
        if gap > 0 {
            self.active_ms += gap.min(MAX_GAP);
            self.last_tick = now;
        }
    }

    pub fn metrics(&mut self, cpu: f32, rss: u64, heap: Option<u64>, heap_max: Option<u64>) {
        self.cpu.add(cpu as f64);
        self.rss.add(rss as f64);
        if let Some(h) = heap {
            self.heap.add(h as f64);
        }
        self.heap_max = self.heap_max.max(heap_max);
    }

    pub fn lines(&mut self, lines: &Arc<Vec<LogLine>>) -> Vec<Move> {
        if self.ready_at.is_none() && self.startup_lines < STARTUP_LINES {
            self.startup_lines += lines.len();
            self.startup.push(lines.clone());
        }
        self.tail_lines += lines.len();
        self.tail.push_back(lines.clone());
        while self.tail.len() > 1 && self.tail_lines - self.tail[0].len() >= TAIL_LINES {
            self.tail_lines -= self.tail[0].len();
            self.tail.pop_front();
        }
        let mut out = vec![];
        for l in lines.iter() {
            let msg = if l.msg.starts_with('[') { logs::parse_line(&l.msg).msg } else { l.msg.as_str() };
            self.place(msg, l.t, &mut out);
        }
        out
    }

    /// Follow the player through worlds and servers. The wording changed little since 1.7.
    fn place(&mut self, msg: &str, t: i64, out: &mut Vec<Move>) {
        // Nearly every line fails on its first letter.
        match msg.as_bytes().first() {
            Some(b'C') => {
                if let Some(r) = msg.strip_prefix("Connecting to ")
                    && let Some((host, port)) = r.rsplit_once(',')
                    && let Ok(port) = port.trim().parse::<u16>()
                {
                    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
                    let name = if port == 25565 { host } else { format!("{host}:{port}") };
                    self.enter(Place::Server(name), t, out);
                } else if msg.starts_with("Client disconnected with reason") && matches!(self.inside, Some(Place::Server(_))) {
                    self.leave(t, out);
                }
            }
            Some(b'S') => {
                if msg.starts_with("Starting integrated") {
                    // 1.13 and later print two such lines for one world.
                    if !matches!(self.inside, Some(Place::World(_))) {
                        let quick = self.quick_world.take();
                        self.enter(Place::World(quick), t, out);
                    }
                } else if msg.starts_with("Stopping singleplayer server")
                    || (msg == "Stopping server" && matches!(self.inside, Some(Place::World(_))))
                    || msg == "Stopping!"
                {
                    self.leave(t, out);
                } else if let Some(r) = msg.strip_prefix("Saving chunks for level '") {
                    let name = r.strip_prefix("ServerLevel[").and_then(|r| r.split_once(']')).or_else(|| r.split_once('\''));
                    if let Some((n, _)) = name {
                        self.rename(n, out);
                    }
                }
            }
            Some(b'D') if msg.starts_with("Disconnected from server") || msg.starts_with("Disconnecting from server") => self.leave(t, out),
            _ => {}
        }
    }

    fn enter(&mut self, p: Place, t: i64, out: &mut Vec<Move>) {
        self.leave(t, out);
        self.inside = Some(p.clone());
        out.push(Move::Enter(p, t));
    }

    fn leave(&mut self, t: i64, out: &mut Vec<Move>) {
        if self.inside.take().is_some() {
            out.push(Move::Leave(t));
        }
    }

    fn rename(&mut self, name: &str, out: &mut Vec<Move>) {
        if let Some(Place::World(n @ None)) = &mut self.inside
            && !name.is_empty()
        {
            *n = Some(name.to_string());
            out.push(Move::Name(name.to_string()));
        }
    }

    pub fn beat(&self) -> Beat {
        Beat {
            at: self.last_tick,
            active_ms: self.active_ms,
            ready_at: self.ready_at,
            rss: self.rss.ints(),
            heap: self.heap.ints(),
            heap_max: self.heap_max,
            cpu: self.cpu.get(),
        }
    }

    fn console(&self) -> String {
        let mut s = String::new();
        for l in self.tail.iter().flat_map(|b| b.iter()) {
            render(l, &mut s);
        }
        s
    }
}

/// Back to the vanilla log format, so that one parser reads everything. Lines without a source are
/// raw output of the process: stack traces and messages of the JVM.
pub fn render(l: &LogLine, s: &mut String) {
    let plain = l.src.is_none() || l.msg.starts_with('[') || l.msg.starts_with("\tat ") || l.msg.starts_with("Caused by: ");
    if !plain {
        let ms = l.t.rem_euclid(86_400_000);
        let level = match l.level {
            LogLevel::Trace => "TRACE",
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Fatal => "FATAL",
        };
        let src = l.src.as_deref().unwrap_or("main").replace([']', '\n'], "");
        s.push_str(&format!("[{:02}:{:02}:{:02}.{:03}] [{src}/{level}]: ", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000));
    }
    s.push_str(&l.msg);
    s.push('\n');
}

/// Runs followed by this process.
#[derive(Default)]
pub struct Live {
    runs: Mutex<HashMap<String, (Run, Option<i64>)>>,
    repaired_at: Mutex<i64>,
}

impl Live {
    pub fn sessions(&self) -> Vec<String> {
        self.runs.lock().keys().cloned().collect()
    }
    pub fn is_running(&self, instance: &str) -> bool {
        self.runs.lock().values().any(|(r, _)| r.instance == instance)
    }
    /// How long the instance has been in the menu or a world.
    pub fn ready_since(&self, instance: &str) -> Option<i64> {
        self.runs.lock().values().find(|(r, _)| r.instance == instance)?.0.ready_at
    }
}

/// Close abandoned runs. Called before reading statistics, at most once a minute.
pub fn repair_lazily(ctx: &App) -> Result<()> {
    let live = ctx.ext::<Live>();
    let now = now_ms();
    {
        let mut at = live.repaired_at.lock();
        if now - *at < 60_000 {
            return Ok(());
        }
        *at = now;
    }
    db::repair(ctx, &live.sessions(), now)?;
    Ok(())
}

/// Outcome of a run, for whoever waits for it.
#[derive(Debug, Clone)]
pub struct Ended {
    pub session: String,
    pub instance: String,
    pub crashed: bool,
    pub killed: bool,
    pub ready_at: Option<i64>,
    pub ended_at: i64,
}

/// Follow the bus until the app goes away. Holds no reference that would keep the app alive.
pub fn start(ctx: &Ctx) {
    let mut rx = ctx.events.subscribe();
    let weak = Arc::downgrade(ctx);
    tokio::spawn(async move {
        let mut beat = tokio::time::interval(BEAT);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut busy = false;
        loop {
            let event = tokio::select! {
                e = rx.recv() => match e {
                    Ok(e) => Some(e),
                    // Lost log lines are not worth stopping for.
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                },
                _ = beat.tick(), if busy => None,
            };
            // Only game events are ours; skip the rest without touching the app.
            if let Some(e) = &event
                && !matches!(e, Event::Game { .. } | Event::GameLog { .. } | Event::GameMetrics { .. })
            {
                continue;
            }
            let Some(ctx) = weak.upgrade() else { return };
            if let Err(e) = handle(&ctx, event, now_ms()).await {
                tracing::warn!("session tracking: {e}");
            }
            busy = !ctx.ext::<Live>().runs.lock().is_empty();
        }
    });
}

/// Process one event, or a heartbeat when `event` is `None`.
pub async fn handle(ctx: &Ctx, event: Option<Event>, now: i64) -> Result<Option<Ended>> {
    let live = ctx.ext::<Live>();
    match event {
        None => {
            let beats: Vec<(String, Beat)> = {
                let mut runs = live.runs.lock();
                runs.iter_mut()
                    .map(|(s, (r, _))| {
                        r.tick(now);
                        (s.clone(), r.beat())
                    })
                    .collect()
            };
            let c = ctx.clone();
            fsx::blocking(move || beats.iter().try_for_each(|(s, b)| db::beat(&c, s, b))).await?;
        }
        Some(Event::GameMetrics { session, cpu, rss, heap_used, heap_max, .. }) => {
            if let Some((r, _)) = live.runs.lock().get_mut(&session) {
                r.metrics(cpu, rss, heap_used, heap_max);
            }
        }
        Some(Event::GameLog { session, lines, .. }) => {
            let moves = match live.runs.lock().get_mut(&session) {
                Some((r, _)) => r.lines(&lines),
                None => return Ok(None),
            };
            if !moves.is_empty() {
                let (c, l) = (ctx.clone(), live.clone());
                fsx::blocking(move || apply(&c, &l, &session, moves)).await?;
            }
        }
        Some(Event::Game { state }) => return game(ctx, &live, state, now).await,
        Some(_) => {}
    }
    Ok(None)
}

fn apply(ctx: &App, live: &Live, session: &str, moves: Vec<Move>) -> Result<()> {
    for m in moves {
        let (instance, visit) = match live.runs.lock().get(session) {
            Some((r, v)) => (r.instance.clone(), *v),
            None => return Ok(()),
        };
        let next = match m {
            Move::Enter(p, t) => {
                let (kind, name) = match p {
                    Place::World(n) => ("world", n.unwrap_or_default()),
                    Place::Server(n) => ("server", n),
                };
                Some(db::visit_begin(ctx, session, kind, &name, t)?)
            }
            Move::Name(n) => {
                // Only the display name is known here; the folder is looked up on leaving.
                if let Some(id) = visit {
                    ctx.db.with(|c| Ok(c.execute("UPDATE insight_visits SET name = ?2 WHERE id = ?1", (id, n))?))?;
                }
                visit
            }
            Move::Leave(t) => {
                if let Some(id) = visit {
                    db::visit_end(ctx, id, world_folder(ctx, &instance, id)?.as_deref(), t)?;
                }
                None
            }
        };
        if let Some((_, v)) = live.runs.lock().get_mut(session) {
            *v = next;
        }
    }
    Ok(())
}

/// The folder of the world being left: the one whose `level.dat` was written last, provided that
/// this happened during the visit. Works in every version, unlike the log.
fn world_folder(ctx: &App, instance: &str, visit: i64) -> Result<Option<String>> {
    let (kind, started): (String, i64) = ctx
        .db
        .with(|c| Ok(c.query_row("SELECT kind, started_at FROM insight_visits WHERE id = ?1", [visit], |r| Ok((r.get(0)?, r.get(1)?)))?))?;
    if kind != "world" {
        return Ok(None);
    }
    let saves = ctx.paths.game_dir(instance).join("saves");
    let mut best: Option<(i64, String)> = None;
    for e in std::fs::read_dir(saves).into_iter().flatten().flatten() {
        if let Some(t) = fsx::mtime_ms(&e.path().join("level.dat"))
            && t >= started - 5_000
            && best.as_ref().is_none_or(|(b, _)| t > *b)
        {
            best = Some((t, e.file_name().to_string_lossy().into_owned()));
        }
    }
    Ok(best.map(|(_, n)| n))
}

async fn game(ctx: &Ctx, live: &Arc<Live>, s: GameState, now: i64) -> Result<Option<Ended>> {
    let over = matches!(s.phase, GamePhase::Exited | GamePhase::Crashed);
    let known = live.runs.lock().contains_key(&s.session);
    if !known {
        // A run that never got a process is a failed install, not a session.
        if s.spawned_at.is_none() && !matches!(s.phase, GamePhase::Starting | GamePhase::Running) {
            return Ok(None);
        }
        let (c, s2) = (ctx.clone(), s.clone());
        fsx::blocking(move || {
            repair_lazily(&c)?;
            let inst = c.instances.get(&s2.instance)?;
            db::begin(&c, &s2.session, &inst, s2.started_at, s2.spawned_at, now)
        })
        .await?;
        live.runs.lock().insert(s.session.clone(), (Run::new(&s, now), None));
    }
    let mut startup = None;
    let beat = {
        let mut runs = live.runs.lock();
        let Some((r, _)) = runs.get_mut(&s.session) else { return Ok(None) };
        r.spawned_at = r.spawned_at.or(s.spawned_at);
        r.tick(if over { s.ended_at.unwrap_or(now) } else { now });
        if r.ready_at.is_none() && (s.phase == GamePhase::Running || s.ready_at.is_some()) {
            r.ready_at = s.ready_at.or(Some(now));
            startup = Some((std::mem::take(&mut r.startup), r.spawned_at.unwrap_or(s.started_at), r.ready_at.unwrap_or(now)));
        }
        r.beat()
    };
    let (c, id) = (ctx.clone(), s.session.clone());
    fsx::blocking(move || db::beat(&c, &id, &beat)).await?;
    if let Some((lines, from, to)) = startup {
        let (c, id, inst) = (ctx.clone(), s.session.clone(), s.instance.clone());
        tokio::task::spawn_blocking(move || {
            if let Err(e) = crate::perf::startup::record(&c, &inst, &id, &lines, from, to) {
                tracing::debug!("start-up report: {e}");
            }
        });
    }
    if !over {
        return Ok(None);
    }

    let at = s.ended_at.unwrap_or(now);
    let mut moves = vec![];
    if let Some((r, _)) = live.runs.lock().get_mut(&s.session) {
        r.leave(at, &mut moves);
    }
    let crashed = s.phase == GamePhase::Crashed;
    let (c, l, s2) = (ctx.clone(), live.clone(), s.clone());
    let done = fsx::blocking(move || {
        apply(&c, &l, &s2.session, moves)?;
        let end = End { at, exit_code: s2.exit_code, crashed, killed: s2.killed, crash_report: s2.crash_report.clone(), repaired: false };
        db::finish(&c, &s2.session, &end)
    })
    .await;
    let run = live.runs.lock().remove(&s.session);
    done?;
    let Some((run, _)) = run else { return Ok(None) };
    let ended =
        Ended { session: s.session.clone(), instance: s.instance.clone(), crashed, killed: s.killed, ready_at: run.ready_at, ended_at: at };

    let failed = crashed || s.exit_code.is_some_and(|c| c != 0) && !s.killed;
    let console = failed.then(|| run.console());
    let (c, e2) = (ctx.clone(), ended.clone());
    // Reports take a moment to read, and the next game must not wait for them.
    tokio::spawn(async move {
        let (c2, e3) = (c.clone(), e2.clone());
        if let Err(e) = fsx::blocking(move || after_run(&c2, &e3, console)).await {
            tracing::warn!("after-run reports: {e}");
        }
        c.events.emit(Event::Custom { topic: "insight.session".into(), payload: json!({"session": e2.session, "instance": e2.instance}) });
        if let Err(e) = crate::bisect::on_session(&c, &e2).await {
            tracing::warn!("bisect: {e}");
        }
    });
    Ok(Some(ended))
}

const KEEP_CONSOLES: usize = 5;

/// Diagnose, and read the recordings the JVM left.
pub fn after_run(ctx: &App, e: &Ended, console: Option<String>) -> Result<()> {
    if let Some(text) = console {
        let file = crate::crash::console_file(ctx, &e.instance, &e.session);
        fsx::write_atomic(&file, text.as_bytes())?;
        if let Some(dir) = file.parent() {
            let mut old: Vec<_> = std::fs::read_dir(dir)?.flatten().map(|f| (fsx::mtime_ms(&f.path()).unwrap_or(0), f.path())).collect();
            old.sort();
            // Small files made by the launcher itself, so they do not go through the trash.
            for (_, p) in old.iter().take(old.len().saturating_sub(KEEP_CONSOLES)) {
                let _ = std::fs::remove_file(p);
            }
        }
        let p =
            crate::crash::CrashAnalyzeParams { instance: Some(e.instance.clone()), session: Some(e.session.clone()), ..Default::default() };
        let a = crate::crash::analyze(ctx, &p)?;
        if let Some(d) = a.diagnoses.first().filter(|d| d.confidence >= 0.4) {
            ctx.db.with(|c| Ok(c.execute("UPDATE insight_sessions SET rule_id = ?2 WHERE session = ?1", (&e.session, &d.rule_id))?))?;
            // Only clear cases with one or two culprits are worth a warning the next time.
            let files: Option<Vec<String>> = d.suspects.iter().map(|s| s.file.clone()).collect();
            if d.confidence >= 0.8
                && e.crashed
                && let Some(files) = files.filter(|f| (1..=2).contains(&f.len()))
            {
                crate::learned::blame(ctx, &e.instance, &files, false)?;
            }
        }
    }
    crate::perf::record(ctx, &e.instance, &e.session)
}
