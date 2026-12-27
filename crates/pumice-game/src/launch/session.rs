//! Running games: their state, their recent output, and the record on disk that lets another
//! launcher process take over.

use parking_lot::Mutex;
use pumice_accounts::LaunchAccount;
use pumice_base::events::{GamePhase, GameState, LogLine, QuickPlay};
use pumice_base::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio_util::sync::CancellationToken;

/// Lines kept in memory for the console.
const RING: usize = 5000;
/// Finished runs whose output can still be read.
const FINISHED: usize = 5;

pub struct Session {
    pub id: String,
    pub instance: String,
    state: Mutex<GameState>,
    log: Mutex<Ring>,
    /// The user wants it gone.
    pub stop: CancellationToken,
    /// Without waiting for the game to save.
    pub force: CancellationToken,
    /// The game said that it is closing, so an odd exit code is not a crash.
    pub leaving: AtomicBool,
    /// Never leave this process, not even in the game's own words.
    secrets: Mutex<Vec<String>>,
}

#[derive(Default)]
struct Ring {
    /// Number of the first line still here.
    first: u64,
    lines: VecDeque<LogLine>,
}

impl Session {
    pub fn new(state: GameState) -> Arc<Self> {
        Arc::new(Self {
            id: state.session.clone(),
            instance: state.instance.clone(),
            state: Mutex::new(state),
            log: Mutex::default(),
            stop: CancellationToken::new(),
            force: CancellationToken::new(),
            leaving: AtomicBool::new(false),
            secrets: Mutex::default(),
        })
    }

    /// The account the game runs with. Old versions print its token in their first lines.
    pub fn set_account(&self, ctx: &Ctx, a: &LaunchAccount) {
        *self.secrets.lock() = [&a.access_token, &a.xuid, &a.client_id].into_iter().filter(|s| s.len() > 7).cloned().collect();
        self.update(ctx, |st| st.account = Some(a.id.clone()));
    }

    /// Take session data out of lines before anyone sees them.
    pub fn hide_secrets(&self, lines: &mut [LogLine]) {
        // A game that was found running has a token nobody here knows, but tokens have a shape.
        static SHAPE: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]*)?|token:[^\s:)]+").expect("a constant")
        });
        let secrets = self.secrets.lock();
        for l in lines {
            for s in secrets.iter().filter(|s| l.msg.contains(s.as_str())).collect::<Vec<_>>() {
                l.msg = l.msg.replace(s.as_str(), "<redacted>");
            }
            if l.msg.contains("eyJ") || l.msg.contains("token:") {
                l.msg = SHAPE.replace_all(&l.msg, "<redacted>").into_owned();
            }
        }
    }

    pub fn state(&self) -> GameState {
        self.state.lock().clone()
    }

    /// Change the state and tell everyone, when something visible changed.
    pub fn update(&self, ctx: &App, f: impl FnOnce(&mut GameState)) -> GameState {
        let state = {
            let mut s = self.state.lock();
            f(&mut s);
            s.clone()
        };
        ctx.events.emit(Event::Game { state: state.clone() });
        state
    }

    /// Mark as stopped by the user, without an event of its own.
    pub fn set_killed(&self) {
        self.state.lock().killed = true;
    }

    pub fn active(&self) -> bool {
        !matches!(self.state.lock().phase, GamePhase::Exited | GamePhase::Crashed)
    }

    pub fn push_log(&self, lines: &[LogLine]) {
        let mut r = self.log.lock();
        r.lines.extend(lines.iter().cloned());
        let extra = r.lines.len().saturating_sub(RING);
        r.lines.drain(..extra);
        r.first += extra as u64;
    }

    /// Lines from number `after` on.
    pub fn log(&self, after: u64) -> LogPage {
        let r = self.log.lock();
        let from = after.max(r.first);
        let lines: Vec<LogLine> = r.lines.iter().skip((from - r.first) as usize).cloned().collect();
        LogPage { next: r.first + r.lines.len() as u64, skipped: from - after, lines }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct LogPage {
    pub lines: Vec<LogLine>,
    /// Pass this as `after` to get only what came later.
    pub next: u64,
    /// Lines that were asked for but are no longer in memory. The full log is in the instance.
    pub skipped: u64,
}

#[derive(Default)]
pub struct Sessions {
    all: Mutex<HashMap<String, Arc<Session>>>,
    pub recovered: tokio::sync::OnceCell<()>,
}

impl Sessions {
    /// Register a run. Fails when the instance already has one, unless `second` allows it. The
    /// check and the registration are one step: a double click must not start two games.
    pub fn begin(&self, state: GameState, second: bool) -> Result<Arc<Session>> {
        let mut all = self.all.lock();
        if !second && all.values().any(|s| s.instance == state.instance && s.active()) {
            return Err(running_error());
        }
        let mut finished: Vec<(i64, String)> =
            all.values().filter(|s| !s.active()).map(|s| (s.state().ended_at.unwrap_or(0), s.id.clone())).collect();
        finished.sort();
        for (_, id) in finished.iter().take(finished.len().saturating_sub(FINISHED)) {
            all.remove(id);
        }
        let s = Session::new(state);
        all.insert(s.id.clone(), s.clone());
        Ok(s)
    }

    pub fn forget(&self, id: &str) {
        self.all.lock().remove(id);
    }

    pub fn get(&self, id: &str) -> Option<Arc<Session>> {
        self.all.lock().get(id).cloned()
    }

    pub fn active(&self) -> Vec<Arc<Session>> {
        self.all.lock().values().filter(|s| s.active()).cloned().collect()
    }
}

pub fn running_error() -> Error {
    Error::conflict("This instance is already running")
        .key("error.game.running")
        .hint("Close the game first, or start a second copy on purpose.")
}

pub fn new_state(instance: &str, target: Option<QuickPlay>, account: Option<String>) -> GameState {
    let stamp = pumice_base::chrono::Local::now().format("%Y%m%d-%H%M%S");
    let random = uuid::Uuid::new_v4().simple().to_string();
    GameState {
        session: format!("{stamp}-{}", &random[..4]),
        instance: instance.into(),
        phase: GamePhase::Preparing,
        pid: None,
        started_at: now_ms(),
        spawned_at: None,
        ready_at: None,
        ended_at: None,
        exit_code: None,
        account,
        target,
        crash_report: None,
        killed: false,
    }
}

/// A process, identified well enough to survive the reuse of its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcId {
    pub pid: u32,
    /// Seconds since the epoch; on Linux, ticks since the computer started.
    pub started: u64,
}

pub fn started(p: &sysinfo::Process) -> u64 {
    #[cfg(target_os = "linux")]
    return pumice_base::child::started(p.pid().as_u32()).unwrap_or(0);
    #[cfg(not(target_os = "linux"))]
    p.start_time()
}

impl ProcId {
    pub fn of(pid: u32) -> Option<Self> {
        let mut s = System::new().ok()?;
        s.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, ProcessRefreshKind::nothing());
        s.process(Pid::from_u32(pid)).map(|p| Self { pid, started: started(p) })
    }

    pub fn alive(&self) -> bool {
        Self::of(self.pid).is_some_and(|p| p.started.abs_diff(self.started) <= 1)
    }

    pub fn this() -> Option<Self> {
        Self::of(std::process::id())
    }
}

/// Written while a game runs, so that it can be found again after the launcher closed or crashed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub state: GameState,
    pub game: ProcId,
    /// The launcher that watches it.
    pub launcher: Option<ProcId>,
    /// Raw output of the game.
    pub output: PathBuf,
    pub gc_log: Option<PathBuf>,
    pub post_exit: Option<String>,
    #[serde(default)]
    pub silent: bool,
    #[serde(default)]
    pub lwjgl2: bool,
    #[serde(default)]
    pub rust: bool,
}

pub fn folder(ctx: &App) -> PathBuf {
    ctx.paths.root().join("sessions")
}

impl Record {
    pub fn file(ctx: &App, session: &str) -> PathBuf {
        folder(ctx).join(format!("{session}.json"))
    }

    pub fn save(&self, ctx: &App) -> Result<()> {
        fsx::write_json(&Self::file(ctx, &self.state.session), self)
    }

    /// Records of every launcher on this data folder. Normally there is none.
    pub fn all(ctx: &App) -> Vec<Record> {
        let Ok(rd) = std::fs::read_dir(folder(ctx)) else { return vec![] };
        rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .filter_map(|p| match fsx::read_json(&p) {
                Ok(r) => Some(r),
                Err(e) => {
                    tracing::warn!("removing an unreadable session record: {e}");
                    let _ = std::fs::remove_file(&p);
                    None
                }
            })
            .collect()
    }

    /// Another launcher that is still open takes care of this game.
    pub fn watched_elsewhere(&self) -> bool {
        self.launcher.is_some_and(|l| l.pid != std::process::id() && l.alive())
    }
}

/// Remove the files of a run that is over.
pub fn clean(ctx: &App, session: &str) {
    for ext in ["json", "out", "args"] {
        let _ = std::fs::remove_file(folder(ctx).join(format!("{session}.{ext}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumice_base::events::LogLevel;

    #[test]
    fn one_run_per_instance_unless_asked() {
        let s = Sessions::default();
        let a = s.begin(new_state("a", None, None), false).unwrap();
        assert_eq!(s.begin(new_state("a", None, None), false).err().unwrap().code, ErrorCode::Conflict);
        s.begin(new_state("b", None, None), false).unwrap();
        s.begin(new_state("a", None, None), true).unwrap();
        a.state.lock().phase = GamePhase::Exited;
        assert_eq!(s.active().len(), 2);
    }

    #[test]
    fn tokens_in_the_output_are_hidden() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let line = |msg: &str| LogLine { t: 0, level: LogLevel::Info, src: None, msg: msg.into() };
        let printed = "(Session ID is token:opaque-secret:069a79f444e94726a5befca90e38aaf5)";
        let mut lines = [
            line(printed),
            line("Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln"),
            line("xuid=2535400000000000"),
            line("Setting user: Alex"),
        ];
        let known = Session::new(new_state("a", None, None));
        known.set_account(
            &ctx,
            &LaunchAccount {
                id: "1".into(),
                name: "Alex".into(),
                uuid: "069a79f444e94726a5befca90e38aaf5".into(),
                access_token: "opaque-secret".into(),
                user_type: "msa".into(),
                xuid: "2535400000000000".into(),
                client_id: String::new(),
                offline: false,
            },
        );
        known.hide_secrets(&mut lines);
        let all = lines.iter().map(|l| l.msg.as_str()).collect::<Vec<_>>().join("\n");
        assert!(!all.contains("opaque") && !all.contains("eyJ") && !all.contains("2535400000000000"), "{all}");
        assert!(all.ends_with("Setting user: Alex"));
        // The same line from a game that another launcher process started.
        let mut lines = [line(printed)];
        Session::new(new_state("a", None, None)).hide_secrets(&mut lines);
        assert_eq!(lines[0].msg, "(Session ID is <redacted>:069a79f444e94726a5befca90e38aaf5)");
    }

    #[test]
    fn the_ring_counts_lines() {
        let s = Session::new(new_state("a", None, None));
        let line = |i: usize| LogLine { t: i as i64, level: LogLevel::Info, src: None, msg: i.to_string() };
        s.push_log(&(0..10).map(line).collect::<Vec<_>>());
        let p = s.log(4);
        assert_eq!((p.lines.len(), p.next, p.skipped), (6, 10, 0));
        assert!(s.log(10).lines.is_empty());
        s.push_log(&(10..RING + 100).map(line).collect::<Vec<_>>());
        let p = s.log(0);
        assert_eq!((p.lines.len(), p.skipped, p.next), (RING, 100, RING as u64 + 100));
        assert_eq!(p.lines[0].msg, "100");
    }

    #[test]
    fn processes_are_told_apart_by_start_time() {
        let me = ProcId::this().unwrap();
        assert!(me.alive());
        assert!(!ProcId { started: me.started - 100, ..me }.alive());
    }
}
