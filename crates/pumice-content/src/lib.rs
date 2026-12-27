//! Content sources (Modrinth, CurseForge, Hangar), local files, dependencies, updates and mod analysis.

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(_r: &mut Registry) {}

/// Add this crate's binary asset providers.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(_ctx: &Ctx) {}
