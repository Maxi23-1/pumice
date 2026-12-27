//! State of servers in memory: what they do, who plays, and the last lines of their logs.

use crate::diagnose::Detector;
use crate::logline::{self, Signal};
use crate::model::{Failure, HostStatus, OnlinePlayer, ServerPhase, Startup, TickRate};
use crate::restart::CrashHistory;
use crate::{ports, store};
use parking_lot::Mutex;
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;
use tokio::process::ChildStdin;
use tokio::sync::{Notify, watch};

const KEEP_LINES: usize = 4000;
const KEEP_STARTUPS: usize = 30;
const BATCH: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct HostLogLine {
    /// Counts up from 1 for each server while the launcher runs.
    pub n: u64,
    pub t: i64,
    pub level: LogLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    pub msg: String,
}

/// Payload of the event topic `serverLog:<id>`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct HostLogBatch {
    pub server: String,
    pub lines: Vec<HostLogLine>,
}

/// Payload of the event topic `server:<id>`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostEvent {
    State { status: Box<HostStatus> },
    Ready { seconds: f32 },
    PlayerJoined { name: String, online: usize },
    PlayerLeft { name: String, online: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Remote {
    pub port: u16,
    pub password: String,
}

#[derive(Default)]
pub(crate) struct State {
    pub phase: ServerPhase,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    /// Of the last run.
    pub exit_code: Option<i32>,
    pub ready_at: Option<i64>,
    pub startup_ms: Option<u32>,
    pub players: Vec<OnlinePlayer>,
    pub uuids: HashMap<String, String>,
    pub max_players: Option<u32>,
    pub ticks: Option<TickRate>,
    /// The server tells its tick rate itself; otherwise it is worked out from the tick time.
    pub tells_tps: bool,
    pub failure: Option<Failure>,
    pub restart_at: Option<i64>,
    pub reattached: bool,
    pub port: u16,
    pub remote: Option<Remote>,
    /// The user asked for the end, so it is not a crash.
    pub stop_asked: bool,
    /// The server said that it is stopping, whoever asked for it.
    pub stopping_seen: bool,
    pub history: CrashHistory,
    pub detector: Detector,
    /// Somebody joined since the last backup.
    pub played: bool,
    /// Settings changed while running. The server writes its own copy, so they are put back after.
    pub pending: BTreeMap<String, Option<String>>,
    /// Changes with every start and stop, so that an old timer does not start a server again.
    pub run: u64,
    /// Until when answers to our own questions are kept out of the log.
    pub measuring_until: i64,
    pub last_level: Option<LogLevel>,
}

#[derive(Default)]
struct Ring {
    lines: VecDeque<HostLogLine>,
    last: u64,
    /// Already sent as an event.
    sent: u64,
}

pub struct Live {
    pub id: String,
    pub(crate) state: Mutex<State>,
    log: Mutex<Ring>,
    pub(crate) input: tokio::sync::Mutex<Option<ChildStdin>>,
    phase: watch::Sender<ServerPhase>,
    saves: watch::Sender<u64>,
    more_log: Notify,
    pub(crate) kill: Notify,
    usage: Mutex<Option<sysinfo::System>>,
}

#[derive(Default)]
pub struct Supervisor {
    all: Mutex<HashMap<String, Arc<Live>>>,
    /// One at a time looks for servers of an earlier session.
    pub(crate) attaching: tokio::sync::Mutex<()>,
}

pub fn of(ctx: &App, id: &str) -> Arc<Live> {
    let sup = ctx.ext::<Supervisor>();
    let mut all = sup.all.lock();
    all.entry(id.to_string())
        .or_insert_with(|| {
            Arc::new(Live {
                id: id.to_string(),
                state: Mutex::default(),
                log: Mutex::default(),
                input: tokio::sync::Mutex::new(None),
                phase: watch::channel(ServerPhase::Stopped).0,
                saves: watch::channel(0).0,
                more_log: Notify::new(),
                kill: Notify::new(),
                usage: Mutex::new(None),
            })
        })
        .clone()
}

pub fn all(ctx: &App) -> Vec<Arc<Live>> {
    ctx.ext::<Supervisor>().all.lock().values().cloned().collect()
}

pub fn forget(ctx: &App, id: &str) {
    ctx.ext::<Supervisor>().all.lock().remove(id);
}

impl Live {
    pub fn phase(&self) -> ServerPhase {
        self.state.lock().phase
    }

    pub fn is_active(&self) -> bool {
        self.phase().is_active()
    }

    /// Change the state and tell everyone.
    pub(crate) fn set<T>(&self, ctx: &App, f: impl FnOnce(&mut State) -> T) -> T {
        let (out, phase) = {
            let mut s = self.state.lock();
            let out = f(&mut s);
            (out, s.phase)
        };
        self.phase.send_replace(phase);
        self.announce(ctx);
        out
    }

    pub(crate) fn announce(&self, ctx: &App) {
        self.emit(ctx, &HostEvent::State { status: Box::new(self.status()) });
        ctx.events.emit(Event::HostingChanged { server: self.id.clone() });
    }

    fn emit(&self, ctx: &App, e: &HostEvent) {
        if let Ok(payload) = serde_json::to_value(e) {
            ctx.events.emit(Event::Custom { topic: format!("server:{}", self.id), payload });
        }
    }

    /// Wait until the phase satisfies a condition. `None` after `limit`.
    pub(crate) async fn wait(&self, limit: Duration, ok: impl FnMut(&ServerPhase) -> bool) -> Option<ServerPhase> {
        let mut rx = self.phase.subscribe();
        tokio::time::timeout(limit, rx.wait_for(ok)).await.ok()?.ok().map(|p| *p)
    }

    pub(crate) fn saves(&self) -> watch::Receiver<u64> {
        self.saves.subscribe()
    }

    /// Everything known without asking the server or the system.
    pub fn status(&self) -> HostStatus {
        let s = self.state.lock();
        let lan = s.phase.is_active().then(ports::lan_ip).flatten();
        HostStatus {
            server: self.id.clone(),
            phase: s.phase,
            pid: s.pid,
            started_at: s.started_at,
            ready_at: s.ready_at,
            startup_ms: s.startup_ms,
            uptime_ms: s.started_at.filter(|_| s.phase.is_active()).map(|t| now_ms() - t),
            players: s.players.clone(),
            max_players: s.max_players,
            ticks: s.ticks,
            cpu: None,
            memory: None,
            lan_address: lan.map(|ip| ports::address(&ip.to_string(), s.port)),
            public_address: None,
            failure: s.failure.clone(),
            restart_at: s.restart_at,
            reattached: s.reattached,
        }
    }

    /// Processor and memory use. The first call has no processor value: it compares two moments.
    pub fn usage(&self) -> (Option<f32>, Option<u64>) {
        let Some(pid) = self.state.lock().pid.map(sysinfo::Pid::from_u32) else { return (None, None) };
        let mut guard = self.usage.lock();
        if guard.is_none() {
            *guard = sysinfo::System::new().ok();
        }
        let Some(sys) = guard.as_mut() else { return (None, None) };
        let first = sys.process(pid).is_none();
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            true,
            sysinfo::ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        match sys.process(pid) {
            Some(p) => ((!first).then(|| p.cpu_usage()), Some(p.memory())),
            None => (None, None),
        }
    }

    // ------------------------------------------------------------ log

    /// A line from the server itself.
    pub(crate) fn on_line(&self, ctx: &Ctx, raw: &str) {
        let line = logline::plain(raw);
        // Paper redraws its prompt.
        let line = line.trim_start_matches(['>', '\r']).trim_end();
        if line.trim().is_empty() {
            return;
        }
        let now = now_ms();
        let (parsed, hide) = {
            let mut s = self.state.lock();
            let p = logline::parse(line, s.last_level.unwrap_or(LogLevel::Info));
            s.last_level = Some(p.level);
            s.detector.feed(&p.msg);
            let hide = now < s.measuring_until && logline::is_measurement(&p.msg);
            (p, hide)
        };
        if let Some(signal) = logline::signal(&parsed) {
            self.on_signal(ctx, signal, now);
        }
        if !hide {
            self.log(parsed.level, parsed.src, parsed.msg, now);
        }
    }

    pub(crate) fn log(&self, level: LogLevel, src: Option<String>, msg: String, t: i64) {
        {
            let mut r = self.log.lock();
            r.last += 1;
            let n = r.last;
            r.lines.push_back(HostLogLine { n, t, level, src, msg });
            if r.lines.len() > KEEP_LINES {
                r.lines.pop_front();
            }
        }
        self.more_log.notify_one();
    }

    pub fn lines(&self, after: u64, limit: usize) -> (Vec<HostLogLine>, u64) {
        let r = self.log.lock();
        let skip = r.lines.partition_point(|l| l.n <= after);
        let skip = skip.max(r.lines.len().saturating_sub(limit));
        (r.lines.range(skip..).cloned().collect(), r.last)
    }

    /// Send new lines in batches: a starting server prints thousands within a second.
    pub(crate) async fn pump_log(self: Arc<Self>, ctx: Ctx) {
        loop {
            self.more_log.notified().await;
            tokio::time::sleep(BATCH).await;
            self.flush_log(&ctx);
        }
    }

    pub(crate) fn flush_log(&self, ctx: &App) {
        let lines: Vec<HostLogLine> = {
            let mut r = self.log.lock();
            let skip = r.lines.partition_point(|l| l.n <= r.sent);
            r.sent = r.last;
            r.lines.range(skip..).cloned().collect()
        };
        if lines.is_empty() {
            return;
        }
        if let Ok(payload) = serde_json::to_value(HostLogBatch { server: self.id.clone(), lines }) {
            ctx.events.emit(Event::Custom { topic: format!("serverLog:{}", self.id), payload });
        }
    }

    fn on_signal(&self, ctx: &Ctx, signal: Signal, now: i64) {
        match signal {
            Signal::Ready { seconds } => {
                let first = {
                    let mut s = self.state.lock();
                    let first = s.phase == ServerPhase::Starting && s.ready_at.is_none();
                    if first {
                        s.ready_at = Some(now);
                        s.startup_ms = s.started_at.map(|t| (now - t).clamp(0, i64::from(u32::MAX)) as u32);
                        // What went wrong before was not serious enough to stop it.
                        s.detector = Detector::default();
                    }
                    first.then_some(s.startup_ms).flatten()
                };
                if let Some(ms) = first {
                    self.set(ctx, |s| s.phase = ServerPhase::Running);
                    self.emit(ctx, &HostEvent::Ready { seconds });
                    let (ctx, id) = (ctx.clone(), self.id.clone());
                    tokio::task::spawn_blocking(move || {
                        let r = store::update(&ctx, &id, |s| {
                            s.startups.push(Startup { at: now, ms });
                            let extra = s.startups.len().saturating_sub(KEEP_STARTUPS);
                            s.startups.drain(..extra);
                        });
                        if let Err(e) = r {
                            tracing::warn!("the start-up time was not saved: {e}");
                        }
                    });
                }
            }
            Signal::Uuid { name, uuid } => {
                let mut s = self.state.lock();
                if let Some(p) = s.players.iter_mut().find(|p| p.name == name) {
                    p.uuid = Some(uuid.clone());
                }
                s.uuids.insert(name, uuid);
            }
            Signal::Joined(name) => {
                let online = {
                    let mut s = self.state.lock();
                    if s.players.iter().any(|p| p.name == name) {
                        return;
                    }
                    let uuid = s.uuids.get(&name).cloned();
                    s.players.push(OnlinePlayer { name: name.clone(), uuid, since: now });
                    s.played = true;
                    s.players.len()
                };
                self.emit(ctx, &HostEvent::PlayerJoined { name, online });
                self.announce(ctx);
            }
            Signal::Left(name) => {
                let online = {
                    let mut s = self.state.lock();
                    let before = s.players.len();
                    s.players.retain(|p| p.name != name);
                    if s.players.len() == before {
                        return;
                    }
                    s.players.len()
                };
                self.emit(ctx, &HostEvent::PlayerLeft { name, online });
                self.announce(ctx);
            }
            Signal::Saved => self.saves.send_modify(|n| *n += 1),
            Signal::Tps(_) | Signal::Mspt(_) => self.measured(signal),
            Signal::Stopping => self.state.lock().stopping_seen = true,
        }
    }

    pub(crate) fn measured(&self, signal: Signal) {
        let mut s = self.state.lock();
        s.tells_tps |= matches!(signal, Signal::Tps(_));
        let tells = s.tells_tps;
        let t = s.ticks.get_or_insert_default();
        t.at = now_ms();
        match signal {
            Signal::Tps(v) => t.tps = Some(v),
            Signal::Mspt(v) => {
                t.mspt = Some(v);
                // A tick that is done early waits, so there are never more than 20.
                if !tells {
                    t.tps = Some((1000.0 / v.max(0.1)).min(20.0));
                }
            }
            _ => {}
        }
    }
}
