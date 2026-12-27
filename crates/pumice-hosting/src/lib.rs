//! Local servers and tunnels.
//!
//! * [`store`] keeps the records, [`software`] installs, [`create`] makes and changes servers.
//! * [`process`] starts, watches and stops them; [`live`] holds their state and logs;
//!   [`diagnose`] sees at once why one failed, and [`crash`] looks closer.
//! * [`tunnels`] lets friends in.
//!
//! Events: topic `server:<id>` ([`live::HostEvent`]), `serverLog:<id>` ([`live::HostLogBatch`]) and
//! `tunnel` ([`tunnels::TunnelStatus`]).

mod api;
pub mod backup;
pub mod complete;
pub mod content;
pub mod crash;
pub mod create;
pub mod diagnose;
pub mod eula;
pub mod flags;
mod job;
pub mod live;
pub mod logline;
pub mod model;
pub mod players;
pub mod ports;
pub mod process;
pub mod properties;
pub mod quitting;
mod rcon;
pub mod restart;
pub mod schema;
pub mod sides;
pub mod software;
pub mod store;
pub mod tunnels;

#[cfg(test)]
mod tests;

pub use process::shutdown;

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    api::register(r);
}

/// Add this crate's binary asset providers. There are none.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Nothing to do: servers of an earlier session
/// are found when somebody looks at the list. Call [`shutdown`] before the app exits.
pub fn init(_ctx: &Ctx) {}
