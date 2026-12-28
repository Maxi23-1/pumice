//! Game files: version metadata, loaders, Java runtimes, installation and launching.

pub mod horizon;
pub mod icons;
pub mod install;
pub mod java;
pub mod launch;
pub mod loaders;
pub mod meta;
pub mod platform;
mod proc;
pub mod textures;
pub mod tuning;
pub mod versions;

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Parameters of methods that only need an instance.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstanceParams {
    /// Id or exact name.
    pub instance: String,
}

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    versions::register(r);
    install::register(r);
    java::register(r);
    launch::register(r);
    tuning::register(r);
    horizon::register(r);
    icons::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(a: &mut AssetRegistry) {
    textures::register(a);
    icons::register_assets(a);
}

/// Called once after start-up, on the async runtime. Must return quickly.
///
/// Nothing to do: games left running by an earlier launcher, and options left behind by a crash,
/// are picked up by the first call that looks at running games.
pub fn init(ctx: &Ctx) {
    horizon::init(ctx);
}
