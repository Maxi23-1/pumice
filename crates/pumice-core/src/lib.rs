//! One place that knows every crate. Front ends depend on this and on nothing else.

mod builtin;
mod maintenance;

pub use maintenance::init_logging;

pub use pumice_accounts as accounts;
pub use pumice_base as base;
pub use pumice_content as content;
pub use pumice_extend as extend;
pub use pumice_game as game;
pub use pumice_history as history;
pub use pumice_hosting as hosting;
pub use pumice_insight as insight;
pub use pumice_packs as packs;
pub use pumice_respack as respack;
pub use pumice_worlds as worlds;

use pumice_base::assets::{Asset, AssetRegistry};
use pumice_base::paths::Paths;
use pumice_base::prelude::*;

/// The launcher core: context plus the two registries.
#[derive(Clone)]
pub struct Pumice {
    pub ctx: Ctx,
    pub api: Arc<Registry>,
    pub assets: Arc<AssetRegistry>,
}

macro_rules! each_crate {
    ($f:ident($($arg:expr),*)) => {
        pumice_game::$f($($arg),*);
        pumice_accounts::$f($($arg),*);
        pumice_content::$f($($arg),*);
        pumice_packs::$f($($arg),*);
        pumice_history::$f($($arg),*);
        pumice_worlds::$f($($arg),*);
        pumice_hosting::$f($($arg),*);
        pumice_insight::$f($($arg),*);
        pumice_respack::$f($($arg),*);
        pumice_extend::$f($($arg),*);
    };
}

pub fn registry() -> Registry {
    let mut r = Registry::default();
    builtin::register(&mut r);
    maintenance::register(&mut r);
    each_crate!(register(&mut r));
    r
}

pub fn assets() -> AssetRegistry {
    let mut a = AssetRegistry::default();
    builtin::register_assets(&mut a);
    each_crate!(register_assets(&mut a));
    a
}

impl Pumice {
    /// Build the core. Cheap: no network, no database, no instance scan.
    pub fn open(paths: Paths) -> Result<Self> {
        Ok(Self { ctx: App::new(paths)?, api: Arc::new(registry()), assets: Arc::new(assets()) })
    }

    /// Start background listeners. Needs a running Tokio runtime.
    pub fn init(&self) {
        // The content crate keeps its CurseForge key in the keychain that the accounts crate owns.
        // Weak references: the context owns these closures.
        let (r, w) = (Arc::downgrade(&self.ctx), Arc::downgrade(&self.ctx));
        let gone = || Error::internal("The launcher is closing");
        self.ctx.set_ext(pumice_content::source::SecretStore::new(
            move |name| pumice_accounts::secrets::read(&r.upgrade().ok_or_else(gone)?, name),
            move |name, value| pumice_accounts::secrets::write(&w.upgrade().ok_or_else(gone)?, name, value),
        ));
        each_crate!(init(&self.ctx));
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.api.call(&self.ctx, method, params).await
    }

    pub async fn call_raw(&self, method: &str, params: Value) -> Result<String> {
        self.api.call_raw(&self.ctx, method, params).await
    }

    pub async fn asset(&self, path_and_query: &str) -> Result<Asset> {
        self.assets.serve(&self.ctx, path_and_query).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_is_documented_and_exportable() {
        let r = registry();
        for m in r.iter() {
            assert!(m.name.contains('.'), "{} needs a namespace", m.name);
            assert!(m.doc.len() > 10, "{} needs documentation", m.name);
            m.params_schema();
            m.result_schema();
        }
        assert!(r.export()["$defs"].is_object());
        assets();
    }

    #[tokio::test]
    async fn opens_and_answers() {
        let dir = tempfile::tempdir().unwrap();
        let p = Pumice::open(Paths::at(dir.path())).unwrap();
        p.init();
        assert_eq!(p.call("app.info", Value::Null).await.unwrap()["version"], pumice_base::VERSION);
        assert_eq!(p.call("nope.nope", Value::Null).await.unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(p.call("instances.get", json!({})).await.unwrap_err().code, ErrorCode::InvalidInput);
    }
}
