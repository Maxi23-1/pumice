//! Start, watch and stop servers.

use crate::live::{self, Live, Remote, State};
use crate::model::{FailureCode, HostStatus, Server, ServerPhase};
use crate::properties::{self, Properties};
use crate::restart::Decision;
use crate::{backup, crash, diagnose, eula, flags, job, ports, rcon, store, tunnels};
use pumice_base::events::LogLevel;
use pumice_base::instance::JavaChoice;
use pumice_base::prelude::*;
use pumice_game::java;
use pumice_game::tuning::hardware::Hardware;
use pumice_worlds::worlds::World;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

/// Large worlds on slow disks take their time to save.
const STOP_LIMIT: Duration = Duration::from_secs(90);
const MAX_COMMAND: usize = 8192;
/// Tick times are asked for at most this often.
const MEASURE_EVERY_MS: i64 = 5000;

/// Next to the server while it runs, to find it again after the launcher was closed.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunFile {
    pid: u32,
    /// Seconds since the epoch; on Linux, ticks since the computer started. Process ids are used
    /// again; together they are unique.
    started: u64,
    started_at: i64,
    port: u16,
    remote: Option<Remote>,
}

const RUN_FILE: &str = "run.json";

/// What to execute. Tests put a program of their own in the place of Java.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    pub path: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct Stand(pub parking_lot::Mutex<Option<Program>>);

#[cfg(target_os = "linux")]
fn process_start(pid: u32) -> Option<u64> {
    pumice_base::child::started(pid)
}

#[cfg(not(target_os = "linux"))]
fn process_start(pid: u32) -> Option<u64> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut s = sysinfo::System::new().ok()?;
    s.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&[pid]), true, sysinfo::ProcessRefreshKind::nothing());
    s.process(pid).map(|p| p.start_time())
}

pub fn not_running() -> Error {
    Error::conflict("The server is not running").key("error.hosting.notRunning").hint("Start it first.")
}

/// Refuse changes to files that a running server holds or would write over.
pub async fn ensure_stopped(ctx: &Ctx, s: &Server) -> Result<()> {
    attach(ctx, s).await;
    if live::of(ctx, &s.id).is_active() {
        return Err(Error::conflict("The server is running").key("error.hosting.running").hint("Stop it and try again."));
    }
    Ok(())
}

/// Kinds of the tasks that read or write the files of a server.
const FILES: &str = "hosting.files.";

pub fn ensure_free(ctx: &App, s: &Server) -> Result<()> {
    if ctx.tasks.busy(FILES, &s.id) {
        return Err(Error::conflict("Pumice is still working on the files of this server").hint("Wait until that is done."));
    }
    Ok(())
}

// ---------------------------------------------------------------- start

pub async fn start(ctx: &Ctx, id: &str) -> Result<TaskInfo> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    ensure_free(ctx, &s)?;
    let live = live::of(ctx, &s.id);
    claim(ctx, &live, &s, true)?;
    let spec = TaskSpec::new("hosting.start", text!("hosting.task.start", "Starting {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { run_start(&ctx, &live, &t).await }))
}

/// Reserve the start, so that two clicks do not start two servers.
fn claim(ctx: &App, live: &Live, s: &Server, by_user: bool) -> Result<()> {
    live.set(ctx, |st| {
        if st.phase.is_active() {
            return Err(Error::conflict(format!("{} is already running", s.name)).key("error.hosting.alreadyRunning"));
        }
        let mut history = std::mem::take(&mut st.history);
        if by_user {
            history.clear();
        }
        *st = State { phase: ServerPhase::Starting, history, run: st.run + 1, played: st.played, port: s.port, ..State::default() };
        Ok(())
    })
}

/// Start, and when mods that nobody tried on a server get in the way, take them out one by one.
async fn run_start(ctx: &Ctx, live: &Arc<Live>, task: &TaskCtx) -> Result<HostStatus> {
    for _ in 0..crash::MAX_TRIES {
        let e = match start_once(ctx, live, task).await {
            Ok(st) => {
                if store::get(ctx, &live.id).is_ok_and(|s| s.proving) {
                    store::update(ctx, &live.id, |s| s.proving = false)?;
                }
                return Ok(st);
            }
            Err(e) => e,
        };
        if e.is_cancelled()
            || !crash::mend(ctx, live, task).await.unwrap_or_else(|e| {
                tracing::warn!("the failed start could not be looked at: {e}");
                false
            })
        {
            return Err(e);
        }
        claim(ctx, live, &store::get(ctx, &live.id)?, true)?;
    }
    start_once(ctx, live, task).await
}

async fn start_once(ctx: &Ctx, live: &Arc<Live>, task: &TaskCtx) -> Result<HostStatus> {
    if let Err(e) = launch(ctx, live, task).await {
        live.set(ctx, |s| {
            s.phase = if s.failure.is_some() { ServerPhase::Crashed } else { ServerPhase::Stopped };
        });
        return Err(e);
    }
    task.stage(text!("hosting.stage.starting", "Waiting for the world to load"));
    let ended = tokio::select! {
        p = live.wait(Duration::from_secs(24 * 3600), |p| *p != ServerPhase::Starting) => p,
        _ = task.cancelled() => {
            stop_and_wait(ctx, live, Duration::from_secs(20)).await?;
            return Err(Error::cancelled());
        }
    };
    match ended {
        Some(ServerPhase::Running) => Ok(live.status()),
        _ => {
            // The exit is worked out a moment after the phase changes.
            let failure = live.state.lock().failure.clone();
            Err(failure.map_or_else(|| Error::external("The server stopped before it was ready"), |f| diagnose::as_error(&f)))
        }
    }
}

fn refuse(live: &Live, s: &Server, code: FailureCode) -> Error {
    let f = diagnose::early(code, s);
    let e = diagnose::as_error(&f);
    live.state.lock().failure = Some(f);
    match code {
        FailureCode::Eula => Error { code: ErrorCode::PermissionDenied, ..e },
        _ => Error { code: ErrorCode::Conflict, ..e },
    }
}

/// The world folder the server opens.
pub fn world_of(dir: &Path, p: &Properties) -> Option<World> {
    let folder = p.get("level-name").filter(|n| !n.trim().is_empty()).unwrap_or("world").to_string();
    let dir = fsx::safe_join(dir, &folder).ok()?;
    Some(World { instance: String::new(), folder, dir })
}

/// The last backup, an update or a restore may still be busy when a server starts again by itself or
/// after a stop. Every way to start goes through here.
async fn wait_until_free(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<()> {
    while ctx.tasks.busy(FILES, id) {
        task.stage(text!("hosting.stage.files", "Waiting until the files of the server are free"));
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            _ = task.cancelled() => return Err(Error::cancelled()),
        }
    }
    Ok(())
}

async fn launch(ctx: &Ctx, live: &Arc<Live>, task: &TaskCtx) -> Result<()> {
    wait_until_free(ctx, &live.id, task).await?;
    task.stage(text!("hosting.stage.checking", "Checking the server"));
    let mut s = store::get(ctx, &live.id)?;
    if s.launch_args.is_empty() {
        return Err(Error::conflict("The files of this server are not installed").hint("Repair the server first."));
    }
    let dir = store::dir(ctx, &s.id);
    if !eula::accepted(&dir) {
        return Err(refuse(live, &s, FailureCode::Eula));
    }

    let file = dir.join("server.properties");
    let mut props = Properties::load(&file)?;
    // Somebody may have edited the file by hand. What it says counts.
    match props.get("server-port").and_then(|p| p.trim().parse::<u16>().ok()).filter(|p| *p > 0) {
        Some(p) if p != s.port => s = store::update(ctx, &s.id, |s| s.port = p)?,
        _ => props.set("server-port", &s.port.to_string()),
    }
    let remote = remote_console(&mut props, s.keep_running, s.port)?;
    if props.get("motd").is_none() {
        props.set("motd", &s.name);
    }
    let port = s.port;
    if !fsx::blocking(move || Ok(ports::is_free(port))).await? {
        return Err(refuse(live, &s, FailureCode::PortInUse));
    }
    if world_of(&dir, &props).is_some_and(|w| w.is_open()) {
        return Err(refuse(live, &s, FailureCode::WorldInUse));
    }
    props.save(&file)?;

    let program = program(ctx, &s, task).await?;
    task.check()?;
    let mut cmd = Command::new(&program.path);
    cmd.args(&program.args).envs(program.env).current_dir(&dir);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Options meant for the player's own Java programs do not belong here.
    cmd.env_remove("JAVA_TOOL_OPTIONS").env_remove("_JAVA_OPTIONS");
    job::prepare(&mut cmd);
    if !s.keep_running {
        job::die_with_parent(&mut cmd);
        cmd.kill_on_drop(true);
    }
    let started_at = now_ms();
    let mut child = cmd.spawn().with_ctx(|| format!("Starting {}", program.path.display()))?;
    let guard = if s.keep_running { Default::default() } else { job::contain(&child) };
    let pid = child.id();
    if let Some(pid) = pid {
        let run = RunFile { pid, started: process_start(pid).unwrap_or(0), started_at, port: s.port, remote: remote.clone() };
        fsx::write_json(&dir.join(RUN_FILE), &run)?;
    }
    *live.input.lock().await = child.stdin.take();
    let readers = [child.stdout.take().map(|o| read(ctx, live, o)), child.stderr.take().map(|o| read(ctx, live, o))];
    let max_players = props.get("max-players").and_then(|v| v.trim().parse().ok()).or(Some(20));
    live.set(ctx, |st| {
        st.pid = pid;
        st.started_at = Some(started_at);
        st.port = s.port;
        st.max_players = max_players;
        st.remote = remote;
    });
    store::update(ctx, &s.id, |s| s.last_started = Some(started_at))?;
    tokio::spawn(watch(ctx.clone(), live.clone(), child, guard, readers));
    Ok(())
}

/// A server that outlives the launcher needs another way in than its standard input.
fn remote_console(props: &mut Properties, wanted: bool, port: u16) -> Result<Option<Remote>> {
    const OURS: &str = "pumice-";
    let ours = props.get("rcon.password").is_some_and(|p| p.starts_with(OURS));
    if !wanted {
        if ours {
            props.set("enable-rcon", "false");
            props.set("rcon.password", "");
        }
        return Ok(None);
    }
    let own = props.get("rcon.password").filter(|p| !p.is_empty()).map(str::to_string);
    let password = own.unwrap_or_else(|| format!("{OURS}{}", uuid::Uuid::new_v4().simple()));
    let current = props.get("rcon.port").and_then(|p| p.parse::<u16>().ok()).filter(|p| *p != port && ports::is_free(*p));
    let port = match current {
        Some(p) => p,
        None => ports::pick(&[port], ports::is_free)?,
    };
    props.set("enable-rcon", "true");
    props.set("rcon.port", &port.to_string());
    props.set("rcon.password", &password);
    Ok(Some(Remote { port, password }))
}

async fn program(ctx: &Ctx, s: &Server, task: &TaskCtx) -> Result<Program> {
    if cfg!(test) {
        let stand = ctx.ext::<Stand>().0.lock().clone();
        if let Some(p) = stand {
            return Ok(p);
        }
    }
    let path = match &s.java {
        JavaChoice::Path { path } => {
            let (ctx, path) = (ctx.clone(), path.clone());
            fsx::blocking(move || java::probe::probe_cached(&ctx, &path)).await.ctx("Using the Java you picked")?.path
        }
        JavaChoice::Auto => java::ensure(ctx, s.java_major.max(8), task).await?.path,
    };
    let plan = flags::plan(s, &Hardware::read(false));
    Ok(Program { path, args: [plan.args, s.launch_args.clone()].concat(), env: vec![] })
}

fn read(ctx: &Ctx, live: &Arc<Live>, mut from: impl AsyncRead + Unpin + Send + 'static) -> JoinHandle<()> {
    let (ctx, live) = (ctx.clone(), live.clone());
    tokio::spawn(async move {
        let mut buf = Vec::with_capacity(16 * 1024);
        // An error means the pipe is gone, the same as its end.
        while let Ok(1..) = from.read_buf(&mut buf).await {
            take_lines(&mut buf, |l| live.on_line(&ctx, l));
        }
        if !buf.is_empty() {
            live.on_line(&ctx, &decode(&buf));
        }
    })
}

/// Hand over the complete lines and keep the rest.
fn take_lines(buf: &mut Vec<u8>, mut f: impl FnMut(&str)) {
    let mut start = 0;
    while let Some(n) = buf[start..].iter().position(|b| *b == b'\n') {
        f(&decode(&buf[start..start + n]));
        start += n + 1;
    }
    buf.drain(..start);
    // Output without line breaks must not grow forever.
    if buf.len() > 256 * 1024 {
        f(&decode(&std::mem::take(buf)));
    }
}

/// Old Java versions print in the code page of the system.
fn decode(b: &[u8]) -> String {
    std::str::from_utf8(b).map(str::to_string).unwrap_or_else(|_| b.iter().map(|b| *b as char).collect())
}

// ---------------------------------------------------------------- watch

async fn watch(ctx: Ctx, live: Arc<Live>, mut child: Child, guard: job::Guard, readers: [Option<JoinHandle<()>>; 2]) {
    let pump = tokio::spawn(live.clone().pump_log(ctx.clone()));
    let clock = tokio::spawn(backup::schedule(ctx.clone(), live.clone()));
    let status = loop {
        tokio::select! {
            s = child.wait() => break s,
            _ = live.kill.notified() => {
                let _ = child.start_kill();
            }
        }
    };
    // Anything it started ends with it, which also closes the pipes.
    guard.end();
    for r in readers.into_iter().flatten() {
        let _ = tokio::time::timeout(Duration::from_secs(2), r).await;
    }
    clock.abort();
    pump.abort();
    ended(&ctx, &live, status.ok().and_then(|s| s.code())).await;
}

/// Work out why it ended, and what follows.
async fn ended(ctx: &Ctx, live: &Arc<Live>, code: Option<i32>) {
    *live.input.lock().await = None;
    let dir = store::dir(ctx, &live.id);
    let _ = std::fs::remove_file(dir.join(RUN_FILE));
    let record = store::get(ctx, &live.id).ok();
    let (was_ready, stopped, pending) = {
        let mut s = live.state.lock();
        let was_ready = s.ready_at.is_some();
        let clean = was_ready && s.stopping_seen && code.is_none_or(|c| c == 0) && s.detector.failure_free();
        (was_ready, s.stop_asked || clean, std::mem::take(&mut s.pending))
    };
    if !pending.is_empty()
        && let Some(r) = &record
        && let Err(e) = change_properties(&dir, &r.mc_version, &pending)
    {
        tracing::warn!("settings were not applied after the server stopped: {e}");
    }

    if !stopped && let Some(c) = code.filter(|c| *c != 0) {
        // The only trace of a program that ends without printing anything.
        let c = if c < 0 { format!("0x{c:08X}") } else { c.to_string() };
        live.log(LogLevel::Error, Some("Pumice".into()), format!("The server ended with exit code {c}."), now_ms());
    }

    let mut restart = None;
    let failure = match &record {
        Some(r) if !stopped => {
            let (detector, r) = (live.state.lock().detector.clone(), r.clone());
            // Finding out who has a port runs a program.
            fsx::blocking(move || Ok(detector.failure(&r, &Hardware::read(false)))).await.ok()
        }
        _ => None,
    };
    if let (Some(f), Some(r)) = (&failure, &record)
        && r.auto_restart
        // Whoever waits for the first start decides what comes next.
        && (was_ready || !r.proving)
    {
        let decision = live.state.lock().history.crashed(now_ms(), f.code, was_ready);
        match decision {
            Decision::After(d) => restart = Some(d),
            Decision::GiveUp => {
                live.log(LogLevel::Error, Some("Pumice".into()), "The server keeps crashing, so it is not started again.".into(), now_ms())
            }
            Decision::Pointless => {}
        }
    }
    let run = live.set(ctx, |s| {
        s.phase = if stopped { ServerPhase::Stopped } else { ServerPhase::Crashed };
        s.failure = failure.clone();
        s.exit_code = code;
        s.pid = None;
        s.players.clear();
        s.ticks = None;
        s.reattached = false;
        s.restart_at = restart.map(|d| now_ms() + d.as_millis() as i64);
        s.run
    });
    live.flush_log(ctx);
    tunnels::server_stopped(ctx, &live.id, restart.is_some()).await;

    if let Some(wait) = restart {
        let (ctx, live) = (ctx.clone(), live.clone());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            restart_after_crash(&ctx, &live, run).await;
        });
    } else if let Some(r) = record
        && r.backups.on_stop
        && stopped
        && live.state.lock().played
        && let Err(e) = backup::automatic(ctx, &r.id)
    {
        tracing::warn!("no backup was made after stopping: {e}");
    }
}

/// Boxed because a restart leads back to the code that watches the process.
fn restart_after_crash<'a>(ctx: &'a Ctx, live: &'a Arc<Live>, run: u64) -> futures_util::future::BoxFuture<'a, ()> {
    Box::pin(async move {
        // Started, stopped or deleted by hand in the meantime.
        if live.state.lock().run != run || live.state.lock().restart_at.is_none() {
            return;
        }
        let Ok(s) = store::get(ctx, &live.id) else { return };
        if claim(ctx, live, &s, false).is_err() {
            return;
        }
        let spec = TaskSpec::new("hosting.start", text!("hosting.task.restartCrash", "Starting {name} again after a crash", name = s.name))
            .subject(&s.id);
        let live = live.clone();
        ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { run_start(&ctx, &live, &t).await });
    })
}

pub fn change_properties(dir: &Path, mc: &str, changes: &std::collections::BTreeMap<String, Option<String>>) -> Result<Properties> {
    let file = dir.join("server.properties");
    let mut p = Properties::load(&file)?;
    properties::apply(&mut p, mc, changes)?;
    p.save(&file)?;
    Ok(p)
}

// ---------------------------------------------------------------- stop, commands

pub async fn stop(ctx: &Ctx, id: &str) -> Result<TaskInfo> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    let live = live::of(ctx, &s.id);
    let spec = TaskSpec::new("hosting.stop", text!("hosting.task.stop", "Stopping {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, _| async move {
        stop_and_wait(&ctx, &live, STOP_LIMIT).await?;
        Ok(live.status())
    }))
}

pub async fn restart(ctx: &Ctx, id: &str) -> Result<TaskInfo> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    ensure_free(ctx, &s)?;
    let live = live::of(ctx, &s.id);
    let spec = TaskSpec::new("hosting.start", text!("hosting.task.restart", "Restarting {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        t.stage(text!("hosting.stage.stopping", "Saving and stopping"));
        stop_and_wait(&ctx, &live, STOP_LIMIT).await?;
        claim(&ctx, &live, &store::get(&ctx, &live.id)?, true)?;
        run_start(&ctx, &live, &t).await
    }))
}

/// Ask the server to save and end. When it does not within `limit`, end it.
pub async fn stop_and_wait(ctx: &Ctx, live: &Arc<Live>, limit: Duration) -> Result<()> {
    let active = live.set(ctx, |s| {
        s.restart_at = None;
        s.history.clear();
        if !s.phase.is_active() {
            return false;
        }
        s.stop_asked = true;
        s.phase = ServerPhase::Stopping;
        true
    });
    if !active {
        return Ok(());
    }
    let asked = send(live, "stop").await;
    if let Err(e) = &asked {
        tracing::warn!("the server could not be asked to stop: {e}");
    }
    if asked.is_ok() && live.wait(limit, |p| !p.is_active()).await.is_some() {
        return Ok(());
    }
    end_process(live);
    match live.wait(Duration::from_secs(10), |p| !p.is_active()).await {
        Some(_) => Ok(()),
        None => Err(Error::external("The server could not be stopped").hint("End the Java process in the task manager.")),
    }
}

fn end_process(live: &Live) {
    live.kill.notify_one();
    let (pid, reattached) = {
        let s = live.state.lock();
        (s.pid, s.reattached)
    };
    if let (Some(pid), true) = (pid, reattached) {
        let pid = sysinfo::Pid::from_u32(pid);
        let Ok(mut sys) = sysinfo::System::new() else { return };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        if let Some(p) = sys.process(pid) {
            p.kill();
        }
    }
}

pub async fn kill(ctx: &Ctx, id: &str) -> Result<HostStatus> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    let live = live::of(ctx, &s.id);
    if !live.is_active() {
        return Err(not_running());
    }
    live.set(ctx, |s| {
        s.stop_asked = true;
        s.phase = ServerPhase::Stopping;
    });
    end_process(&live);
    live.wait(Duration::from_secs(10), |p| !p.is_active()).await.ok_or_else(|| Error::external("The server could not be stopped"))?;
    Ok(live.status())
}

/// Send one line without showing it in the log.
pub(crate) async fn send(live: &Live, line: &str) -> Result<Option<String>> {
    if let Some(input) = live.input.lock().await.as_mut() {
        input.write_all(format!("{line}\n").as_bytes()).await.map_err(|_| not_running())?;
        input.flush().await.map_err(|_| not_running())?;
        return Ok(None);
    }
    let (remote, active) = {
        let s = live.state.lock();
        (s.remote.clone(), s.phase.is_active())
    };
    match remote {
        Some(r) if active => rcon::run(r.port, &r.password, line).await.map(Some),
        _ if active => Err(Error::unsupported("This server was started by another window of Pumice").hint("Send commands from there.")),
        _ => Err(not_running()),
    }
}

/// A command typed by the user.
pub async fn command(ctx: &Ctx, id: &str, line: &str) -> Result<()> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    let live = live::of(ctx, &s.id);
    let line = line.trim();
    let line = line.strip_prefix('/').unwrap_or(line);
    if line.is_empty() || line.len() > MAX_COMMAND || line.contains(|c: char| c.is_control()) {
        return Err(Error::invalid("A command is a single line of text"));
    }
    if !live.is_active() {
        return Err(not_running());
    }
    live.log(LogLevel::Info, Some("console".into()), format!("> {line}"), now_ms());
    if line == "stop" {
        // Not a crash, even when the server is slow to say that it stops.
        live.set(ctx, |s| {
            s.stop_asked = true;
            s.phase = ServerPhase::Stopping;
        });
    }
    if let Some(answer) = send(&live, line).await? {
        for l in answer.lines().filter(|l| !l.trim().is_empty()) {
            live.log(LogLevel::Info, None, crate::logline::plain(l), now_ms());
        }
    }
    Ok(())
}

pub async fn status(ctx: &Ctx, id: &str, measure: bool) -> Result<HostStatus> {
    let s = store::find(ctx, id)?;
    attach(ctx, &s).await;
    let live = live::of(ctx, &s.id);
    if measure && live.phase() == ServerPhase::Running {
        ask_ticks(&live, &s).await;
    }
    let l = live.clone();
    let (cpu, memory) = fsx::blocking(move || Ok(l.usage())).await?;
    Ok(HostStatus { cpu, memory, ..decorate(ctx, &s, live.status()) })
}

/// Add what the record and the tunnels know.
pub fn decorate(ctx: &App, s: &Server, mut st: HostStatus) -> HostStatus {
    if s.launch_args.is_empty() && !st.phase.is_active() {
        st.phase = ServerPhase::NotInstalled;
    }
    st.startup_ms = st.startup_ms.or(s.startups.last().map(|s| s.ms));
    st.public_address = tunnels::address_of(ctx, &s.id);
    st
}

async fn ask_ticks(live: &Live, s: &Server) {
    use crate::model::PluginApi;
    use pumice_base::instance::LoaderKind;
    let now = now_ms();
    {
        let mut st = live.state.lock();
        if now < st.measuring_until - 3000 + MEASURE_EVERY_MS {
            return;
        }
        st.measuring_until = now + 3000;
    }
    let vanilla: &[&str] = if crate::schema::older(&s.mc_version, "1.20.3") { &[] } else { &["tick query"] };
    let commands: &[&str] = match (s.software.plugin_api(), s.software.loader()) {
        (_, Some(LoaderKind::Forge)) => &["forge tps"],
        (_, Some(LoaderKind::Neoforge)) if s.mc_version == "1.20.1" => &["forge tps"],
        (_, Some(LoaderKind::Neoforge)) => &["neoforge tps"],
        (Some(PluginApi::Bukkit), None) if s.software.is_paper() && !crate::schema::older(&s.mc_version, "1.16") => &["tps", "mspt"],
        (Some(PluginApi::Bukkit), _) => &["tps"],
        _ => vanilla,
    };
    for c in commands {
        // The answers of a remote console do not pass through the log.
        if let Ok(Some(answer)) = send(live, c).await {
            for l in answer.lines() {
                let p = crate::logline::Parsed { level: LogLevel::Info, src: None, msg: crate::logline::plain(l), header: true };
                if let Some(signal) = crate::logline::signal(&p) {
                    live.measured(signal);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- servers of an earlier session

/// Take over a server that is still running from before. Cheap when there is none.
pub async fn attach(ctx: &Ctx, s: &Server) {
    let live = live::of(ctx, &s.id);
    let file = store::dir(ctx, &s.id).join(RUN_FILE);
    if live.is_active() || !file.exists() {
        return;
    }
    let sup = ctx.ext::<live::Supervisor>();
    let _one = sup.attaching.lock().await;
    if live.is_active() {
        return;
    }
    let Ok(Some(run)) = fsx::read_json_opt::<RunFile>(&file) else { return };
    let (pid, started) = (run.pid, run.started);
    let same = move || process_start(pid).is_some_and(|t| t.abs_diff(started) <= 2);
    if !tokio::task::spawn_blocking(same).await.unwrap_or(false) {
        let _ = std::fs::remove_file(&file);
        return;
    }
    let log = store::dir(ctx, &s.id).join("logs/latest.log");
    let max_players =
        Properties::load(&store::dir(ctx, &s.id).join("server.properties")).ok().and_then(|p| p.get("max-players")?.parse().ok());
    live.set(ctx, |st| {
        let id_run = st.run + 1;
        *st = State {
            phase: ServerPhase::Starting,
            pid: Some(run.pid),
            started_at: Some(run.started_at),
            port: run.port,
            remote: run.remote.clone(),
            max_players,
            reattached: true,
            run: id_run,
            ..State::default()
        };
    });
    // Reading the log from its start brings back who is playing.
    let mut at = 0;
    follow(ctx, &live, &log, &mut at);
    let up = pumice_worlds::servers::ping::ping(&format!("127.0.0.1:{}", run.port), None).await.is_ok_and(|p| p.online);
    live.set(ctx, |st| {
        if up || st.ready_at.is_some() {
            st.phase = ServerPhase::Running;
        }
        // Measured against the clock of now, so worthless.
        st.startup_ms = None;
        st.ready_at.get_or_insert(run.started_at);
    });
    tokio::spawn(watch_foreign(ctx.clone(), live, run.pid, log, at));
}

/// Read what was added to a log file since the last look.
fn follow(ctx: &Ctx, live: &Live, file: &Path, at: &mut u64) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file) else { return };
    let len = f.metadata().map_or(0, |m| m.len());
    if len < *at {
        // A new day starts a new file.
        *at = 0;
    }
    // Hours of an old log would only push the end of it out of memory.
    let limit = 4 * 1024 * 1024;
    let from = (*at).max(len.saturating_sub(limit));
    let mut buf = vec![];
    if len == *at || f.seek(SeekFrom::Start(from)).is_err() || f.take(limit).read_to_end(&mut buf).is_err() {
        return;
    }
    let got = buf.len();
    take_lines(&mut buf, |l| live.on_line(ctx, l));
    *at = from + (got - buf.len()) as u64;
}

async fn watch_foreign(ctx: Ctx, live: Arc<Live>, pid: u32, log: PathBuf, mut at: u64) {
    let pump = tokio::spawn(live.clone().pump_log(ctx.clone()));
    let clock = tokio::spawn(backup::schedule(ctx.clone(), live.clone()));
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        follow(&ctx, &live, &log, &mut at);
        if live.phase() == ServerPhase::Starting && live.state.lock().ready_at.is_some() {
            live.set(&ctx, |s| s.phase = ServerPhase::Running);
        }
        if !tokio::task::spawn_blocking(move || process_start(pid).is_some()).await.unwrap_or(false) {
            break;
        }
    }
    follow(&ctx, &live, &log, &mut at);
    pump.abort();
    clock.abort();
    ended(&ctx, &live, None).await;
}

/// Save and stop everything that must not go on without the launcher. The app calls this before
/// it exits; without it the operating system ends the servers, and the last minutes are lost.
pub async fn shutdown(ctx: &Ctx) {
    let active = live::all(ctx).into_iter().filter(|l| l.is_active());
    let stops = active.filter_map(|l| {
        let keeps = store::get(ctx, &l.id).is_ok_and(|s| s.keep_running);
        (!keeps && !l.state.lock().reattached).then_some(async move {
            if let Err(e) = stop_and_wait(ctx, &l, Duration::from_secs(45)).await {
                tracing::error!("{}: {e}", l.id);
            }
        })
    });
    futures_util::future::join_all(stops).await;
    tunnels::stop_all(ctx).await;
}
