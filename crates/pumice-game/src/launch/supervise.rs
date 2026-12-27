//! Watch a running game: output, readiness, load, end.
//!
//! The game writes to a file and not to a pipe. A pipe ties the game to the launcher: it breaks
//! when the launcher closes, and when nobody reads for a moment the game stops at its next log
//! line. With a file the game never waits, and any later launcher can continue reading.

use super::logparse::Parser;
use super::ready::Ready;
use super::session::{self, ProcId, Record, Session};
use pumice_base::events::{GamePhase, LogLine};
use pumice_base::prelude::*;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System};

/// How often the output is read while the game loads, for an exact start time, and afterwards.
const FAST: Duration = Duration::from_millis(25);
const SLOW: Duration = Duration::from_millis(100);
/// Log events are sent at most this often.
const BATCH: Duration = Duration::from_millis(100);
/// How long the game may take to save after it was asked to close.
pub const PATIENCE: Duration = Duration::from_secs(8);

/// The process, started by us or found running.
pub enum Game {
    Child(Box<tokio::process::Child>),
    Found(ProcId),
}

impl Game {
    /// Exit code, when the system tells it.
    async fn wait(&mut self) -> Option<i32> {
        match self {
            Game::Child(c) => c.wait().await.ok().and_then(|s| s.code()),
            Game::Found(id) => {
                let id = *id;
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    if !tokio::task::spawn_blocking(move || id.alive()).await.unwrap_or(false) {
                        return None;
                    }
                }
            }
        }
    }
}

/// Follow the game until it ends, then clean up. Runs as its own task.
pub async fn follow(ctx: Ctx, s: Arc<Session>, mut game: Game, record: Record) {
    let over = Arc::new(AtomicBool::new(false));
    let (tx, rx) = tokio::sync::oneshot::channel();
    let watcher = {
        let (ctx, s, r, over) = (Arc::downgrade(&ctx), s.clone(), record.clone(), over.clone());
        // Reading files and process tables blocks, for microseconds, many times a second. One
        // small thread does it better than thousands of jobs on the async runtime.
        std::thread::Builder::new().name("game-watch".into()).stack_size(512 * 1024).spawn(move || {
            watch(&ctx, &s, &r, &over);
            let _ = tx.send(());
        })
    };
    if let Err(e) = &watcher {
        tracing::error!("the game's output cannot be read: {e}");
    }

    let code = until_the_end(&s, &mut game, record.game, record.lwjgl2).await;
    over.store(true, Ordering::Release);
    // The last lines are often the ones that explain a crash.
    let _ = tokio::time::timeout(Duration::from_secs(10), rx).await;
    finish(&ctx, &s, record, code).await;
}

/// Wait for the end. When the user wants it now, ask first, so the world is saved, then insist.
async fn until_the_end(s: &Session, game: &mut Game, target: ProcId, lwjgl2: bool) -> Option<i32> {
    tokio::select! {
        code = game.wait() => return code,
        _ = s.stop.cancelled() => {}
    }
    if !s.force.is_cancelled() && tokio::task::spawn_blocking(move || ask_to_close(target, lwjgl2)).await.unwrap_or(false) {
        tokio::select! {
            code = game.wait() => return code,
            _ = s.force.cancelled() => {}
            _ = tokio::time::sleep(PATIENCE) => {}
        }
    }
    let _ = tokio::task::spawn_blocking(move || end(target)).await;
    game.wait().await
}

async fn finish(ctx: &Ctx, s: &Arc<Session>, record: Record, code: Option<i32>) {
    let state = s.state();
    let (c, r, instance) = (ctx.clone(), record.clone(), s.instance.clone());
    let found = tokio::task::spawn_blocking(move || {
        let dir = c.paths.game_dir(&instance);
        let since = state.spawned_at.unwrap_or(state.started_at);
        // Before anyone hears that the game ended: the next start must find the user's own options.
        if let Err(e) = crate::tuning::profiles::restore(&c, &instance) {
            tracing::error!(%instance, "the game options could not be restored: {e}");
        }
        session::clean(&c, &r.state.session);
        crash_file(&dir, since, r.game.pid)
    })
    .await
    .ok()
    .flatten();
    let killed = s.state().killed;
    let jvm_died = found.as_deref().is_some_and(|f| f.starts_with("hs_err"));
    // Without an exit code, the crash report is the only witness.
    // Versions before 1.6 always end with code 1 when their window is closed.
    let said_goodbye = found.is_none() && s.leaving.load(Ordering::Acquire);
    let bad_exit = code.map_or(found.is_some(), |c| c != 0 && !said_goodbye && !(cfg!(unix) && matches!(c, 130 | 143)));
    let crashed = !killed && (bad_exit || jvm_died);
    s.update(ctx, |st| {
        st.phase = if crashed { GamePhase::Crashed } else { GamePhase::Exited };
        st.exit_code = code;
        st.ended_at = Some(now_ms());
        st.crash_report = found;
    });
    if let Some(line) = record.post_exit {
        let Ok(inst) = ctx.instances.get(&s.instance) else { return };
        let env = super::hooks::variables(ctx, &inst, Path::new("java"));
        if let Err(e) = super::hooks::run(&line, &ctx.paths.game_dir(&s.instance), &env, super::hooks::AFTER).await {
            ctx.events.emit(Event::Notice {
                level: pumice_base::events::LogLevel::Warn,
                title: text!("game.notice.postExit", "The command after the game failed"),
                body: Some(Text::raw(e.message)),
                action: None,
            });
        }
    }
}

/// A crash report or a JVM error file written during this run, relative to the game folder.
fn crash_file(dir: &Path, since: i64, pid: u32) -> Option<String> {
    let hs = format!("hs_err_pid{pid}.log");
    let fresh = |p: &Path| fsx::mtime_ms(p).is_some_and(|t| t >= since - 2000);
    if fresh(&dir.join(&hs)) {
        return Some(hs);
    }
    std::fs::read_dir(dir.join("crash-reports"))
        .ok()?
        .flatten()
        .filter_map(|e| Some((fsx::mtime_ms(&e.path())?, e.file_name().into_string().ok()?)))
        .filter(|(t, n)| *t >= since - 2000 && n.ends_with(".txt"))
        .max()
        .map(|(_, n)| format!("crash-reports/{n}"))
}

/// Ask nicely, the way a click on the close button does, so that worlds get saved.
fn ask_to_close(game: ProcId, lwjgl2: bool) -> bool {
    if !game.alive() {
        return false;
    }
    if cfg!(windows) {
        let mut c;
        if lwjgl2 {
            // LWJGL 2 does not know the message of `taskkill`: its window goes away and the game stays,
            // without saving. It only listens to `WM_SYSCOMMAND` with `SC_CLOSE`.
            c = std::process::Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-Command", &format!(
                "$h = (Get-Process -Id {}).MainWindowHandle; if (-not $h -or $h -eq 0) {{ exit 1 }}; \
                 Add-Type -Namespace Pumice -Name Window -MemberDefinition '[DllImport(\"user32.dll\")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);'; \
                 if ([Pumice.Window]::PostMessage($h, 0x112, [IntPtr]0xF060, [IntPtr]0)) {{ exit 0 }}; exit 1",
                game.pid
            )]);
        } else {
            // Without `/F` it sends a close message to the windows of the process.
            c = std::process::Command::new("taskkill");
            c.args(["/PID", &game.pid.to_string()]);
        }
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        crate::proc::hide_window(&mut c);
        return c.status().is_ok_and(|s| s.success());
    }
    with_process(game, |p| p.kill_with(Signal::Term)).flatten().unwrap_or(false)
}

/// Close a game that another launcher process watches. Blocks until it is over.
pub fn close(game: ProcId, lwjgl2: bool, force: bool) {
    if !force && ask_to_close(game, lwjgl2) {
        let until = Instant::now() + PATIENCE;
        while Instant::now() < until {
            if !game.alive() {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    end(game);
}

/// End the process and whatever it started, such as the Java behind a wrapper.
pub fn end(game: ProcId) {
    let Ok(mut sys) = System::new() else { return };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut doomed = vec![Pid::from_u32(game.pid)];
    let mut i = 0;
    while i < doomed.len() {
        let parent = doomed[i];
        doomed.extend(
            sys.processes().values().filter(|p| p.parent() == Some(parent) && session::started(p) >= game.started).map(|p| p.pid()),
        );
        i += 1;
        if doomed.len() > 1000 {
            break;
        }
    }
    let same = sys.process(doomed[0]).is_some_and(|p| session::started(p).abs_diff(game.started) <= 1);
    if same {
        for p in doomed.into_iter().filter_map(|p| sys.process(p)) {
            p.kill();
        }
    }
}

fn with_process<T>(game: ProcId, f: impl FnOnce(&sysinfo::Process) -> T) -> Option<T> {
    let mut sys = System::new().ok()?;
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(game.pid)]), true, ProcessRefreshKind::nothing());
    sys.process(Pid::from_u32(game.pid)).map(f)
}

/// Reads a growing file.
struct Tail {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl Tail {
    fn new(path: PathBuf) -> Self {
        Self { path, file: None }
    }

    /// New bytes since the last call, at most a megabyte at a time.
    fn read(&mut self, buf: &mut Vec<u8>) {
        buf.clear();
        if self.file.is_none() {
            self.file = std::fs::File::open(&self.path).ok();
        }
        if let Some(f) = &mut self.file
            && let Err(e) = f.take(1024 * 1024).read_to_end(buf)
        {
            tracing::debug!("reading {}: {e}", self.path.display());
        }
    }

    /// Skip all but the end.
    fn seek_to_last(&mut self, keep: u64) {
        self.file = std::fs::File::open(&self.path).ok();
        if let Some(f) = &mut self.file
            && let Ok(len) = f.metadata().map(|m| m.len())
        {
            let _ = f.seek(SeekFrom::Start(len.saturating_sub(keep)));
        }
    }
}

fn watch(ctx: &std::sync::Weak<App>, s: &Session, r: &Record, over: &AtomicBool) {
    let mut out = Tail::new(r.output.clone());
    let mut gc = r.gc_log.clone().map(Tail::new);
    let mut ready = (s.state().ready_at.is_none()).then(|| if r.rust { Ready::rust() } else { Ready::new(r.silent) });
    if ready.is_none() {
        // Found running: the console only needs the recent part.
        out.seek_to_last(512 * 1024);
        if let Some(g) = &mut gc {
            g.seek_to_last(64 * 1024);
        }
    }
    let mut parser = Parser::default();
    let mut buf = vec![];
    let mut pending: Vec<LogLine> = vec![];
    let mut sent = Instant::now();
    let mut heap = Heap::default();
    let mut load = Load::new(r.game.pid);
    let started = Instant::now();
    loop {
        let last_round = over.load(Ordering::Acquire);
        let now = now_ms();
        loop {
            out.read(&mut buf);
            if buf.is_empty() {
                break;
            }
            let from = pending.len();
            parser.push(&buf, now, &mut pending);
            s.hide_secrets(&mut pending[from..]);
            if pending[from..].iter().any(|l| ["Stopping!", "Someone is closing me!"].contains(&l.msg.trim())) {
                s.leaving.store(true, Ordering::Release);
            }
            if let Some(w) = &mut ready
                && let Some(t) = pending[from..].iter().find_map(|l| w.line(&l.msg, l.t))
            {
                ready = None;
                reached(ctx, s, r, t);
            }
        }
        if let Some(w) = &mut ready
            && let Some(t) = w.idle(now)
        {
            ready = None;
            reached(ctx, s, r, t);
        }
        if last_round {
            let from = pending.len();
            parser.finish(now, &mut pending);
            s.hide_secrets(&mut pending[from..]);
        }
        if !pending.is_empty() && (last_round || sent.elapsed() >= BATCH) {
            sent = Instant::now();
            s.push_log(&pending);
            if let Some(ctx) = ctx.upgrade() {
                let lines = Arc::new(std::mem::take(&mut pending));
                ctx.events.emit(Event::GameLog { session: s.id.clone(), instance: s.instance.clone(), lines });
            }
            pending.clear();
        }
        if last_round {
            return;
        }
        if load.due() {
            if let Some(g) = &mut gc {
                g.read(&mut buf);
                heap.feed(&buf);
            }
            if let (Some((cpu, rss)), Some(ctx)) = (load.sample(), ctx.upgrade()) {
                ctx.events.emit(Event::GameMetrics {
                    session: s.id.clone(),
                    instance: s.instance.clone(),
                    cpu,
                    rss,
                    heap_used: heap.used,
                    heap_max: heap.max,
                });
            }
        }
        // A version that never says it is ready does not deserve fast polling forever.
        let fast = ready.is_some() && started.elapsed() < Duration::from_secs(300);
        std::thread::sleep(if fast { FAST } else { SLOW });
    }
}

fn reached(ctx: &std::sync::Weak<App>, s: &Session, r: &Record, t: i64) {
    let Some(ctx) = ctx.upgrade() else { return };
    let state = s.update(&ctx, |st| {
        st.ready_at = Some(t.max(st.spawned_at.unwrap_or(t)));
        st.phase = GamePhase::Running;
    });
    let _ = Record { state, ..r.clone() }.save(&ctx);
}

/// Load of one process, once a second.
struct Load {
    /// `None` where the system does not let us look at processes.
    sys: Option<System>,
    pid: Pid,
    next: Instant,
    threads: f32,
    first: bool,
}

impl Load {
    fn new(pid: u32) -> Self {
        let threads = std::thread::available_parallelism().map_or(1.0, |n| n.get() as f32);
        Self { sys: System::new().ok(), pid: Pid::from_u32(pid), next: Instant::now(), threads, first: true }
    }

    fn due(&mut self) -> bool {
        let now = Instant::now();
        if now < self.next {
            return false;
        }
        self.next = now + Duration::from_secs(1);
        true
    }

    /// Processor use in percent of the whole computer, and memory in bytes.
    fn sample(&mut self) -> Option<(f32, u64)> {
        let what = ProcessRefreshKind::nothing().with_cpu().with_memory();
        let sys = self.sys.as_mut()?;
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[self.pid]), true, what);
        let p = sys.process(self.pid)?;
        // The first reading has nothing to compare with.
        let first = std::mem::replace(&mut self.first, false);
        (!first).then(|| ((p.cpu_usage() / self.threads).min(100.0), p.memory()))
    }
}

/// Heap use from the end of the GC log.
#[derive(Debug, Default, PartialEq)]
pub struct Heap {
    pub used: Option<u64>,
    pub max: Option<u64>,
}

impl Heap {
    /// Understands `256M->40M(1024M)` of G1, Serial and Parallel, in Java 8 and later, and
    /// `512M(13%)->230M(6%)` of ZGC.
    pub fn feed(&mut self, bytes: &[u8]) {
        for line in String::from_utf8_lossy(bytes).lines() {
            if let Some(v) = line.split_once("Max Capacity: ").and_then(|(_, r)| size(r)).map(|(n, _)| n) {
                // `Soft Max Capacity` follows with the same or a smaller value.
                if !line.contains("Soft Max") {
                    self.max = Some(v);
                }
                continue;
            }
            // Lines about one generation or about metadata have the same shape.
            if ["regions", "Metaspace", "Class", "Eden", "Survivor", "Old", "Humongous", "Young Gen"].iter().any(|w| line.contains(w))
                && !line.contains("Pause")
            {
                continue;
            }
            let Some((_, after)) = line.rsplit_once("->") else { continue };
            let Some((used, rest)) = size(after) else { continue };
            self.used = Some(used);
            if let Some((max, _)) = rest.strip_prefix('(').and_then(size) {
                // The size reserved so far. It grows up to `-Xmx`.
                self.max = self.max.max(Some(max));
            }
        }
    }
}

/// `40M...` or `10720K...`, with what follows.
fn size(s: &str) -> Option<(u64, &str)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let n: u64 = s.get(..digits)?.parse().ok()?;
    let shift = match s.as_bytes().get(digits)? {
        b'K' => 10,
        b'M' => 20,
        b'G' => 30,
        b'B' => 0,
        _ => return None,
    };
    Some((n << shift, &s[digits + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_from_every_collector() {
        let mb = |n: u64| Some(n << 20);
        let read = |s: &str| {
            let mut h = Heap::default();
            h.feed(s.as_bytes());
            (h.used, h.max)
        };
        assert_eq!(
            read(
                "[2.3s][info][gc] GC(3) Pause Young (Normal) (G1 Evacuation Pause) 256M->40M(1024M) 5.1ms\n[2.3s][info][gc,metaspace] GC(3) Metaspace: 20M(21M)->20M(21M)\n"
            ),
            (mb(40), mb(1024))
        );
        assert_eq!(
            read(
                "[0.0s][info][gc,init] Max Capacity: 2048M\n[0.0s][info][gc,init] Soft Max Capacity: 1024M\n[5.0s][info][gc] GC(5) Major Collection (Proactive) 512M(25%)->230M(11%) 0.101s\n"
            ),
            (mb(230), mb(2048))
        );
        assert_eq!(read("0.345: [GC pause (G1 Evacuation Pause) (young) 65536K->10240K(262144K), 0.0100000 secs]\n"), (mb(10), mb(256)));
        assert_eq!(read("[1s][info][gc,heap] GC(1) Eden regions: 10->0(12)\nnonsense -> x\n"), (None, None));
    }

    #[test]
    fn crash_files_of_this_run_only() {
        let d = tempfile::tempdir().unwrap();
        let reports = d.path().join("crash-reports");
        std::fs::create_dir_all(&reports).unwrap();
        std::fs::write(reports.join("crash-old.txt"), "x").unwrap();
        assert_eq!(crash_file(d.path(), now_ms() + 60_000, 7), None);
        assert_eq!(crash_file(d.path(), now_ms(), 7).as_deref(), Some("crash-reports/crash-old.txt"));
        std::fs::write(d.path().join("hs_err_pid7.log"), "x").unwrap();
        assert_eq!(crash_file(d.path(), now_ms(), 7).as_deref(), Some("hs_err_pid7.log"));
    }
}
