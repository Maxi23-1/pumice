//! Install and start real versions of the game, to check what no unit test can.
//!
//! ```text
//! PUMICE_HOME=C:/pumice-live/home cargo run -p pumice-game --example live -- launch 26.4.1 fabric
//! ```
//!
//! Commands:
//!
//! - `install <version> [loader[:version]]`
//! - `launch <version> [loader[:version]] [seconds]`: also waits for the menu and closes the game.
//!   `LIVE_STAY` is the number of seconds it stays open after the menu was detected.
//! - `detach <version> [loader[:version]]`: starts the game and leaves it alone.
//! - `server <version> [loader[:version]]`: installs a server and starts it up to the EULA.
//! - `java [major]`
//! - `call <method> <json>`
//!
//! Uses its own data folder and an offline account.

use pumice_accounts::LaunchAccount;
use pumice_base::events::{Event, GamePhase};
use pumice_base::instance::{Instance, Loader, LoaderKind};
use pumice_base::paths::Paths;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_base::tasks::TaskSpec;
use pumice_game::{java, launch, loaders, meta};
use std::io::Write;
use std::time::{Duration, Instant};

type Any = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() -> std::result::Result<(), Any> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()))
        .with_writer(std::io::stderr)
        .init();
    if std::env::var_os("PUMICE_HOME").is_none() {
        return Err("set PUMICE_HOME to a scratch folder".into());
    }
    let ctx = App::new(Paths::resolve(None))?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0) {
        Some("java") => {
            if let Some(major) = arg(1) {
                let t = Instant::now();
                let rt = java::ensure(&ctx, major.parse()?, &TaskCtx::silent()).await?;
                say(&format!("{} in {:?}", serde_json::to_string(&rt)?, t.elapsed()));
            }
            for r in java::list(&ctx, true).await? {
                say(&format!("{:>3} {:<14} {:<6} {:<28} {}", r.major, r.version, r.arch, r.vendor, r.path.display()));
            }
        }
        Some("call") => {
            let mut r = Registry::default();
            pumice_game::register(&mut r);
            let v = r.call(&ctx, arg(1).ok_or("method?")?, serde_json::from_str(arg(2).unwrap_or("{}"))?).await?;
            if let Some(id) = v.get("id").and_then(Value::as_str).filter(|_| v.get("kind").is_some() && v.get("state").is_some()) {
                say(&serde_json::to_string_pretty(&ctx.tasks.wait(id).await?)?);
            } else {
                say(&serde_json::to_string_pretty(&v)?);
            }
        }
        // Leaves the game behind, to see whether the next launcher process finds it.
        Some("detach") => {
            let inst = instance(&ctx, arg(1).ok_or("version?")?, arg(2)).await?;
            install(&ctx, &inst).await?;
            let state = launch::launch_as(&ctx, launch::LaunchRequest { instance: inst, ..Default::default() }, Some(account())).await?;
            say(&format!("pid {:?} session {}", state.pid, state.session));
        }
        Some(cmd @ ("install" | "launch")) => {
            let inst = instance(&ctx, arg(1).ok_or("version?")?, arg(2).filter(|a| a.parse::<u64>().is_err())).await?;
            install(&ctx, &inst).await?;
            if cmd == "launch" {
                let secs = args.last().and_then(|a| a.parse().ok()).unwrap_or(120);
                play(&ctx, &inst, secs).await?;
            }
        }
        Some("server") => server(&ctx, arg(1).ok_or("version?")?, arg(2)).await?,
        _ => return Err("install, launch, server, java or call".into()),
    }
    Ok(())
}

fn say(s: &str) {
    let _ = writeln!(std::io::stdout(), "{s}");
}

async fn instance(ctx: &Ctx, version: &str, loader: Option<&str>) -> std::result::Result<String, Any> {
    let mc = meta::manifest(ctx).await?.resolve(version)?.id.clone();
    let loader = pick(ctx, &mc, loader).await?;
    let id = fsx::slug(&format!("{}-{mc}", loader.as_ref().map_or("vanilla", |l| l.kind.as_str())));
    if ctx.instances.get(&id).is_err() {
        let mut i = Instance::new(id.clone(), id.clone(), mc, loader);
        // Other work is running on the machine this is used on.
        i.overrides.memory = Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 2048 });
        (i.overrides.width, i.overrides.height, i.overrides.fullscreen) = (Some(854), Some(480), Some(false));
        ctx.instances.create(i)?;
    }
    Ok(id)
}

async fn pick(ctx: &Ctx, mc: &str, loader: Option<&str>) -> std::result::Result<Option<Loader>, Any> {
    let Some(l) = loader else { return Ok(None) };
    let (kind, v) = l.split_once(':').unwrap_or((l, ""));
    let kind = LoaderKind::parse(kind).ok_or("unknown loader")?;
    Ok(Some(Loader { kind, version: loaders::resolve(ctx, kind, mc, v).await? }))
}

/// Install a server and start it. The EULA is for the user to accept, so it stops at that point, which
/// is late enough to show that all of its files work together.
async fn server(ctx: &Ctx, version: &str, loader: Option<&str>) -> std::result::Result<(), Any> {
    let mc = meta::manifest(ctx).await?.resolve(version)?.id.clone();
    let loader = pick(ctx, &mc, loader).await?;
    let name = format!("{}-{mc}", loader.as_ref().map_or("vanilla", |l| l.kind.as_str()));
    let dir = ctx.paths.root().join("servers").join(&name);
    let t = Instant::now();
    let args = pumice_game::install::install_server(ctx, &dir, &mc, loader.as_ref(), &TaskCtx::silent()).await?;
    say(&format!("server {name} installed in {:.1} s: java {}", t.elapsed().as_secs_f64(), args.join(" ")));
    let rt = java::ensure(ctx, meta::required_java(ctx, &mc).await?, &TaskCtx::silent()).await?;
    let t = Instant::now();
    let mut cmd = tokio::process::Command::new(&rt.path);
    cmd.args(["-Xms256m", "-Xmx1024m"]).args(&args).current_dir(&dir).stdin(std::process::Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(90), cmd.output()).await.map_err(|_| "the server did not stop at the EULA")??;
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    let reached = text.lines().find(|l| l.to_ascii_lowercase().contains("agree to the eula"));
    say(&format!(
        "server {name} ended with {:?} after {:.1} s: {}",
        out.status.code(),
        t.elapsed().as_secs_f64(),
        reached.unwrap_or("NO EULA LINE")
    ));
    if reached.is_none() {
        say(&text.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
    }
    Ok(())
}

async fn install(ctx: &Ctx, id: &str) -> std::result::Result<(), Any> {
    let t = Instant::now();
    let i = id.to_string();
    let task = ctx.tasks.spawn(ctx, TaskSpec::new("instance.install", Text::raw("live")), move |ctx, t| async move {
        pumice_game::install::install(&ctx, &i, false, &t).await
    });
    let mut last = String::new();
    loop {
        tokio::select! {
            r = ctx.tasks.wait_ok(&task.id) => { r?; break }
            _ = tokio::time::sleep(Duration::from_secs(2)) => {
                let i = ctx.tasks.get(&task.id)?;
                let line = format!("{:>3.0}% {} {} MB/s", i.progress.unwrap_or(0.0) * 100.0, i.stage.map(|s| s.en).unwrap_or_default(), i.bytes_per_sec >> 20);
                if line != last {
                    say(&line);
                    last = line;
                }
            }
        }
    }
    say(&format!("installed {id} in {:.1} s", t.elapsed().as_secs_f64()));
    Ok(())
}

fn account() -> LaunchAccount {
    LaunchAccount {
        id: "test".into(),
        name: "PumiceTest".into(),
        uuid: "7d5b4a3e-0000-3000-8000-0000000000aa".into(),
        access_token: "0".into(),
        user_type: "legacy".into(),
        xuid: String::new(),
        client_id: String::new(),
        offline: true,
    }
}

async fn play(ctx: &Ctx, id: &str, secs: u64) -> std::result::Result<(), Any> {
    let mut sys = sysinfo::System::new()?;
    sys.refresh_memory();
    let free = sys.available_memory() >> 20;
    if free < 2500 {
        say(&format!("SKIPPED {id}: only {free} MB of memory are free"));
        return Ok(());
    }
    let mut events = ctx.events.subscribe();
    let t = Instant::now();
    let req = launch::LaunchRequest { instance: id.into(), ..Default::default() };
    let state = launch::launch_as(ctx, req, Some(account())).await?;
    let overhead = t.elapsed();
    say(&format!("overhead {:.1} ms, pid {:?}, session {}", overhead.as_secs_f64() * 1000.0, state.pid, state.session));

    let log = ctx.paths.root().join(format!("{id}.console.txt"));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&log)?);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    let (mut ready, mut asked, mut peak, mut heap) = (None, false, 0, 0);
    let end = loop {
        let e = tokio::select! {
            e = events.recv() => e,
            _ = tokio::time::sleep_until(deadline), if !asked => {
                say("no sign of the menu in time");
                asked = true;
                launch::kill(ctx, &state.session)?;
                continue;
            }
        };
        match e {
            Ok(Event::GameLog { lines, .. }) => {
                for l in lines.iter() {
                    writeln!(out, "{} {:?} [{}] {}", l.t - state.spawned_at.unwrap_or(0), l.level, l.src.as_deref().unwrap_or("-"), l.msg)?;
                }
            }
            Ok(Event::GameMetrics { rss, heap_used, .. }) => {
                peak = peak.max(rss >> 20);
                heap = heap.max(heap_used.unwrap_or(0) >> 20);
            }
            Ok(Event::Game { state: s }) => match s.phase {
                GamePhase::Running if ready.is_none() => {
                    ready = s.ready_at;
                    let ms = s.ready_at.unwrap_or(0) - s.spawned_at.unwrap_or(0);
                    say(&format!("READY {id} after {:.2} s", ms as f64 / 1000.0));
                    // Long enough to see that it stays up.
                    let stay = std::env::var("LIVE_STAY").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
                    let (c, session) = (ctx.clone(), state.session.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(stay)).await;
                        let _ = launch::kill(&c, &session);
                    });
                    asked = true;
                }
                GamePhase::Exited | GamePhase::Crashed => break s,
                _ => {}
            },
            Ok(_) => {}
            Err(e) => say(&format!("events: {e}")),
        }
    };
    say(&format!(
        "{:?} code {:?} killed {} crash {:?} peak {peak} MB heap {heap} MB, log {}",
        end.phase,
        end.exit_code,
        end.killed,
        end.crash_report,
        log.display()
    ));
    Ok(())
}
