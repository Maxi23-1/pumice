//! Microsoft and offline accounts, token storage in the OS keychain, and skins.
//!
//! Tokens live in an encrypted file whose key is in the keychain ([`SecretStore`]). They are
//! wrapped in [`Secret`] everywhere else, and leave this crate only through [`for_launch`].

mod accounts;
mod builtin;
mod catalogue;
mod chain;
mod http;
mod lock;
mod loopback;
mod msa;
mod offline;
mod options;
mod pack;
mod person;
mod pictures;
mod pixels;
mod records;
mod secret;
pub mod secrets;
mod session;
mod skins;
mod state;
#[cfg(test)]
mod tests;
mod vault;
mod wardrobe;
mod wiring;

pub use accounts::{AccountInfo, AccountStatus, AccountsStatus, LoginFlow, LoginStart};
pub use catalogue::{CataloguePage, CatalogueSkin, SkinCategory, SkinSite};
pub use msa::ClientIdSource;
pub use offline::uuid_of as offline_uuid;
pub use pixels::Layers;
pub use records::{AccountKind, Cape, SkinVariant};
pub use secret::Secret;
pub use session::{LaunchAccount, for_launch};
pub use skins::{CurrentSkin, GameLayers, InstanceLayers, InstanceSkin, SkinChange};
pub use vault::{KEY_ENV, KeySource, SecretStore, StorageKind, StorageStatus};
pub use wardrobe::WardrobeSkin;
pub use wiring::{Endpoints, Wiring};

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    accounts::register(r);
    skins::register(r);
    catalogue::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(a: &mut AssetRegistry) {
    pictures::register(a);
}

/// Called once after start-up, on the async runtime. Nothing to do: the first method that needs
/// an account opens what it needs.
pub fn init(_ctx: &Ctx) {}
