//! Which instances have a game running, from the event bus. The game keeps some files in memory
//! and overwrites them on exit, so editing them meanwhile would lose the edit.

use parking_lot::Mutex;
use pumice_base::events::{GamePhase, GameState};
use pumice_base::prelude::*;
use std::collections::HashMap;
use tokio::sync::broadcast::error::RecvError;

/// Session id to instance id.
#[derive(Default)]
pub struct Running(Mutex<HashMap<String, String>>);

impl Running {
    fn track(&self, s: &GameState) {
        let mut map = self.0.lock();
        if matches!(s.phase, GamePhase::Exited | GamePhase::Crashed) {
            map.remove(&s.session);
        } else {
            map.insert(s.session.clone(), s.instance.clone());
        }
    }
}

pub fn watch(ctx: &Ctx) {
    let state = ctx.ext::<Running>();
    let mut rx = ctx.events.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(Event::Game { state: s }) => state.track(&s),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

pub fn is_running(ctx: &App, instance: &str) -> bool {
    ctx.ext::<Running>().0.lock().values().any(|i| i == instance)
}

/// Refuse to touch files the running game would overwrite.
pub fn ensure_stopped(ctx: &App, instance: &str, what: &str) -> Result<()> {
    if is_running(ctx, instance) {
        return Err(Error::conflict(format!("The game is running and would overwrite {what}"))
            .key("error.worlds.gameRunning")
            .hint("Close the game and try again."));
    }
    Ok(())
}
