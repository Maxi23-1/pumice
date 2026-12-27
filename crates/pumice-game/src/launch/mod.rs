//! Starting the game.

pub mod args;
mod hooks;
pub mod logparse;
mod ready;
mod recording;
pub mod session;
mod supervise;
mod validate;

use crate::install::{self, Plan};
use crate::java::{self, JavaRuntime};
use crate::platform::Platform;
use crate::tuning::{self, profiles};
use args::{GameCommand, Inputs};
use futures_util::future::BoxFuture;
use pumice_accounts::LaunchAccount;
use pumice_base::events::{GamePhase, GameState, LogLevel, QuickPlay};
use pumice_base::instance::{GameKind, InstallState};
use pumice_base::prelude::*;
use session::{LogPage, ProcId, Record, Session, Sessions, new_state, running_error};
use std::process::Stdio;
use std::time::Instant;
use supervise::Game;

pub(crate) use supervise::end;

/// Longest command line that Windows accepts, minus a reserve for the wrapper.
const MAX_LINE: usize = 31_000;

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRequest {
    pub instance: String,
    /// Go straight into a world, a server or a realm.
    #[serde(default)]
    pub target: Option<QuickPlay>,
    /// Account id. The one set for the instance, or the active one, by default.
    #[serde(default)]
    pub account: Option<String>,
    /// Prepare everything, start nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// Start a second copy although this instance is running. Both write to the same files.
    #[serde(default)]
    pub allow_second: bool,
}

/// Runs right before the process is started, with the instance id. The core registers what has to
/// happen then, with `ctx.set_ext(BeforeLaunch(...))`. An error stops the start.
#[derive(Clone)]
pub struct BeforeLaunch(pub Arc<dyn Fn(Ctx, String) -> BoxFuture<'static, Result<()>> + Send + Sync>);

impl Default for BeforeLaunch {
    fn default() -> Self {
        Self(Arc::new(|_, _| Box::pin(async { Ok(()) })))
    }
}

/// Start an instance. Installs or repairs it first when needed, which can take minutes: progress
/// is a normal task and the returned future waits for it.
pub async fn launch(ctx: &Ctx, req: LaunchRequest) -> Result<GameState> {
    launch_as(ctx, req, None).await
}

/// Work that replaces files a game reads while it starts.
const CHANGING: &[&str] = &[
    "content.install",
    "content.update",
    "content.switchVersion",
    "packs.install",
    "packs.update",
    "timeline.restore",
    "timeline.undo",
    "timeline.switchBranch",
    "worlds.restore",
    "worlds.deleteChunks",
    "worlds.prune",
    "lab.apply",
];

/// The same with a ready account, for tests and tools.
pub async fn launch_as(ctx: &Ctx, req: LaunchRequest, account: Option<LaunchAccount>) -> Result<GameState> {
    let inst = ctx.instances.find(&req.instance)?;
    recover(ctx).await;
    let sessions = ctx.ext::<Sessions>();
    if !req.allow_second && !req.dry_run && elsewhere(ctx, &inst.id).await {
        return Err(running_error());
    }
    if !req.dry_run && CHANGING.iter().any(|kind| ctx.tasks.busy(kind, &inst.id)) {
        return Err(Error::conflict("The files of this instance are still being changed")
            .key("error.game.changing")
            .hint("Wait until that finishes, then play."));
    }
    let state = new_state(&inst.id, req.target.clone(), None);
    if req.dry_run {
        let s = Session::new(state);
        start(ctx, &inst, &req, account, &s).await?;
        return Ok(s.state());
    }
    let s = sessions.begin(state, req.allow_second)?;
    ctx.events.emit(Event::Game { state: s.state() });
    let result = tokio::select! {
        r = start(ctx, &inst, &req, account, &s) => r,
        _ = s.stop.cancelled() => Err(Error::cancelled()),
    };
    match result {
        Ok(()) => Ok(s.state()),
        Err(e) => {
            // It never ran, so this is not a crash.
            s.update(ctx, |st| {
                st.phase = GamePhase::Exited;
                st.ended_at = Some(now_ms());
            });
            session::clean(ctx, &s.id);
            sessions.forget(&s.id);
            Err(e)
        }
    }
}

/// Everything that is known before the process starts.
struct Prepared {
    program: PathBuf,
    command: GameCommand,
    runtime: JavaRuntime,
    gc_log: Option<PathBuf>,
}

async fn start(ctx: &Ctx, inst: &Arc<Instance>, req: &LaunchRequest, account: Option<LaunchAccount>, s: &Arc<Session>) -> Result<()> {
    if inst.game == GameKind::Horizon {
        return crate::horizon::start(ctx, inst, req, account, s).await;
    }
    let began = Instant::now();
    let plan = ensure_installed(ctx, inst, s).await?;

    let wanted = req.account.clone().or(inst.overrides.account.clone());
    let who = async {
        match account {
            Some(a) => Ok(a),
            None => pumice_accounts::for_launch(ctx, wanted.as_deref()).await,
        }
    };
    let (account, prepared) = tokio::try_join!(who, prepare(ctx, inst, &plan, req, s))?;
    let Prepared { program, mut command, runtime, gc_log } = prepared(&account);
    s.set_account(ctx, &account);

    let settings = ctx.settings.get();
    let game_dir = ctx.paths.game_dir(&inst.id);
    let pick = |own: &Option<String>, common: &str| own.clone().unwrap_or_else(|| common.to_string()).trim().to_string();
    let env = environment(ctx, inst, &runtime.path);

    let mut line = command.all();
    let mut class_path_variable = None;
    if cfg!(windows) && args::line_length(&program, &line) > MAX_LINE {
        let file = session::folder(ctx).join(format!("{}.args", s.id));
        let mut java_part = command.jvm.clone();
        java_part.extend(["-cp".to_string(), command.classpath.clone()]);
        // Java reads the file in the system code page, so only plain text is safe in it.
        if runtime.major >= 9 && java_part.iter().all(|a| a.is_ascii()) {
            // Only the Java part: the access token never touches the disk.
            fsx::write_atomic(&file, args::argfile(&java_part).as_bytes())?;
            line = [format!("@{}", file.display()), command.main_class.clone()].into_iter().chain(command.game.iter().cloned()).collect();
        } else {
            class_path_variable = Some(std::mem::take(&mut command.classpath));
            line = command.jvm.iter().cloned().chain([command.main_class.clone()]).chain(command.game.iter().cloned()).collect();
        }
    }

    let wrapper = crate::proc::split_words(&pick(&inst.overrides.wrapper, &settings.game.wrapper));
    let (first, line) = match wrapper.split_first() {
        Some((w, rest)) => {
            (PathBuf::from(w), rest.iter().cloned().chain([program.to_string_lossy().into_owned()]).chain(line).collect::<Vec<_>>())
        }
        None => (program, line),
    };
    for note in std::mem::take(&mut command.notes) {
        ctx.events.emit(Event::Notice { level: LogLevel::Info, title: note, body: None, action: None });
    }
    tracing::info!(instance = %inst.id, session = %s.id, ms = began.elapsed().as_millis() as u64, "game prepared");
    if req.dry_run {
        return Ok(());
    }

    let before = pick(&inst.overrides.pre_launch, &settings.game.pre_launch);
    if !before.is_empty() {
        hooks::run(&before, &game_dir, &env, hooks::BEFORE).await.map_err(|e| {
            e.context("The command before the game stopped the start").hint("Fix or remove it in the settings of the instance.")
        })?;
    }

    let hook = ctx.ext::<BeforeLaunch>().0.clone();
    hook(ctx.clone(), inst.id.clone()).await?;
    apply_profile(ctx, inst, req, s).await?;
    let priority = inst.overrides.high_priority.unwrap_or(settings.game.high_priority);
    let post_exit = Some(pick(&inst.overrides.post_exit, &settings.game.post_exit)).filter(|c| !c.is_empty());
    let mut cmd = std::process::Command::new(&first);
    cmd.args(&line).current_dir(&game_dir).envs(env);
    if let Some(cp) = class_path_variable {
        cmd.env("CLASSPATH", cp);
    }
    let started = run(
        ctx,
        s,
        cmd,
        Extra { input: None, priority, gc_log, post_exit, silent: plan.released_ms < FIRST_SOUND, lwjgl2: plan.uses_lwjgl2(), rust: false },
    )
    .await;
    if started.is_err() {
        let (c, id) = (ctx.clone(), inst.id.clone());
        fsx::blocking(move || profiles::restore(&c, &id)).await?;
    }
    started
}

/// 2010-06-30, the first Alpha. Its sound library is the first thing that shows in the output.
const FIRST_SOUND: i64 = 1_277_856_000_000;

/// How to start and follow a process, besides its command.
#[derive(Default)]
pub(crate) struct Extra {
    /// Goes to its standard input.
    pub input: Option<Vec<u8>>,
    pub priority: bool,
    pub gc_log: Option<PathBuf>,
    pub post_exit: Option<String>,
    /// See `Ready::new`.
    pub silent: bool,
    /// See `supervise::ask_to_close`.
    pub lwjgl2: bool,
    /// Rust Edition, which writes other messages than the Java Edition.
    pub rust: bool,
}

/// Start a process, register it and follow it.
pub(crate) async fn run(ctx: &Ctx, s: &Arc<Session>, mut cmd: std::process::Command, x: Extra) -> Result<()> {
    let Extra { input, priority, gc_log, post_exit, silent, lwjgl2, rust } = x;
    let output = session::folder(ctx).join(format!("{}.out", s.id));
    std::fs::create_dir_all(session::folder(ctx))?;
    // One file for both streams keeps their lines in order.
    let out = std::fs::File::create(&output)?;
    cmd.stdout(out.try_clone()?).stderr(out).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    pumice_base::child::clean_env(&mut cmd);
    // Settings of other programs. They would silently override the memory and options chosen here.
    for var in ["_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "CLASSPATH"] {
        if var != "CLASSPATH" || !cmd.get_envs().any(|(k, _)| k == "CLASSPATH") {
            cmd.env_remove(var);
        }
    }
    #[cfg(windows)]
    {
        use crate::proc::{ABOVE_NORMAL, NEW_GROUP, NO_WINDOW};
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW | NEW_GROUP | if priority { ABOVE_NORMAL } else { 0 });
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: Ctrl+C in the launcher's terminal is not meant for the game.
        cmd.process_group(0);
        if priority {
            tracing::info!("raising the priority needs administrator rights on this system");
        }
    }
    let program = cmd.get_program().to_string_lossy().into_owned();
    let mut child = tokio::process::Command::from(cmd).spawn().map_err(|e| {
        Error::external(format!("{program} could not be started: {e}")).hint("Check the Java and wrapper settings of the instance.")
    })?;
    if let (Some(bytes), Some(mut pipe)) = (input, child.stdin.take()) {
        use tokio::io::AsyncWriteExt;
        // Dropping the pipe closes it, which tells the game that this is all.
        let _ = pipe.write_all(&bytes).await;
        let _ = pipe.shutdown().await;
    }
    let pid = child.id().ctx("The game ended at once")?;
    let state = s.update(ctx, |st| {
        st.phase = GamePhase::Starting;
        st.pid = Some(pid);
        st.spawned_at = Some(now_ms());
    });
    let game = ProcId::of(pid).unwrap_or(ProcId { pid, started: now_ms() as u64 / 1000 });
    let record = Record { state, game, launcher: ProcId::this(), output, gc_log, post_exit, silent, lwjgl2, rust };
    if let Err(e) = record.save(ctx) {
        // The game runs. It just cannot be found again if the launcher closes.
        tracing::warn!("could not write the session record: {e}");
    }
    tokio::spawn(supervise::follow(ctx.clone(), s.clone(), Game::Child(Box::new(child)), record));
    Ok(())
}

/// The plan of an installed instance, after installing or repairing it when something is missing.
async fn ensure_installed(ctx: &Ctx, inst: &Arc<Instance>, s: &Arc<Session>) -> Result<Plan> {
    let mut reason = "not installed";
    if inst.state == InstallState::Ready
        && let Some(p) = install::load_plan(ctx, &inst.id).await?
    {
        let (plan, meta) = (p.clone(), ctx.paths.meta());
        match fsx::blocking(move || Ok(plan.missing(&meta))).await? {
            None => return Ok(p),
            Some(f) => {
                tracing::warn!(instance = %inst.id, "{f} is missing or damaged, repairing");
                reason = "damaged";
            }
        }
    }
    tracing::info!(instance = %inst.id, reason, "installing before the start");
    let spec = TaskSpec::new("instance.install", text!("task.game.create", "Install {name}", name = inst.name)).subject(&inst.id);
    let id = inst.id.clone();
    let task = ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { install::install(&ctx, &id, false, &t).await });
    tokio::select! {
        r = ctx.tasks.wait_ok(&task.id) => r.map(|_| ())?,
        _ = s.stop.cancelled() => {
            let _ = ctx.tasks.cancel(&task.id);
            return Err(Error::cancelled());
        }
    }
    install::load_plan(ctx, &inst.id).await?.ctx("The installation did not finish")
}

/// Java, memory and options. The account arrives at the same time from somewhere else, so this
/// returns a function that still needs it.
async fn prepare<'a>(
    ctx: &'a Ctx,
    inst: &'a Arc<Instance>,
    plan: &'a Plan,
    req: &'a LaunchRequest,
    s: &'a Session,
) -> Result<impl FnOnce(&LaunchAccount) -> Prepared + 'a> {
    let runtime = runtime(ctx, inst, plan, s).await?;
    let (c, i, p, rt, target, session) = (ctx.clone(), inst.clone(), plan.clone(), runtime.clone(), req.target.clone(), s.id.clone());
    let dry = req.dry_run;
    let (tuned, user_jvm, recording) = fsx::blocking(move || {
        if !dry {
            // Left behind by a launcher that died while a game was running.
            if profiles::restore(&c, &i.id)? {
                tracing::info!(instance = %i.id, "restored the game options of an earlier run");
            }
        }
        let profile = target.as_ref().and_then(|t| profiles::find(&i, t));
        let request = tuning::Request {
            inst: &i,
            plan: Some(&p),
            java: rt.major,
            arch: p.arch,
            released_ms: p.released_ms,
            profile: profile.as_ref(),
        };
        let mut tuned = tuning::resolve(&c, &request);
        let user = tuning::user_jvm_args(&c, &i);
        if validate::check(&c, &rt, &tuned.args, &user)? == validate::Verdict::PresetRefused {
            tuned.args.retain(|a| a.starts_with("-Xm"));
        }
        let record = i.overrides.record_performance.unwrap_or(c.settings.get().game.record_performance);
        let recording = if dry { recording::Recording::default() } else { recording::prepare(&c, &i.id, &session, rt.major, record)? };
        Ok((tuned, user, recording))
    })
    .await?;
    Ok(move |account: &LaunchAccount| {
        let command = build(ctx, inst, plan, &runtime, account, &tuned.args, &recording.args, &user_jvm, req.target.as_ref());
        Prepared { program: runtime.game_program(), command, runtime, gc_log: recording.gc_log }
    })
}

#[allow(clippy::too_many_arguments)]
fn build(
    ctx: &Ctx,
    inst: &Instance,
    plan: &Plan,
    rt: &JavaRuntime,
    account: &LaunchAccount,
    tuning: &[String],
    recording: &[String],
    user_jvm: &[String],
    target: Option<&QuickPlay>,
) -> GameCommand {
    let g = &ctx.settings.get().game;
    let o = &inst.overrides;
    args::build(&Inputs {
        plan,
        platform: &Platform::current().with_arch(plan.arch),
        meta: &ctx.paths.meta(),
        game_dir: &ctx.paths.game_dir(&inst.id),
        account,
        java_major: rt.major,
        tuning,
        recording,
        user_jvm,
        user_game: o.game_args.as_ref().unwrap_or(&g.game_args),
        width: o.width.unwrap_or(g.width),
        height: o.height.unwrap_or(g.height),
        fullscreen: o.fullscreen.unwrap_or(g.fullscreen),
        target,
    })
}

/// Find Java and try its options now, so that the first start does not have to. A problem is not
/// reported here: the start meets it again and explains it.
pub(crate) async fn rehearse(ctx: &Ctx, instance: &str, plan: &Plan) {
    let run = async {
        let inst = ctx.instances.get(instance)?;
        let (Some(rt), _) = java::for_instance(ctx, &inst, plan.need()).await? else { return Ok(()) };
        let (c, p) = (ctx.clone(), plan.clone());
        fsx::blocking(move || {
            let request =
                tuning::Request { inst: &inst, plan: Some(&p), java: rt.major, arch: p.arch, released_ms: p.released_ms, profile: None };
            validate::check(&c, &rt, &tuning::resolve(&c, &request).args, &tuning::user_jvm_args(&c, &inst)).map(|_| ())
        })
        .await
    };
    let result: Result<()> = run.await;
    if let Err(e) = result {
        tracing::debug!(instance, "trying the Java options: {e}");
    }
}

async fn runtime(ctx: &Ctx, inst: &Instance, plan: &Plan, s: &Session) -> Result<JavaRuntime> {
    let need = plan.need();
    if let (Some(rt), _) = java::for_instance(ctx, inst, need).await? {
        return Ok(rt);
    }
    let spec = TaskSpec::new("java.install", text!("task.java.install", "Install Java {major}", major = need.major)).subject(&inst.id);
    let task = ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { java::ensure_for(&ctx, need, &t).await });
    tokio::select! {
        r = ctx.tasks.wait_ok(&task.id) => Ok(serde_json::from_value(r?)?),
        _ = s.stop.cancelled() => {
            let _ = ctx.tasks.cancel(&task.id);
            Err(Error::cancelled())
        }
    }
}

async fn apply_profile(ctx: &Ctx, inst: &Arc<Instance>, req: &LaunchRequest, s: &Session) -> Result<()> {
    let Some(target) = req.target.clone() else { return Ok(()) };
    let (c, i, session) = (ctx.clone(), inst.clone(), s.id.clone());
    fsx::blocking(move || match profiles::find(&i, &target) {
        Some(p) => profiles::apply(&c, &i.id, &session, &target, &p.options),
        None => Ok(()),
    })
    .await
}

fn environment(ctx: &Ctx, inst: &Instance, java: &Path) -> Vec<(String, String)> {
    let mut env = hooks::variables(ctx, inst, java);
    for (k, v) in &inst.overrides.env {
        let v = match v {
            Value::String(s) => s.clone(),
            Value::Null => continue,
            other => other.to_string(),
        };
        // An invalid name would make the start fail with a message nobody understands.
        if !k.is_empty() && !k.contains(['=', '\0']) && !v.contains('\0') {
            env.push((k.clone(), v));
        }
    }
    env
}

/// True while the game of this instance runs, started by this launcher or found by it.
pub fn is_running(ctx: &Ctx, instance: &str) -> bool {
    ctx.ext::<Sessions>().active().iter().any(|s| s.instance == instance && s.state().spawned_at.is_some())
}

/// Another launcher process is running this instance.
async fn elsewhere(ctx: &Ctx, instance: &str) -> bool {
    let (c, id) = (ctx.clone(), instance.to_string());
    fsx::blocking(move || Ok(Record::all(&c).iter().any(|r| r.state.instance == id && r.watched_elsewhere() && r.game.alive())))
        .await
        .unwrap_or(false)
}

/// Pick up what an earlier launcher left: games that still run, and options that were never put
/// back. Once per process, by the first call that cares.
async fn recover(ctx: &Ctx) {
    let sessions = ctx.ext::<Sessions>();
    sessions
        .recovered
        .get_or_init(|| async {
            let c = ctx.clone();
            let found = fsx::blocking(move || {
                Ok(Record::all(&c)
                    .into_iter()
                    .filter(|r| !r.watched_elsewhere())
                    .filter(|r| {
                        let alive = r.game.alive();
                        if !alive {
                            if let Err(e) = profiles::restore(&c, &r.state.instance) {
                                tracing::warn!("restoring game options: {e}");
                            }
                            session::clean(&c, &r.state.session);
                        }
                        alive
                    })
                    .collect::<Vec<_>>())
            })
            .await
            .unwrap_or_default();
            for mut r in found {
                tracing::info!(session = %r.state.session, "following a game that was already running");
                let Ok(s) = ctx.ext::<Sessions>().begin(r.state.clone(), true) else { continue };
                r.launcher = ProcId::this();
                let _ = r.save(ctx);
                ctx.events.emit(Event::Game { state: s.state() });
                tokio::spawn(supervise::follow(ctx.clone(), s, Game::Found(r.game), r));
            }
        })
        .await;
}

/// Stop a running game: first the way its close button does, so that it can save, and by force
/// when it does not react within some seconds.
pub fn kill(ctx: &Ctx, session: &str) -> Result<()> {
    stop(ctx, session, false)
}

fn stop(ctx: &Ctx, session: &str, force: bool) -> Result<()> {
    let s = ctx.ext::<Sessions>().get(session).filter(|s| s.active());
    if let Some(s) = s {
        s.set_killed();
        if force {
            s.force.cancel();
        }
        s.stop.cancel();
        return Ok(());
    }
    // Started by another launcher on the same data folder. That one notices the end by itself.
    let r = Record::all(ctx)
        .into_iter()
        .find(|r| r.state.session == session && r.game.alive())
        .ok_or_else(|| Error::not_found("This game is not running"))?;
    std::thread::Builder::new().name("game-stop".into()).spawn(move || supervise::close(r.game, r.lwjgl2, force))?;
    Ok(())
}

/// Stop a game and return when it is gone, so that a command line that ends right after this does not
/// leave half of the work undone.
async fn stop_and_wait(ctx: &Ctx, session: &str, force: bool) -> Result<()> {
    recover(ctx).await;
    let (c, id) = (ctx.clone(), session.to_string());
    fsx::blocking(move || stop(&c, &id, force)).await?;
    let limit = supervise::PATIENCE + std::time::Duration::from_secs(12);
    let gone = tokio::time::timeout(limit, async {
        while running(ctx).await?.iter().any(|g| g.session == session) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Ok(())
    });
    gone.await.unwrap_or_else(|_| Err(Error::external("The game does not close").hint("End it in the task manager of your system.")))
}

pub async fn running(ctx: &Ctx) -> Result<Vec<GameState>> {
    recover(ctx).await;
    let mut all: Vec<GameState> = ctx.ext::<Sessions>().active().iter().map(|s| s.state()).collect();
    let c = ctx.clone();
    let others = fsx::blocking(move || {
        Ok(Record::all(&c).into_iter().filter(|r| r.watched_elsewhere() && r.game.alive()).map(|r| r.state).collect::<Vec<_>>())
    })
    .await?;
    all.extend(others.into_iter().filter(|o| !ctx.ext::<Sessions>().get(&o.session).is_some_and(|s| s.active())));
    all.sort_by_key(|s| s.started_at);
    Ok(all)
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CommandLine {
    /// Java, without the wrapper.
    pub program: PathBuf,
    /// Without the access token and other session data.
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Variables added to the environment.
    pub env: Vec<(String, String)>,
    /// Program and arguments in one line, for reading and sharing.
    pub line: String,
}

fn describe(ctx: &Ctx, inst: &Instance, p: Prepared, account: &LaunchAccount) -> CommandLine {
    let args = p.command.redacted(account);
    let special = [' ', '"', ';', '&', '<', '>'];
    let quote = |a: &str| if a.is_empty() || a.contains(special) { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.to_string() };
    let line = std::iter::once(quote(&p.program.to_string_lossy())).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ");
    CommandLine { cwd: ctx.paths.game_dir(&inst.id), env: environment(ctx, inst, &p.runtime.path), program: p.program, args, line }
}

/// The command of an installed instance, with placeholders instead of an account.
async fn command_line(ctx: &Ctx, instance: &str, target: Option<QuickPlay>) -> Result<CommandLine> {
    let inst = java_instance(ctx, instance)?;
    let plan = install::load_plan(ctx, &inst.id)
        .await?
        .ok_or_else(|| Error::conflict("The instance is not installed yet").hint("Install it first."))?;
    let req = LaunchRequest { instance: inst.id.clone(), target, dry_run: true, ..Default::default() };
    // Nobody's session: this text is made to be shared.
    let nobody = LaunchAccount {
        id: String::new(),
        name: "<name>".into(),
        uuid: "<uuid>".into(),
        access_token: "<redacted>".into(),
        user_type: "msa".into(),
        xuid: "<redacted>".into(),
        client_id: "<redacted>".into(),
        offline: false,
    };
    let s = Session::new(new_state(&inst.id, None, None));
    let p = prepare(ctx, &inst, &plan, &req, &s).await?(&nobody);
    Ok(describe(ctx, &inst, p, &nobody))
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct LaunchPreview {
    pub command: CommandLine,
    pub java: JavaRuntime,
    /// Name of the account that would play.
    pub account: String,
    pub offline: bool,
}

/// Do everything a launch does, account included, except starting the process.
pub async fn preview(ctx: &Ctx, req: LaunchRequest) -> Result<LaunchPreview> {
    let inst = java_instance(ctx, &req.instance)?;
    let req = LaunchRequest { dry_run: true, ..req };
    let s = Session::new(new_state(&inst.id, None, None));
    let plan = ensure_installed(ctx, &inst, &s).await?;
    let wanted = req.account.clone().or(inst.overrides.account.clone());
    let (account, prepared) = tokio::try_join!(pumice_accounts::for_launch(ctx, wanted.as_deref()), prepare(ctx, &inst, &plan, &req, &s))?;
    let p = prepared(&account);
    let java = p.runtime.clone();
    Ok(LaunchPreview { command: describe(ctx, &inst, p, &account), java, account: account.name.clone(), offline: account.offline })
}

fn java_instance(ctx: &Ctx, instance: &str) -> Result<Arc<Instance>> {
    let inst = ctx.instances.find(instance)?;
    if inst.game == GameKind::Horizon {
        return Err(Error::unsupported("Rust Edition is not started with a Java command"));
    }
    Ok(inst)
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KillParams {
    pub session: String,
    /// End it at once, without giving it time to save.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LogParams {
    pub session: String,
    /// `next` of the previous answer. Everything still in memory by default.
    #[serde(default)]
    pub after: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CommandParams {
    pub instance: String,
    #[serde(default)]
    pub target: Option<QuickPlay>,
}

pub fn register(r: &mut Registry) {
    r.add(
        "game.launch",
        Scope::GameLaunch,
        "Start an instance, optionally into a world or a server. Installs it first when needed.",
        |ctx, p: LaunchRequest| async move { launch(&ctx, p).await },
    );
    r.add(
        "game.kill",
        Scope::GameLaunch,
        "Close a running game. It gets some seconds to save before it is ended by force.",
        |ctx, p: KillParams| async move { stop_and_wait(&ctx, &p.session, p.force).await.map(|()| Ok_::Yes) },
    );
    r.add(
        "game.running",
        Scope::GameLogs,
        "List running games, also those started by an earlier launcher.",
        |ctx, _: NoParams| async move { running(&ctx).await },
    );
    r.add(
        "game.log",
        Scope::GameLogs,
        "Recent output of a game, from memory. Ask again with `next` to get only new lines.",
        |ctx, p: LogParams| async move {
            let s = ctx.ext::<Sessions>().get(&p.session).ok_or_else(|| {
                Error::not_found("The output of this run is no longer in memory")
                    .hint("The full log is in the logs folder of the instance.")
            })?;
            Ok::<LogPage, Error>(s.log(p.after.unwrap_or(0)))
        },
    );
    r.add(
        "game.command",
        Scope::InstancesRead,
        "The command that starts an instance, without session data, for reading and bug reports.",
        |ctx, p: CommandParams| async move { command_line(&ctx, &p.instance, p.target).await },
    );
    r.add(
        "game.launchCommand",
        Scope::GameLaunch,
        "Prepare a launch completely, account included, and return the command without session data instead of starting it.",
        |ctx, p: LaunchRequest| async move { preview(&ctx, p).await },
    );
}
