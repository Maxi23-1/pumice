//! Real servers from the internet. Run with `PUMICE_HOME` set to a folder that may be deleted:
//! `cargo test -p pumice-hosting -- --ignored live_`.

use crate::content;
use crate::create::CreateServerParams;
use crate::live;
use crate::model::*;
use crate::{create, process, software, store};
use pumice_base::paths::Paths;
use pumice_base::prelude::*;
use std::time::{Duration, Instant};

fn home(name: &str) -> Ctx {
    let root = std::env::var_os("PUMICE_HOME").map(PathBuf::from).expect("set PUMICE_HOME");
    App::new(Paths::at(root.join(name))).unwrap()
}

/// One server at a time, however the tests are started: each takes a gigabyte or more.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Settings of every server made here. Only this computer may connect, so that no firewall asks.
fn at_home() -> std::collections::BTreeMap<String, Option<String>> {
    [("view-distance", "4"), ("server-ip", "127.0.0.1")].map(|(k, v)| (k.to_string(), Some(v.to_string()))).into()
}

macro_rules! note {
    ($($t:tt)*) => { eprintln!($($t)*) };
}

async fn whole_life(ctx: &Ctx, kind: Software, project: &str) {
    let _turn = TURN.lock().await;
    let versions = software::versions(ctx, kind).await.unwrap();
    let mc = versions.iter().find(|v| v.recommended).unwrap().id.clone();
    let t = Instant::now();
    let p = CreateServerParams {
        name: format!("Live {}", kind.name()),
        software: Some(kind),
        mc_version: Some(mc.clone()),
        memory_mb: Some(1024),
        accept_eula: true,
        ..Default::default()
    };
    let id = create::create(ctx, p).await.unwrap().id;
    let made = ctx.tasks.wait_ok(&id).await.unwrap();
    let id = made["server"].as_str().unwrap().to_string();
    note!("{} {mc}: created in {:?}", kind.name(), t.elapsed());
    crate::create::set_properties(ctx, &store::get(ctx, &id).unwrap(), at_home()).await.unwrap();

    let mut r = Registry::default();
    crate::register(&mut r);
    let task = async |name: &str, p: Value| {
        let t = r.call(ctx, name, p).await.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        ctx.tasks.wait_ok(t["id"].as_str().unwrap()).await.unwrap_or_else(|e| panic!("{name}: {e:?}\n{}", tail(ctx, &id)))
    };
    let change =
        task("hosting.content.install", json!({ "server": id, "picks": [{ "provider": "modrinth", "projectId": project }] })).await;
    note!(
        "installed {}",
        change["installed"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect::<Vec<_>>().join(", ")
    );

    let t = Instant::now();
    task("hosting.start", json!({ "server": id })).await;
    let live = live::of(ctx, &id);
    note!("first start {:?}, status {:?}", t.elapsed(), live.status());
    let port = store::get(ctx, &id).unwrap().port;
    let ping = pumice_worlds::servers::ping::ping(&format!("127.0.0.1:{port}"), None).await.unwrap();
    assert!(ping.online, "{ping:?}");
    note!("ping {:?} ms, {:?}", ping.latency_ms, ping.version);
    r.call(ctx, "hosting.status", json!({ "server": id, "measure": true })).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let st = process::status(ctx, &id, false).await.unwrap();
    note!("ticks {:?}, cpu {:?}, memory {:?} MB", st.ticks, st.cpu, st.memory.map(|m| m >> 20));
    assert!(st.ticks.is_some(), "{}", tail(ctx, &id));

    let t = Instant::now();
    let b = task("hosting.backup", json!({ "server": id })).await;
    note!("backup while running {:?}, {} KB, skipped {}", t.elapsed(), b["size"].as_u64().unwrap() >> 10, b["skipped"]);
    let t = Instant::now();
    task("hosting.stop", json!({ "server": id })).await;
    note!("stopped in {:?}", t.elapsed());
    assert_eq!((live.phase(), live.status().failure.is_some()), (ServerPhase::Stopped, false));
    let log = std::fs::read_to_string(store::dir(ctx, &id).join("logs/latest.log")).unwrap();
    assert!(log.contains("Saving worlds") || log.contains("All dimensions are saved"), "{log}");

    let t = Instant::now();
    task("hosting.start", json!({ "server": id })).await;
    note!("second start {:?}", t.elapsed());
    crate::shutdown(ctx).await;
    assert_eq!(live.phase(), ServerPhase::Stopped);
    if kind == Software::Fabric {
        outlives_the_launcher(ctx, &id).await;
    }
    task("hosting.restoreBackup", json!({ "server": id, "backup": b["id"] })).await;
    let s = store::get(ctx, &id).unwrap();
    assert!(!content::list(ctx, &s).await.unwrap().is_empty());
    let props = std::fs::read_to_string(store::dir(ctx, &id).join("server.properties")).unwrap();
    let unknown: Vec<&str> =
        props.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('=').next()).filter(|k| !crate::schema::is_known(k)).collect();
    note!("properties without a description: {unknown:?}");
    note!(
        "schema keys the server does not write: {:?}",
        crate::schema::for_version(&mc).iter().filter(|p| !props.contains(&format!("{}=", p.key))).map(|p| &p.key).collect::<Vec<_>>()
    );
}

/// Kept running, found by the next session, and controlled through the remote console.
async fn outlives_the_launcher(ctx: &Ctx, id: &str) {
    store::update(ctx, id, |s| s.keep_running = true).unwrap();
    let t = process::start(ctx, id).await.unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    crate::shutdown(ctx).await;
    let next = App::new(Paths::at(ctx.paths.root())).unwrap();
    let s = store::get(&next, id).unwrap();
    process::attach(&next, &s).await;
    let live = live::of(&next, id);
    let st = live.status();
    assert!(st.reattached && st.phase == ServerPhase::Running, "{st:?}");
    let t = Instant::now();
    let b = crate::backup::create(&next, &s, crate::backup::HostBackupReason::Manual, None, &TaskCtx::silent()).await.unwrap();
    note!("backup of a re-attached server {:?}, {} KB", t.elapsed(), b.size >> 10);
    process::command(&next, id, "list").await.unwrap();
    assert!(tail(&next, id).contains("players online"), "{}", tail(&next, id));
    let t = process::stop(&next, id).await.unwrap();
    next.tasks.wait_ok(&t.id).await.unwrap();
    assert_eq!(live.phase(), ServerPhase::Stopped);
    note!("re-attached server stopped");
}

fn tail(ctx: &Ctx, id: &str) -> String {
    live::of(ctx, id).lines(0, 60).0.into_iter().map(|l| l.msg + "\n").collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads and runs a real server"]
async fn live_paper() {
    whole_life(&home("paper"), Software::Paper, "luckperms").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads and runs a real server"]
async fn live_fabric() {
    whole_life(&home("fabric"), Software::Fabric, "lithium").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads and runs a real server"]
async fn live_neoforge() {
    whole_life(&home("neoforge"), Software::Neoforge, "ferrite-core").await;
}

#[tokio::test]
#[ignore = "asks the catalogues of every software"]
async fn live_versions() {
    let ctx = home("versions");
    for s in Software::ALL {
        let t = Instant::now();
        let v = software::versions(&ctx, s).await.unwrap();
        let best = v.iter().find(|v| v.recommended).map(|v| v.id.as_str());
        note!("{}: {} versions, newest {}, recommended {best:?}, {:?}", s.name(), v.len(), v[0].id, t.elapsed());
        assert!(best.is_some());
    }
}

#[tokio::test]
#[ignore = "asks Modrinth and Hangar"]
async fn live_search() {
    let ctx = home("search");
    super::server(&ctx, "p", Software::Paper);
    for (query, sort) in [("viaversion", "relevance"), ("", "downloads")] {
        let r =
            content::search(&ctx, serde_json::from_value(json!({ "server": "p", "query": query, "sort": sort })).unwrap()).await.unwrap();
        assert!(r.providers.iter().all(|p| p.error.is_none()), "{:?}", r.providers);
        assert!(r.hits.len() > 1);
    }
}

/// Only reads: asks the router for its address, and opens nothing.
#[tokio::test]
#[ignore = "talks to the home router"]
async fn live_options() {
    let ctx = home("options");
    super::server(&ctx, "o", Software::Paper);
    let t = Instant::now();
    for o in crate::tunnels::options(&ctx, &serde_json::from_value(json!({ "server": "o" })).unwrap()).await.unwrap() {
        note!("{:?} {:?} {}", o.kind, o.available, o.reason.map(|r| r.key).unwrap_or_default());
    }
    note!("{:?}", t.elapsed());
}

/// Each kind that runs mods or plugins next to others: does it install, start and answer?
/// `PUMICE_KIND=leaf cargo test -p pumice-hosting -- --ignored live_kind`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads and runs a real server"]
async fn live_kind() {
    let _turn = TURN.lock().await;
    let kind = std::env::var("PUMICE_KIND").expect("set PUMICE_KIND");
    let software: Software = serde_json::from_value(json!(kind)).unwrap();
    let ctx = home(&format!("kind-{kind}"));
    let mc = match std::env::var("PUMICE_MC") {
        Ok(v) => v,
        Err(_) => software::versions(&ctx, software).await.unwrap().iter().find(|v| v.recommended).unwrap().id.clone(),
    };
    let builds = software::builds(&ctx, software, &mc).await.unwrap();
    note!("{} {mc}: {} builds, first {:?}", software.name(), builds.len(), builds.first());
    let p = CreateServerParams {
        name: kind.clone(),
        software: Some(software),
        mc_version: Some(mc),
        memory_mb: Some(1536),
        accept_eula: true,
        ..Default::default()
    };
    let t = create::create(&ctx, p).await.unwrap();
    let id = ctx.tasks.wait_ok(&t.id).await.unwrap()["server"].as_str().unwrap().to_string();
    let s = store::get(&ctx, &id).unwrap();
    create::set_properties(&ctx, &s, at_home()).await.unwrap();
    let t = Instant::now();
    let start = process::start(&ctx, &id).await.unwrap();
    if let Err(e) = ctx.tasks.wait_ok(&start.id).await {
        let a = crate::crash::explain(&ctx, &store::get(&ctx, &id).unwrap()).unwrap();
        panic!("{e}\n{}\n{}", a.diagnoses[0].title.en, tail(&ctx, &id));
    }
    let ready = t.elapsed();
    let mut ping = pumice_worlds::servers::ping::ping(&format!("127.0.0.1:{}", s.port), None).await.unwrap();
    // Sponge says that it is done a moment before it answers.
    for _ in 0..20 {
        if ping.online {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        ping = pumice_worlds::servers::ping::ping(&format!("127.0.0.1:{}", s.port), None).await.unwrap();
    }
    note!("ready in {:?}, says {:?}, build {:?}, java {}", ready, ping.version, s.build, s.java_major);
    crate::shutdown(&ctx).await;
    assert!(ping.online);
    assert_eq!(live::of(&ctx, &id).phase(), ServerPhase::Stopped);
}
