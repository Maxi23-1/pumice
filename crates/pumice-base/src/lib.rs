//! Foundation shared by every Pumice crate.
//!
//! The rule of this crate is simple: anything here must be cheap at start-up.
//! Nothing touches the network, and nothing walks the disk, until a method asks for it.

pub mod app;
pub mod assets;
pub mod child;
pub mod content;
pub mod db;
pub mod error;
pub mod events;
pub mod fsx;
pub mod hooks;
pub mod instance;
pub mod net;
pub mod paths;
pub mod rpc;
pub mod settings;
pub mod store;
pub mod tasks;
pub mod text;
pub mod zipx;

pub use app::{App, Ctx};
pub use error::{Error, ErrorCode, Result, ResultExt};

/// Re-exports so feature crates agree on the exact same versions.
pub use chrono;
pub use parking_lot;
pub use reqwest;
pub use rusqlite;
pub use schemars;
pub use serde_json;

/// Everything a feature crate normally needs.
pub mod prelude {
    pub use crate::app::{App, Ctx};
    pub use crate::error::{Error, ErrorCode, Result, ResultExt};
    pub use crate::events::Event;
    pub use crate::instance::Instance;
    pub use crate::rpc::{NoParams, Ok_, Registry, Scope};
    pub use crate::tasks::{TaskCtx, TaskInfo, TaskSpec};
    pub use crate::text::Text;
    pub use crate::{fsx, now_ms, text};
    pub use schemars::JsonSchema;
    pub use serde::{Deserialize, Serialize};
    pub use serde_json::{Value, json};
    pub use std::path::{Path, PathBuf};
    pub use std::sync::Arc;
}

/// Milliseconds since the Unix epoch. Every timestamp in the public API uses this unit.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The user agent sent with every request, as required by Modrinth, PaperMC and others.
pub const USER_AGENT: &str = concat!("Maxi23-1/pumice/", env!("CARGO_PKG_VERSION"), " (https://github.com/Maxi23-1/pumice)");

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
