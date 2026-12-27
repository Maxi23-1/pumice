//! Modpacks, instance export and import, share codes and followed instances.
//!
//! * [`formats`] reads every kind of pack into a [`model::Pack`]; [`resolve`] asks the catalogues for
//!   what the pack only names; [`stage`] downloads and checks; [`merge`] decides; [`packs`] applies.
//! * [`export`] goes the other way, [`share`] does the same in a line of text, [`follow`] keeps
//!   instances of friends in step.
//! * [`importers`] brings instances over from other launchers without touching them.

pub mod export;
pub mod follow;
pub mod formats;
mod game;
pub mod hosts;
pub mod importers;
pub mod merge;
pub mod model;
mod nbt;
pub mod packs;
pub mod privacy;
mod resolve;
pub mod share;
pub mod source;
mod stage;
pub mod state;
pub mod util;

#[cfg(test)]
mod flow_tests;

pub use game::GameInstaller;

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    use Scope::{ContentRead, ContentWrite, InstancesRead, System};
    // Methods that take a path or an address on behalf of the user are closed to plugins.
    r.add("packs.inspect", System, "What a modpack file, address, code or project contains, without installing it.", |c, p| async move {
        packs::inspect(&c, p).await
    });
    r.add(
        "packs.install",
        System,
        "Create an instance from a modpack, or add the pack to one.",
        |c, p| async move { packs::install(&c, p) },
    );
    r.add(
        "packs.status",
        InstancesRead,
        "The pack of an instance: missing files, your overrides and what you changed.",
        |c, p| async move { packs::status(&c, p).await },
    );
    r.add("packs.checkUpdate", ContentRead, "Look for a newer version of the pack of an instance.", |c, p| async move {
        packs::check_update(&c, p).await
    });
    r.add(
        "packs.update",
        System,
        "Move an instance to another version of its pack, keeping your changes. Can only show what would happen.",
        |c, p| async move { packs::update(&c, p) },
    );
    r.add(
        "packs.resolveManual",
        System,
        "Find the files that had to be downloaded by hand in the Downloads folder and add them.",
        |c, p| async move { packs::resolve_manual(&c, p).await },
    );
    r.add(
        "packs.awaitManual",
        System,
        "Wait for the files that have to be downloaded by hand, and add each one as it arrives.",
        |c, p| async move { packs::await_manual(&c, p) },
    )
    .yields::<packs::ManualResult>();
    r.add("packs.overrides", ContentWrite, "Read or set your own changes to a pack, which survive its updates.", |c, p| async move {
        packs::overrides(&c, p).await
    });
    r.add("packs.unlink", ContentWrite, "Turn a modpack instance into an ordinary one.", |c, p| async move { packs::unlink(&c, p).await });
    r.add(
        "packs.exportPreview",
        InstancesRead,
        "Files that can be exported, a suggested choice and privacy warnings.",
        |c, p| async move { export::preview(&c, p).await },
    );
    r.add("packs.export", System, "Write an instance to a pack file.", |c, p| async move { export::export(&c, p) });

    r.add(
        // The code can hold settings files and server addresses, so the user has to be the one who asks.
        "share.create",
        System,
        "Turn an instance into a code that needs no server.",
        |c, p| async move { share::create(&c, p).await },
    );
    r.add("share.inspect", ContentRead, "What a share code contains.", |c, p| async move { share::inspect(&c, p).await });
    r.add("share.publish", System, "Write a manifest that friends can follow.", |c, p| async move { follow::publish(&c, p).await });
    r.add(
        "share.follow",
        System,
        "Create an instance that follows a published manifest.",
        |c, p| async move { follow::follow(&c, p).await },
    );
    r.add("share.checkFollowed", ContentRead, "Ask whether followed instances changed.", |c, p| async move { follow::check(&c, p).await });
    r.add("share.syncFollowed", ContentWrite, "Bring a followed instance up to date, or show the difference.", |c, p| async move {
        follow::sync(&c, p)
    });

    importers::register(r);
}

/// This crate serves no binary assets.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(_ctx: &Ctx) {}
