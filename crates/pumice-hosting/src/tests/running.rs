//! Start and stop with a program that behaves like a server: this test executable itself.

use super::{app, free_port, server};
use crate::live::{self, Live};
use crate::model::*;
use crate::process::{self, Program, Stand};
use crate::{backup, eula, players, store};
use pumice_base::prelude::*;
use pumice_base::tasks::TaskState;
use std::io::{BufRead, Write};
use std::time::Duration;

const MODE: &str = "PUMICE_FAKE_SERVER";

/// Does nothing in a normal test run.
#[test]
fn fake_server() {
    let Ok(mode) = std::env::var(MODE) else { return };
    let say = |s: &str| {
        let mut o = std::io::stdout();
        let _ = writeln!(o, "[12:00:00] [Server thread/INFO]: {s}");
        let _ = o.flush();
    };
    say("Starting minecraft server version 1.21.4");
    match mode.as_str() {
        "crash" => {
            say("java.lang.OutOfMemoryError: Java heap space");
            std::process::exit(1);
        }
        // Needs a library, and has a mod that only works in the game.
        "mods" => {
            let there = |f: &str| std::path::Path::new("mods").join(f).exists();
            let fail = |t: &str| {
                std::fs::create_dir_all("logs").unwrap();
                std::fs::write("logs/latest.log", format!("[12:00:00] [main/ERROR]: {t}\n")).unwrap();
                say(t);
                std::process::exit(1);
            };
            if there("chests.jar") && !there("lib.jar") {
                fail("Mod 'Chests' (chests) 1.0 requires any version of guesslib, which is missing!");
            }
            if there("hud.jar") {
                fail(
                    "Mixin apply for mod hud failed hud.mixins.json:ScreenMixin from mod hud -> net.minecraft.class_310: java.lang.RuntimeException Cannot load class net.minecraft.class_310 in environment type SERVER",
                );
            }
        }
        "port" => {
            say("**** FAILED TO BIND TO PORT!");
            std::process::exit(0);
        }
        _ => {}
    }
    std::thread::sleep(Duration::from_millis(120));
    say("Done (0.120s)! For help, type \"help\"");
    let mut saving = true;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        match line.as_str() {
            "stop" if mode == "stubborn" => {}
            "stop" => {
                say("Stopping the server");
                std::process::exit(0);
            }
            "save-off" => saving = false,
            "save-on" => saving = true,
            "save-all flush" => {
                std::fs::write("world/saved.txt", if saving { "wrong" } else { "quiet" }).unwrap();
                say("Saved the game");
            }
            "die" => std::process::exit(3),
            "tick query" => {
                say("The game is running normally");
                say("Average time per tick: 2.5ms (Target: 50.0ms)");
            }
            other => match other.strip_prefix("echo ") {
                Some(t) => say(t),
                None => say("Unknown command"),
            },
        }
    }
    // Without its input this program has no reason to live.
    std::process::exit(0);
}

fn stand(ctx: &Ctx, mode: &str) {
    *ctx.ext::<Stand>().0.lock() = Some(Program {
        path: std::env::current_exe().unwrap(),
        args: ["--exact", "tests::running::fake_server", "--nocapture"].map(String::from).to_vec(),
        env: vec![(MODE.into(), mode.into())],
    });
}

async fn wait_for(live: &Live, what: &str, ok: impl Fn(&HostStatus) -> bool) -> HostStatus {
    for _ in 0..400 {
        let s = live.status();
        if ok(&s) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{what} did not happen: {:?}", live.status());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_life() {
    let (_d, ctx) = app();
    let s = server(&ctx, "a", Software::Vanilla);
    let dir = store::dir(&ctx, "a");
    std::fs::create_dir_all(dir.join("world")).unwrap();
    std::fs::write(dir.join("world/level.dat"), b"v1").unwrap();
    std::fs::write(dir.join("server.jar"), b"big").unwrap();
    stand(&ctx, "normal");
    let mut events = ctx.events.subscribe();

    let t = process::start(&ctx, "My a").await.unwrap();
    assert_eq!(process::start(&ctx, "a").await.unwrap_err().code, ErrorCode::Conflict, "two clicks, one server");
    let st = ctx.tasks.wait_ok(&t.id).await.unwrap();
    assert_eq!(st["phase"], "running");
    let live = live::of(&ctx, "a");
    assert!(live.status().startup_ms.unwrap() >= 120);
    assert_eq!(
        crate::properties::Properties::load(&dir.join("server.properties")).unwrap().get("server-port"),
        Some(s.port.to_string().as_str())
    );

    process::command(&ctx, "a", "/echo UUID of player Steve is 069a79f4-44e9-4726-a5be-fca90e38aaf5").await.unwrap();
    process::command(&ctx, "a", "echo Steve joined the game").await.unwrap();
    let st = wait_for(&live, "the player", |s| s.players.len() == 1).await;
    assert_eq!(st.players[0].uuid.as_deref(), Some("069a79f4-44e9-4726-a5be-fca90e38aaf5"));
    assert!(process::command(&ctx, "a", "say hi\nop Eve").await.is_err(), "one line only");

    // Tick times are measured without a trace in the log.
    process::status(&ctx, "a", true).await.unwrap();
    let st = wait_for(&live, "the tick time", |s| s.ticks.is_some()).await;
    assert_eq!((st.ticks.unwrap().mspt, st.ticks.unwrap().tps), (Some(2.5), Some(20.0)));
    let (lines, next) = live.lines(0, 100);
    assert!(!lines.iter().any(|l| l.msg.contains("per tick")) && lines.iter().any(|l| l.msg == "> echo Steve joined the game"));
    assert!(live.lines(next, 100).0.is_empty());

    // A backup while running: the world is saved and quiet, then goes on.
    let t = backup::spawn(&ctx, &s, backup::HostBackupReason::Manual, Some(" first ".into())).unwrap();
    let b = ctx.tasks.wait_ok(&t.id).await.unwrap();
    assert_eq!(b["label"], "first");
    let mut z = pumice_base::zipx::open(&backup::dir(&ctx, "a").join(format!("{}.zip", b["id"].as_str().unwrap()))).unwrap();
    assert_eq!(pumice_base::zipx::read_entry(&mut z, "world/saved.txt").unwrap().unwrap(), b"quiet");
    assert!(pumice_base::zipx::read_entry(&mut z, "server.jar").unwrap().is_none(), "can be downloaded again");

    // Settings of a running server wait.
    crate::create::set_properties(&ctx, &s, [("motd".to_string(), Some("New".to_string()))].into()).await.unwrap();
    std::fs::write(dir.join("server.properties"), "motd=Old\n").unwrap();

    let t = process::stop(&ctx, "a").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    let st = live.status();
    assert_eq!((st.phase, st.pid, st.players.len()), (ServerPhase::Stopped, None, 0));
    assert!(st.failure.is_none());
    assert_eq!(std::fs::read_to_string(dir.join("server.properties")).unwrap(), "motd=New\n");
    assert!(!dir.join("run.json").exists());
    assert_eq!(store::get(&ctx, "a").unwrap().startups.len(), 1);
    assert_eq!(process::command(&ctx, "a", "list").await.unwrap_err().code, ErrorCode::Conflict);

    let (mut ready, mut joined, mut logged) = (false, false, false);
    while let Ok(e) = events.try_recv() {
        if let Event::Custom { topic, payload } = e {
            ready |= topic == "server:a" && payload["type"] == "ready";
            joined |= topic == "server:a" && payload["type"] == "player_joined" && payload["online"] == 1;
            logged |= topic == "serverLog:a" && !payload["lines"].as_array().unwrap().is_empty();
        }
    }
    assert!(ready && joined && logged);

    // Going back in time, and back again.
    std::fs::write(dir.join("world/level.dat"), b"v2").unwrap();
    std::fs::write(dir.join("world/extra"), b"x").unwrap();
    let r = backup::restore(&ctx, "a", b["id"].as_str().unwrap(), &TaskCtx::silent()).await.unwrap();
    assert_eq!(std::fs::read(dir.join("world/level.dat")).unwrap(), b"v1");
    assert!(!dir.join("world/extra").exists() && dir.join("server.jar").exists());
    backup::restore(&ctx, "a", &r.previous.id, &TaskCtx::silent()).await.unwrap();
    assert_eq!(std::fs::read(dir.join("world/level.dat")).unwrap(), b"v2");
    assert!(dir.join("world/extra").exists());
    assert_eq!(backup::list(&ctx, "a").len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn crashes_are_explained_and_limited() {
    let (_d, ctx) = app();
    server(&ctx, "c", Software::Vanilla);
    store::update(&ctx, "c", |s| s.auto_restart = true).unwrap();
    stand(&ctx, "crash");
    let t = process::start(&ctx, "c").await.unwrap();
    let t = ctx.tasks.wait(&t.id).await.unwrap();
    assert_eq!(t.state, TaskState::Failed);
    assert_eq!(t.error.unwrap().details.unwrap()["failure"]["code"], "out_of_memory");
    let live = live::of(&ctx, "c");
    assert!(live.status().restart_at.is_some());
    // The new try works, and a clean stop after it is not a crash.
    stand(&ctx, "normal");
    wait_for(&live, "the restart", |s| s.phase == ServerPhase::Running).await;
    process::command(&ctx, "c", "die").await.unwrap();
    let st = wait_for(&live, "the crash", |s| s.phase == ServerPhase::Crashed).await;
    assert_eq!(st.failure.unwrap().code, FailureCode::Unknown);
    assert!(live.lines(0, 1000).0.iter().any(|l| l.msg == "The server ended with exit code 3."));
    assert!(st.restart_at.is_some());
    // Stopping by hand cancels the next try.
    let t = process::stop(&ctx, "c").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    assert!(live.status().restart_at.is_none());

    // What would only fail again is not tried again.
    stand(&ctx, "port");
    let t = process::start(&ctx, "c").await.unwrap();
    ctx.tasks.wait(&t.id).await.unwrap();
    let st = live.status();
    assert_eq!((st.phase, st.failure.unwrap().code, st.restart_at), (ServerPhase::Crashed, FailureCode::PortInUse, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_does_not_listen_is_ended() {
    let (_d, ctx) = app();
    server(&ctx, "b", Software::Vanilla);
    stand(&ctx, "stubborn");
    let t = process::start(&ctx, "b").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    let live = live::of(&ctx, "b");
    let pid = live.status().pid.unwrap();
    process::stop_and_wait(&ctx, &live, Duration::from_millis(300)).await.unwrap();
    assert_eq!(live.phase(), ServerPhase::Stopped);
    let mut sys = sysinfo::System::new().unwrap();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sysinfo::Pid::from_u32(pid)]), true);
    assert!(sys.process(sysinfo::Pid::from_u32(pid)).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_starts_without_consent_or_a_port() {
    let (_d, ctx) = app();
    let s = server(&ctx, "e", Software::Vanilla);
    let dir = store::dir(&ctx, "e");
    stand(&ctx, "normal");
    let p = crate::create::CreateServerParams { name: "x".into(), mc_version: Some("1.21.4".into()), ..Default::default() };
    let e = crate::create::create(&ctx, p).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied);
    assert!(e.hint.unwrap().contains(eula::LINK));
    assert_eq!(store::list(&ctx).len(), 1, "nothing was made");

    std::fs::write(dir.join("eula.txt"), "eula=false\n").unwrap();
    let fail = async |ctx: &Ctx| {
        let t = process::start(ctx, "e").await.unwrap();
        ctx.tasks.wait(&t.id).await.unwrap().error.unwrap()
    };
    assert_eq!(fail(&ctx).await.details.unwrap()["failure"]["fix"]["method"], "hosting.acceptEula");
    assert_eq!(std::fs::read_to_string(dir.join("eula.txt")).unwrap(), "eula=false\n");
    eula::accept(&dir).unwrap();

    let taken = std::net::TcpListener::bind(("127.0.0.1", s.port)).unwrap();
    let e = fail(&ctx).await;
    assert_eq!(e.details.unwrap()["failure"]["code"], "port_in_use");
    if cfg!(windows) {
        assert!(e.message.contains("pumice_hosting"), "names the program: {}", e.message);
    }
    drop(taken);

    // Edited by hand: the file counts.
    let port = free_port();
    std::fs::write(dir.join("server.properties"), format!("server-port={port}\n")).unwrap();
    std::fs::create_dir_all(dir.join("world")).unwrap();
    let lock = std::fs::File::create(dir.join("world/session.lock")).unwrap();
    if cfg!(windows) {
        lock.lock().unwrap();
        assert_eq!(fail(&ctx).await.details.unwrap()["failure"]["code"], "world_in_use");
        assert_eq!(store::get(&ctx, "e").unwrap().port, port);
        lock.unlock().unwrap();
    }
    drop(lock);
}

/// The launcher ends, the server goes on, and the next launcher finds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_of_an_earlier_session_is_found() {
    let (d, ctx) = app();
    server(&ctx, "k", Software::Vanilla);
    let dir = store::dir(&ctx, "k");
    stand(&ctx, "normal");
    let t = process::start(&ctx, "k").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    // The real server writes this file itself.
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    std::fs::write(
        dir.join("logs/latest.log"),
        "[12:00:00] [Server thread/INFO]: Done (1.0s)! For help\n[12:00:01] [Server thread/INFO]: Steve joined the game\n[12:00:01] [Server thread/INFO]: Alex joined the game\n[12:00:01] [Server thread/INFO]: Alex left the game\n",
    )
    .unwrap();

    let next = App::for_tests(d.path());
    let s = store::get(&next, "k").unwrap();
    process::attach(&next, &s).await;
    let live = live::of(&next, "k");
    let st = live.status();
    assert!(st.reattached && st.phase == ServerPhase::Running);
    assert_eq!(st.players.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Steve"]);
    assert_eq!(process::start(&next, "k").await.unwrap_err().code, ErrorCode::Conflict);
    process::kill(&next, "k").await.unwrap();
    assert_eq!(live.phase(), ServerPhase::Stopped);

    // A stale note about a process that is gone, or whose number was used again.
    std::fs::write(
        dir.join("run.json"),
        format!(r#"{{"pid":{},"started":5,"startedAt":5000,"port":1,"remote":null}}"#, std::process::id()),
    )
    .unwrap();
    process::attach(&next, &s).await;
    assert!(!live.is_active() && !dir.join("run.json").exists());
}

#[tokio::test]
async fn player_lists_of_a_stopped_server() {
    use players::PlayerAction::*;
    let (_d, ctx) = app();
    let s = server(&ctx, "p", Software::Paper);
    let dir = store::dir(&ctx, "p");
    std::fs::write(dir.join("server.properties"), "online-mode=false\n").unwrap();
    std::fs::write(dir.join("usercache.json"), r#"[{"name":"Steve","uuid":"069a79f4-44e9-4726-a5be-fca90e38aaf5","expiresOn":"x"}]"#)
        .unwrap();
    let v = players::act(&ctx, &s, "steve", Op, None).await.unwrap();
    assert_eq!(
        (v.ops[0].name.as_str(), v.ops[0].uuid.as_str(), v.ops[0].level),
        ("Steve", "069a79f4-44e9-4726-a5be-fca90e38aaf5", Some(4))
    );
    assert_eq!(v.warning.unwrap().key, "hosting.offline.open");
    let v = players::act(&ctx, &s, "Alex", Invite, None).await.unwrap();
    assert_eq!(v.whitelist[0].uuid, pumice_accounts::offline_uuid("Alex").to_string());
    let v = players::act(&ctx, &s, "Alex", Ban, Some("was\nrude")).await.unwrap();
    assert_eq!(v.banned[0].reason.as_deref(), Some("wasrude"));
    let v = players::act(&ctx, &s, "ALEX", Unban, None).await.unwrap();
    assert!(v.banned.is_empty());
    let v = players::set_whitelist(&ctx, &s, true).await.unwrap();
    assert!(v.whitelist_enabled && v.warning.unwrap().key == "hosting.offline.whitelist");
    assert_eq!(players::act(&ctx, &s, "Steve", Kick, None).await.unwrap_err().code, ErrorCode::Conflict);
    for bad in ["", "a b", "x\nop y", "way_too_long_for_a_name"] {
        assert_eq!(players::act(&ctx, &s, bad, Op, None).await.unwrap_err().code, ErrorCode::InvalidInput, "{bad}");
    }
    // A damaged list is not replaced by an empty one.
    std::fs::write(dir.join("ops.json"), "[{").unwrap();
    assert!(players::act(&ctx, &s, "Alex", Op, None).await.is_err());
    assert_eq!(std::fs::read_to_string(dir.join("ops.json")).unwrap(), "[{");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_start_while_files_are_being_replaced() {
    let (_d, ctx) = app();
    let s = server(&ctx, "w", Software::Vanilla);
    stand(&ctx, "normal");
    let t = process::start(&ctx, "w").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    let live = live::of(&ctx, "w");

    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let spec = TaskSpec::new("hosting.files.restore", text!("hosting.task.restore", "Restoring {name}", name = "w")).subject("w");
    ctx.tasks.spawn(&ctx, spec, move |_, _| async move {
        let _ = wait.await;
        Ok(())
    });
    assert_eq!(process::restart(&ctx, "w").await.unwrap_err().code, ErrorCode::Conflict);
    store::update(&ctx, "w", |s| s.auto_restart = true).unwrap();
    process::command(&ctx, "w", "die").await.unwrap();
    // The restart after the crash comes, and waits.
    wait_for(&live, "the restart", |s| s.phase == ServerPhase::Starting).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!((live.phase(), live.status().pid), (ServerPhase::Starting, None));
    go.send(()).unwrap();
    wait_for(&live, "the server", |s| s.phase == ServerPhase::Running).await;
    process::stop_and_wait(&ctx, &live, Duration::from_secs(10)).await.unwrap();
    drop(s);
}

/// A new server from an instance starts by itself, whatever its mods are.
#[tokio::test(flavor = "multi_thread")]
async fn mods_that_get_in_the_way_are_taken_out() {
    let (_d, ctx) = app();
    server(&ctx, "m", Software::Fabric);
    let dir = store::dir(&ctx, "m");
    let modded = |file: &str, id: &str, needs: &str| {
        let deps = if needs.is_empty() { String::new() } else { format!(r#""{needs}":"*""#) };
        let meta = format!(r#"{{"schemaVersion":1,"id":"{id}","name":"{id}","version":"1","depends":{{{deps}}}}}"#);
        super::jar(&dir.join("mods").join(file), &[("fabric.mod.json", &meta)]);
    };
    modded("chests.jar", "chests", "guesslib");
    modded("hud.jar", "hud", "");
    modded("hudaddon.jar", "hudaddon", "hud");
    modded("lib.jar.disabled", "guesslib", "");
    let s = store::get(&ctx, "m").unwrap();
    crate::content::list(&ctx, &s).await.unwrap();
    let guess = TakenOut { at: 1, reason: text!("hosting.mod.library", "x"), by_start: false };
    store::update(&ctx, "m", |s| {
        s.proving = true;
        s.auto_restart = true;
        s.taken_out.insert("mods/lib.jar".into(), guess);
    })
    .unwrap();
    stand(&ctx, "mods");
    let t = process::start(&ctx, "m").await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    let s = store::get(&ctx, "m").unwrap();
    let said: Vec<String> = live::of(&ctx, "m").lines(0, 1000).0.into_iter().map(|l| l.msg).collect();
    assert!(!s.proving);
    let on: Vec<&str> = s.content.iter().filter(|e| e.enabled).map(|e| e.path.as_str()).collect();
    assert_eq!(on, ["mods/chests.jar", "mods/lib.jar"], "{said:#?}");
    let out: Vec<(&str, bool)> = s.taken_out.iter().map(|(p, t)| (p.as_str(), t.by_start)).collect();
    assert_eq!(out, [("mods/hud.jar", true), ("mods/hudaddon.jar", true)]);
    assert!(dir.join("mods/hud.jar.disabled").is_file(), "nothing is deleted");
    let live = live::of(&ctx, "m");
    process::stop_and_wait(&ctx, &live, Duration::from_secs(10)).await.unwrap();

    // Undone by the user: it stays, and the failure is explained instead.
    crate::content::toggle(&ctx, &s, vec!["mods/hud.jar".into()], true).await.unwrap();
    let t = process::start(&ctx, "m").await.unwrap();
    assert_eq!(ctx.tasks.wait(&t.id).await.unwrap().state, TaskState::Failed);
    let s = store::get(&ctx, "m").unwrap();
    let a = crate::crash::explain(&ctx, &s).unwrap();
    assert_eq!(a.diagnoses[0].title.en, "hud only works in the game, not on a server");
    process::stop_and_wait(&ctx, &live, Duration::from_secs(10)).await.unwrap();
}
