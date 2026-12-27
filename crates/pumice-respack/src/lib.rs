//! Resource packs: describe one, or merge several into one.
//!
//! * [`pack`] reads zips and folders, [`mcmeta`] understands `pack.mcmeta`, and [`formats`] knows
//!   which version uses which format.
//! * A [`project::Project`] is the user's intent. [`plan`] turns it into a decision for every
//!   file, following the rules of the game ([`merge`]) and keeping related files together
//!   ([`resolve`]). [`build`] writes the result.

// The size of the shared `Error` type is decided in `pumice-base`.
#![allow(clippy::result_large_err)]

pub mod build;
mod cache;
pub mod checks;
pub mod formats;
pub mod inspect;
pub mod lenient;
pub mod mcmeta;
pub mod merge;
pub mod options;
pub mod pack;
mod par;
pub mod paths;
pub mod plan;
mod png;
pub mod project;
mod provider;
pub mod resolve;

mod api;
#[cfg(test)]
mod tests;

pub use api::{CreateParams, FromInstance, FromInstanceParams, InspectParams, PlanParams, TargetInput, UpdateParams};
pub use build::{BuildParams, BuildReport};

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    api::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(a: &mut AssetRegistry) {
    a.add("respack", provider::serve);
}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(_ctx: &Ctx) {}
