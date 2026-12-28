//! Content sources (Modrinth, CurseForge, Hangar, SpigotMC, maps of their makers), local files, dependencies, updates and mod analysis.
//!
//! * [`source`] is the interface of a catalogue; [`modrinth`], [`curseforge`], [`hangar`], [`spigot`] and [`makers`]
//!   implement it.
//! * [`twins`] tells when two of them have the same project, [`stores`] compares what they offer.
//! * [`modfile`] reads what a file says about itself, [`scan`] keeps `content.json` true.
//! * [`resolve`] plans an install, [`install`] carries it out, [`manage`] changes what is there.
//! * [`maps`] unpacks a map as a world of an instance.
//! * [`graph`] and [`mixins`] explain why a set of mods does not work together, and [`compat`] looks for
//!   the reasons nobody wrote down, in the code of the mods.

pub mod classfile;
pub mod compat;
pub mod curated;
pub mod curseforge;
pub mod downloads;
pub mod favorites;
pub mod graph;
pub mod hangar;
pub mod icons;
pub mod install;
pub mod lenient;
pub mod makers;
pub mod manage;
pub mod maps;
pub mod mixins;
pub mod model;
pub mod modfile;
pub mod modrinth;
pub mod ranges;
pub mod resolve;
pub mod scan;
pub mod search;
pub mod shaders;
pub mod source;
pub mod spigot;
pub mod state;
pub mod stores;
pub mod twins;

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod live_tests;

use pumice_base::assets::AssetRegistry;
use pumice_base::content::ContentEntry;
use pumice_base::prelude::*;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CurseforgeKeyParams {
    /// Empty removes the key.
    pub key: String,
}

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    use Scope::{ContentRead, ContentWrite, System};
    r.add(
        "sources.list",
        ContentRead,
        "Catalogues of content, with what each one needs.",
        |c, _: NoParams| async move { Ok(source::list(&c)) },
    );
    r.add(
        "sources.setCurseforgeKey",
        System,
        "Use your own CurseForge API key instead of the public mirror. It is kept in the system keychain.",
        |c, p: CurseforgeKeyParams| async move {
            // Keychains can block for a password.
            fsx::blocking(move || curseforge::set_key(&c, &p.key)).await?;
            Ok(Ok_::Yes)
        },
    );

    r.add("content.search", ContentRead, "Search every catalogue at once.", |c, p| async move { search::search(&c, p).await });
    r.add("content.categories", ContentRead, "Categories to filter a search with.", |c, p| async move { search::categories(&c, p).await });
    r.add("content.project", ContentRead, "Everything about one project.", |c, p| async move { search::project(&c, p).await });
    r.add("content.versions", ContentRead, "Versions of a project, and the best one for an instance.", |c, p| async move {
        search::versions(&c, p).await
    });
    r.add(
        "content.cards",
        ContentRead,
        "Short descriptions of several projects of one catalogue.",
        |c, p: search::CardsParams| async move {
            let cards = source::get(&c, &p.provider)?.cards(&c, &p.project_ids).await?;
            Ok(twins::with_present_code(&c, cards).await)
        },
    );
    r.add(
        "content.stores",
        ContentRead,
        "Where a project can be had, and which file of each store suits an instance.",
        |c, p| async move { stores::stores(&c, p).await },
    );
    r.add("content.prepare", ContentRead, "Look up what installing something will need, so that it starts at once.", |c, p| async move {
        stores::prepare(&c, p).await
    });
    r.add("content.changelog", ContentRead, "What changed in a version.", |c, p| async move { search::changelog(&c, p).await });

    r.add("content.list", ContentRead, "What is installed in an instance.", |c, p| async move { scan::list(&c, p).await });
    r.add(
        "content.identify",
        ContentWrite,
        "Find out where files of unknown origin came from.",
        |c, p| async move { manage::identify(&c, p) },
    )
    .yields::<manage::IdentifyResult>();
    r.add("content.install", ContentWrite, "Install projects with everything they need, or only plan it.", |c, p| async move {
        resolve::install(&c, p).await
    })
    .yields::<resolve::InstallOutcome>();
    r.add("content.installWorld", ContentWrite, "Download a map and unpack it as a world of an instance.", |c, p| async move {
        maps::install(&c, p).await
    })
    .yields::<Vec<pumice_worlds::worlds::level::WorldInfo>>();
    r.add("content.maps", ContentRead, "Maps from a catalogue whose worlds are in an instance.", |c, p: maps::MapsParams| async move {
        fsx::blocking(move || maps::list(&c, &p.instance)).await
    });
    r.add("content.installFiles", System, "Add files from this computer; the kind is detected from the content.", |c, p| async move {
        install::install_files(&c, p)
    })
    .yields::<Vec<install::InstalledFile>>();
    r.add(
        "content.awaitDownload",
        System,
        "Wait for files that a person downloads in the browser, and install with them once they are there.",
        |c, p| async move { downloads::await_download(&c, p) },
    )
    .yields::<resolve::InstallOutcome>();
    r.add("content.remove", ContentWrite, "Move files to the trash and tell which libraries are left over.", |c, p| async move {
        manage::remove(&c, p).await
    })
    .destructive();
    r.add(
        "content.toggle",
        ContentWrite,
        "Switch files on or off without deleting them.",
        |c, p| async move { manage::toggle(&c, p).await },
    );
    r.add("content.pin", ContentWrite, "Keep files out of bulk updates.", |c, p| async move { manage::pin(&c, p).await });
    r.add("content.checkUpdates", ContentRead, "Look for newer versions of what is installed.", |c, p| async move {
        manage::check_updates(&c, p).await
    });
    r.add(
        "content.update",
        ContentWrite,
        "Update some files, or everything that is not pinned.",
        |c, p| async move { manage::update(&c, p) },
    )
    .yields::<resolve::InstallOutcome>();
    r.add("content.switchVersion", ContentWrite, "Change an installed project to another of its versions.", |c, p| async move {
        manage::switch_version(&c, p)
    })
    .yields::<ContentEntry>();

    r.add("content.graph", ContentRead, "Dependencies between the installed mods, and what is wrong with them.", |c, p| async move {
        graph::graph(&c, p).await
    });
    r.add("content.mixins", ContentRead, "Game code patched by more than one mod, riskiest first.", |c, p| async move {
        mixins::report(&c, p).await
    });
    compat::register(r);
    r.add("content.shaderSupport", ContentRead, "Whether shader packs work here, and what to install if not.", |c, p| async move {
        shaders::support(&c, p).await
    });

    r.add("content.favorites", ContentRead, "Projects marked as favourites.", |c, _: NoParams| async move { favorites::list(&c).await });
    r.add("content.addFavorite", ContentWrite, "Mark a project as a favourite.", |c, p| async move { favorites::add(&c, p).await });
    r.add(
        "content.removeFavorite",
        ContentWrite,
        "Remove a project from the favourites.",
        |c, p| async move { favorites::remove(&c, p).await },
    );
}

/// Add this crate's binary asset providers: `mod-icon` and `remote-icon`.
pub fn register_assets(a: &mut AssetRegistry) {
    icons::register(a);
}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(ctx: &Ctx) {
    compat::watch::start(ctx);
}
