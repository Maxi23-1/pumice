//! Groups in live mode, around a run of the game.

use super::{Plan, SyncGroup, SyncMode, SyncReport, Turn, groups, merge_group};
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;

async fn mine(ctx: &Ctx, id: &str) -> Result<Vec<SyncGroup>> {
    if crate::scratch::is(ctx, id) {
        return Ok(vec![]);
    }
    let (c, id) = (ctx.clone(), id.to_string());
    fsx::blocking(move || {
        Ok(groups(&c)?.into_iter().filter(|g| g.mode == SyncMode::Live && !g.paused && g.members.contains(&id)).collect())
    })
    .await
}

fn tell(ctx: &App, g: &SyncGroup, r: &SyncReport) {
    if let Some(c) = r.conflicts.first() {
        let body = if r.conflicts.len() == 1 {
            text!(
                "sync.conflict.one",
                "{title} was changed in {a} and in {b}. The newer change was kept.",
                title = c.title,
                a = c.kept_from,
                b = c.lost_from
            )
        } else {
            text!(
                "sync.conflict.many",
                "{count} things were changed in two instances. The newer changes were kept.",
                count = r.conflicts.len()
            )
        };
        ctx.events.emit(Event::Notice {
            level: LogLevel::Warn,
            title: text!("sync.conflict.title", "Sync \"{name}\"", name = g.name),
            body: Some(body),
            action: None,
        });
    }
}

/// Take in what was changed by hand, then give the instance what the others changed. Never waits
/// for the network. A problem with one group does not stop the others.
pub async fn before_launch(ctx: &Ctx, id: &str) -> Result<()> {
    around(ctx, id, Plan { pull: vec![id.into()], push: vec![id.into()], ..Default::default() }).await
}

/// Take in what the game or the player changed during the run. The others get it when they start.
pub async fn after_exit(ctx: &Ctx, id: &str) -> Result<()> {
    around(ctx, id, Plan { pull: vec![id.into()], just_now: true, ..Default::default() }).await
}

async fn around(ctx: &Ctx, id: &str, plan: Plan) -> Result<()> {
    let list = mine(ctx, id).await?;
    if list.is_empty() {
        return Ok(());
    }
    let turn = ctx.ext::<Turn>();
    let _t = turn.0.lock().await;
    for g in list {
        match merge_group(ctx, &g, plan.clone(), &TaskCtx::silent()).await {
            Ok(r) => tell(ctx, &g, &r),
            Err(e) => tracing::warn!(group = g.id, instance = id, "live sync: {e}"),
        }
    }
    Ok(())
}
