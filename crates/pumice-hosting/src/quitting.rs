//! What ends for friends when the launcher ends, and what its user wants to happen then.

use crate::model::ServerPhase;
use crate::{live, store, tunnels};
use pumice_base::prelude::*;

const MODULE: &str = "hostingQuit";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WhenQuitting {
    #[default]
    Ask,
    /// Close the window and go on in the tray.
    Background,
    /// Save and stop the servers, then quit.
    Stop,
}

/// Something that friends use and that ends with the launcher.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Hosted {
    /// Null for a world that was opened from inside the game.
    pub server: Option<String>,
    /// Empty for such a world.
    pub name: String,
    pub players: u32,
    pub max_players: Option<u32>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct QuittingView {
    pub choice: WhenQuitting,
    pub hosted: Vec<Hosted>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    choice: WhenQuitting,
}

pub fn choice(ctx: &App) -> WhenQuitting {
    ctx.settings.module::<Saved>(MODULE).choice
}

pub fn set_choice(ctx: &App, choice: WhenQuitting) -> Result<()> {
    ctx.settings.set_module(MODULE, &Saved { choice })
}

/// Servers that were told to outlive the launcher count only while friends come in through a tunnel,
/// which cannot.
pub fn hosted(ctx: &App) -> Vec<Hosted> {
    let open = tunnels::status(ctx);
    let open: Vec<_> = open.iter().filter(|t| !matches!(t.phase, tunnels::TunnelPhase::Closed | tunnels::TunnelPhase::Failed)).collect();
    let mut out: Vec<Hosted> = live::all(ctx)
        .iter()
        .filter(|l| l.is_active())
        .filter_map(|l| {
            let st = l.status();
            let s = store::get(ctx, &l.id).ok()?;
            let stays = s.keep_running && !open.iter().any(|t| t.server.as_ref() == Some(&s.id));
            // One that is already being stopped needs no question.
            let ends = !stays && st.phase != ServerPhase::Stopping;
            ends.then_some(Hosted { server: Some(s.id), name: s.name, players: st.players.len() as u32, max_players: st.max_players })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(open.iter().filter(|t| t.server.is_none()).map(|t| Hosted {
        server: None,
        name: String::new(),
        players: t.connections.unwrap_or(0) as u32,
        max_players: None,
    }));
    out
}
