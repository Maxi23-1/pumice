//! Instances the launcher makes for an experiment and throws away afterwards.
//!
//! They carry `ext.history.scratch`, which the library view can use to hide them.

use pumice_base::prelude::*;

pub fn mark(kind: &str, of: &str) -> Value {
    json!({ "scratch": kind, "of": of })
}

pub fn is(ctx: &Ctx, id: &str) -> bool {
    ctx.instances.get(id).is_ok_and(|i| i.ext.get("history").is_some_and(|h| h["scratch"].is_string()))
}

/// Ids of all scratch instances of a kind.
pub fn list(ctx: &Ctx, kind: &str) -> Vec<String> {
    ctx.instances.list().iter().filter(|i| i.ext.get("history").is_some_and(|h| h["scratch"] == kind)).map(|i| i.id.clone()).collect()
}

/// Delete an instance made by this crate, with its statistics. Not through the trash: it holds
/// nothing the player made.
pub fn remove(ctx: &Ctx, id: &str) -> Result<()> {
    if !is(ctx, id) {
        return Err(Error::internal("Refusing to delete an instance that is not a scratch copy"));
    }
    let p = pumice_insight::stats::StatsDeleteParams { session: None, instance: Some(id.to_string()), before: None, all: false };
    if let Err(e) = pumice_insight::stats::delete(ctx, p) {
        tracing::debug!("statistics of a scratch instance: {e}");
    }
    discard(ctx, id)
}

/// Delete an instance this crate has just made, whatever it is marked as.
pub(crate) fn discard(ctx: &Ctx, id: &str) -> Result<()> {
    let dir = ctx.paths.instance(id);
    // Windows keeps files of a game that has just ended locked for a moment.
    for wait in [0, 200, 500, 1000, 2000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        if fsx::remove_all(&dir).is_ok() {
            break;
        }
    }
    ctx.instances.delete(id, true)
}
