//! What happens on its own: snapshots before changes, syncing around a launch, and the outcome of
//! every run.

use crate::{scratch, sync, timeline};
use parking_lot::Mutex;
use pumice_base::events::{GamePhase, GameState};
use pumice_base::prelude::*;
use pumice_game::launch::BeforeLaunch;
use std::collections::HashMap;
use timeline::repo::OutcomeResult;
use tokio::sync::broadcast::error::RecvError;

/// Runs of the game that started on a snapshot: session to instance and snapshot.
#[derive(Default)]
struct Runs(Mutex<HashMap<String, (String, String)>>);

pub fn start(ctx: &Ctx) {
    pumice_base::hooks::on_before_change(ctx, |ctx, id, reason| async move {
        fsx::blocking(move || {
            // Callers may pass a name.
            let id = ctx.instances.find(&id)?.id.clone();
            timeline::ops::before_change(&ctx, &id, reason, now_ms()).map(drop)
        })
        .await
    });
    ctx.set_ext(BeforeLaunch(Arc::new(|ctx, id| Box::pin(async move { before_launch(&ctx, &id).await }))));

    let ctx = Arc::downgrade(ctx);
    let Some(mut rx) = ctx.upgrade().map(|c| c.events.subscribe()) else { return };
    tokio::spawn(async move {
        loop {
            let event = match rx.recv().await {
                Ok(e) => e,
                Err(RecvError::Lagged(n)) => {
                    tracing::debug!("missed {n} events");
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            let Some(ctx) = ctx.upgrade() else { return };
            match event {
                Event::Game { state } => {
                    let c = ctx.clone();
                    // In order, because the end of a run looks for what its start wrote down.
                    if let Err(e) = fsx::blocking(move || game(&c, &state)).await {
                        tracing::warn!("recording the outcome of a run: {e}");
                    }
                }
                Event::Custom { topic, payload } if topic == "insight.session" => {
                    let c = ctx.clone();
                    let session = payload["session"].as_str().unwrap_or_default().to_string();
                    if let Err(e) = fsx::blocking(move || numbers(&c, &session)).await {
                        tracing::warn!("recording the numbers of a run: {e}");
                    }
                }
                _ => {}
            }
        }
    });
}

/// Bring in shared settings and record the instance. Call it right before the game starts; `init`
/// registers it with `pumice_game::launch::BeforeLaunch`. A failure never stops the game.
pub async fn before_launch(ctx: &Ctx, instance: &str) -> Result<()> {
    let id = ctx.instances.find(instance)?.id.clone();
    if let Err(e) = sync::live::before_launch(ctx, &id).await {
        tracing::warn!(instance = id, "syncing before a launch: {e}");
    }
    if let Err(e) = timeline::before_launch(ctx, &id).await {
        tracing::warn!(instance = id, "snapshot before a launch: {e}");
    }
    Ok(())
}

fn game(ctx: &Ctx, s: &GameState) -> Result<()> {
    let runs = ctx.ext::<Runs>();
    match s.phase {
        GamePhase::Preparing => {}
        GamePhase::Starting | GamePhase::Running => {
            if scratch::is(ctx, &s.instance) || runs.0.lock().contains_key(&s.session) {
                return Ok(());
            }
            if let Some(snap) = timeline::session_started(ctx, &s.instance, &s.session, s.started_at)? {
                runs.0.lock().insert(s.session.clone(), (s.instance.clone(), snap));
            } else {
                // Not on a snapshot. An empty id says that this was looked at.
                runs.0.lock().insert(s.session.clone(), (s.instance.clone(), String::new()));
            }
        }
        GamePhase::Exited | GamePhase::Crashed => {
            if scratch::is(ctx, &s.instance) {
                let (c, s) = (ctx.clone(), s.clone());
                tokio::spawn(async move {
                    // The answer changes the files of the copy.
                    timeline::ops::finished(&c, &s.instance).await;
                    if let Err(e) = fsx::blocking(move || timeline::bisect::on_exit(&c, &s)).await {
                        tracing::warn!("search in the history: {e}");
                    }
                });
                return Ok(());
            }
            let run = runs.0.lock().get(&s.session).cloned();
            if let Some((id, snap)) = run.filter(|(_, snap)| !snap.is_empty()) {
                timeline::set_outcome(ctx, &id, &snap, &s.session, |o| {
                    o.result = match (s.phase, s.ready_at) {
                        (GamePhase::Crashed, _) => OutcomeResult::Crashed,
                        (_, Some(_)) => OutcomeResult::Worked,
                        _ => OutcomeResult::Unclear,
                    };
                    o.startup_ms = s.spawned_at.zip(s.ready_at).map(|(a, b)| b - a);
                    o.play_secs = s.ready_at.zip(s.ended_at).map_or(0, |(a, b)| (b - a).max(0) as u64 / 1000);
                })?;
            }
            if s.spawned_at.is_some() {
                let (c, id) = (ctx.clone(), s.instance.clone());
                tokio::spawn(async move {
                    timeline::ops::finished(&c, &id).await;
                    if let Err(e) = sync::live::after_exit(&c, &id).await {
                        tracing::warn!(instance = id, "syncing after a run: {e}");
                    }
                    tidy(&c, &id).await;
                });
            }
        }
    }
    Ok(())
}

/// The statistics have read the recordings of a run.
fn numbers(ctx: &Ctx, session: &str) -> Result<()> {
    let Some((id, snap)) = ctx.ext::<Runs>().0.lock().remove(session) else { return Ok(()) };
    if snap.is_empty() {
        return Ok(());
    }
    let Some(r) = pumice_insight::stats::db::get(ctx, session)? else { return Ok(()) };
    timeline::set_outcome(ctx, &id, &snap, session, |o| timeline::fill(o, &r))
}

/// A history this long is thinned out by itself.
const MANY: usize = 200;

async fn tidy(ctx: &Ctx, id: &str) {
    let (c, i) = (ctx.clone(), id.to_string());
    let r = fsx::blocking(move || {
        let n = std::fs::read_dir(c.paths.instance(&i).join("timeline/snapshots")).map_or(0, |d| d.count());
        if n < MANY {
            return Ok(());
        }
        // Objects go only after a day: another program may be working on them.
        let grace = std::time::Duration::from_secs(86_400);
        timeline::gc::prune(&c, &[i], &timeline::retention(&c), false, grace, &TaskCtx::silent()).map(drop)
    })
    .await;
    if let Err(e) = r {
        tracing::warn!(instance = id, "cleaning up the history: {e}");
    }
}
