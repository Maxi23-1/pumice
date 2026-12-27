//! A quiet check in the background after the mods of an instance changed, so that the answer is there
//! when somebody wants to play.

use super::{CompatParams, check};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

/// Changes often come in a row.
const CALM: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Waiting(Mutex<HashMap<String, u64>>);

/// Listen for changes. Does nothing by itself until there is one.
pub fn start(ctx: &Ctx) {
    let mut rx = ctx.events.subscribe();
    let ctx = Arc::downgrade(ctx);
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(Event::ContentChanged { instance }) => {
                    let Some(ctx) = ctx.upgrade() else { return };
                    tokio::spawn(settle(ctx, instance));
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                _ => {}
            }
        }
    });
}

async fn settle(ctx: Ctx, instance: String) {
    let waiting = ctx.ext::<Waiting>();
    let mine = {
        let mut w = waiting.0.lock();
        let n = w.entry(instance.clone()).or_default();
        *n += 1;
        *n
    };
    tokio::time::sleep(CALM).await;
    // While files are still arriving, or when another change came after this one, it is too early.
    while ctx.tasks.busy("", &instance) {
        tokio::time::sleep(CALM).await;
    }
    if waiting.0.lock().get(&instance) != Some(&mine) {
        return;
    }
    match check(&ctx, CompatParams { instance: instance.clone(), fresh: false }).await {
        Ok(r) => {
            let payload = json!({ "instance": instance, "verdict": r.verdict, "findings": r.findings.len() });
            ctx.events.emit(Event::Custom { topic: "compat.checked".into(), payload });
        }
        Err(e) => tracing::info!(instance, "no quiet check: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::tests::{app, fabric_jar};
    use pumice_base::instance::LoaderKind;

    #[tokio::test]
    async fn checks_once_after_several_changes() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        fabric_jar(&ctx.paths.game_dir("i").join("mods/a.jar"), "a", "1", "");
        // Finding the file is a change as well.
        crate::scan::scan(&ctx, "i").await.unwrap();
        let mut rx = ctx.events.subscribe();
        start(&ctx);
        for _ in 0..3 {
            ctx.events.emit(Event::ContentChanged { instance: "i".into() });
        }
        let mut seen = 0;
        while let Ok(Ok(e)) = tokio::time::timeout(CALM * 3, rx.recv()).await {
            seen += matches!(&e, Event::Custom { topic, .. } if topic == "compat.checked") as u32;
        }
        assert_eq!(seen, 1);
    }
}
