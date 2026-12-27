//! Themes and launcher plugins.
//!
//! Themes are data: typed design tokens plus optional CSS that is rebuilt from a parsed tree.
//! Plugins are code: each runs in its own QuickJS engine without any I/O, and reaches the launcher
//! only through [`host::Host`], which checks the permissions the user granted on every request.

mod check;
pub mod css;
pub mod guard;
pub mod host;
pub mod index;
pub mod manifest;
pub mod package;
pub mod panel;
pub mod plugins;
pub mod runtime;
pub mod store;
pub mod themes;

pub use plugins::{crash_rules, safe_mode, source_call};

use parking_lot::RwLock;
use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

/// The registry plugins call into. Owned by the core, which hands it over with [`set_dispatcher`].
#[derive(Default)]
pub struct Dispatcher(RwLock<Option<Arc<Registry>>>);

impl Dispatcher {
    pub fn get(&self) -> Result<Arc<Registry>> {
        self.0.read().clone().ok_or_else(|| Error::internal("Plugins are not connected to the launcher"))
    }
}

/// Let plugins call launcher methods. Call once, before [`init`].
pub fn set_dispatcher(ctx: &Ctx, api: Arc<Registry>) {
    *ctx.ext::<Dispatcher>().0.write() = Some(api);
}

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    themes::register(r);
    plugins::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(a: &mut AssetRegistry) {
    // /theme/<id>/<file> and /plugin/<id>/<file>: images and fonts only.
    a.add("theme", themes::serve);
    a.add("plugin", plugins::serve);
}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(ctx: &Ctx) {
    plugins::listen(ctx);
}
