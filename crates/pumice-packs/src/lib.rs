//! Modpacks, instance export and import, share codes, importers, selective sharing and the timeline.

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(_r: &mut Registry) {}

/// Add this crate's binary asset providers.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(_ctx: &Ctx) {}
