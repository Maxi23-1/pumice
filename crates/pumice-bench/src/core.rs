//! Installation, launch and everyday operations, through the same calls the interface makes.

use crate::summary;
use pumice_core::Pumice;
use pumice_core::base::events::{Event, GamePhase, GameState};
use pumice_core::base::paths::Paths;
use pumice_core::base::prelude::*;
use pumice_core::base::tasks::{TaskInfo, TaskState};
use std::time::{Duration, Instant};

async fn finish(p: &Pumice, task: Value) -> Result<TaskInfo> {
    let task: TaskInfo = serde_json::from_value(task)?;
    let done = p.ctx.tasks.wait(&task.id).await?;
    match done.state {
        TaskState::Done => Ok(done),
        _ => Err(done.error.unwrap_or_else(Error::cancelled)),
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

pub async fn install(version: &str, loader: Option<&str>, runs: usize, dir: Option<PathBuf>) -> Result<Value> {
    let (mut cold, mut warm, mut again) = (vec![], vec![], vec![]);
    let mut bytes = 0;
    for i in 0..runs {
        let root = match &dir {
            Some(d) => tempfile::tempdir_in(d)?,
            None => tempfile::tempdir()?,
        };
        let p = Pumice::open(Paths::at(root.path()))?;
        p.init();
        let loader = loader.map(|kind| json!({ "kind": kind }));
        let params = |name: &str| json!({ "name": name, "mcVersion": version, "loader": loader });
        let t = Instant::now();
        finish(&p, p.call("game.create", params("First")).await?).await?;
        cold.push(ms(t));
        bytes = fsx::dir_size(root.path());
        let t = Instant::now();
        finish(&p, p.call("game.create", params("Second")).await?).await?;
        warm.push(ms(t));
        let t = Instant::now();
        finish(&p, p.call("game.install", json!({ "instance": "First", "repair": true })).await?).await?;
        again.push(ms(t));
        eprintln!("install {i}: first {:.0} ms, second {:.0} ms, full check {:.0} ms", cold[i], warm[i], again[i]);
    }
    Ok(json!({
        "kind": "install", "version": version, "loader": loader, "downloadedBytes": bytes,
        "firstMs": summary(&cold), "secondMs": summary(&warm), "verifyMs": summary(&again),
    }))
}

pub async fn launch(home: PathBuf, instance: &str, world: Option<String>, runs: usize, limit: Duration) -> Result<Value> {
    let p = Pumice::open(Paths::at(home))?;
    p.init();
    let (mut prepare, mut menu) = (vec![], vec![]);
    for i in 0..=runs {
        let mut rx = p.ctx.events.subscribe();
        let clicked = now_ms();
        let target = world.as_ref().map(|w| json!({ "type": "world", "folder": w }));
        let state: GameState = serde_json::from_value(p.call("game.launch", json!({ "instance": instance, "target": target })).await?)?;
        let ready = tokio::time::timeout(limit, async {
            loop {
                match rx.recv().await {
                    Ok(Event::Game { state: s }) if s.session == state.session => match s.phase {
                        GamePhase::Running => return Ok(s),
                        GamePhase::Exited | GamePhase::Crashed => return Err(Error::external("The game ended before it was ready")),
                        _ => {}
                    },
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Err(Error::internal("No more events")),
                    _ => {}
                }
            }
        })
        .await;
        p.call("game.kill", json!({ "session": state.session })).await?;
        let s = ready.map_err(|_| Error::external("The game was not ready in time"))??;
        let (spawned, ready) = (s.spawned_at.unwrap_or(clicked), s.ready_at.unwrap_or(clicked));
        eprintln!("launch {i}: prepared in {} ms, ready {} ms later", spawned - clicked, ready - spawned);
        // The first run fills caches of the game and of the disk.
        if i > 0 {
            prepare.push((spawned - clicked) as f64);
            menu.push((ready - spawned) as f64);
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    let inst = p.ctx.instances.find(instance)?;
    Ok(json!({
        "kind": "launch", "version": inst.mc_version, "loader": inst.loader, "world": world.is_some(),
        "prepareMs": summary(&prepare), "readyMs": summary(&menu),
    }))
}

pub async fn operations(count: usize) -> Result<Value> {
    let root = tempfile::tempdir()?;
    let seed = Pumice::open(Paths::at(root.path()))?;
    for i in 0..count {
        let i = seed.ctx.instances.create(Instance::new(String::new(), format!("Instance {i}"), "1.21.1".into(), None))?;
        let mods = seed.ctx.paths.game_dir(&i.id).join("mods");
        std::fs::create_dir_all(&mods)?;
        std::fs::write(mods.join("example.jar"), b"not a real jar")?;
    }
    let mut out = serde_json::Map::new();
    let mut open = vec![];
    for _ in 0..20 {
        let t = Instant::now();
        let p = Pumice::open(Paths::at(root.path()))?;
        open.push(ms(t));
        drop(p);
    }
    out.insert("openMs".into(), summary(&open));
    let mut list = vec![];
    for _ in 0..20 {
        let p = Pumice::open(Paths::at(root.path()))?;
        let t = Instant::now();
        p.call_raw("instances.list", Value::Null).await?;
        list.push(ms(t));
    }
    out.insert("firstListMs".into(), summary(&list));
    let p = Pumice::open(Paths::at(root.path()))?;
    p.call_raw("instances.list", Value::Null).await?;
    for (key, method, params) in [
        ("listMs", "instances.list", Value::Null),
        ("getMs", "instances.get", json!({ "id": "instance-1" })),
        ("settingsMs", "settings.get", Value::Null),
        ("contentMs", "content.list", json!({ "instance": "instance-1" })),
    ] {
        let mut v = vec![];
        for _ in 0..50 {
            let t = Instant::now();
            p.call_raw(method, params.clone()).await?;
            v.push(ms(t));
        }
        out.insert(key.into(), summary(&v));
    }
    Ok(json!({ "kind": "core", "instances": count, "operations": out }))
}
