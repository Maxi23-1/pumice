//! One place that knows every crate. Front ends depend on this and on nothing else.

mod builtin;
mod compat;
mod leave;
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
        let ctx = App::new(paths)?;
        ctx.set_ext(compat::outside());
        // The game crate is above the ones that have to know this.
        pumice_base::hooks::on_in_use(&ctx, |ctx, id| {
            pumice_game::launch::is_running(ctx, id) || ctx.ext::<pumice_insight::stats::tracker::Live>().is_running(id)
        });
        Ok(Self { ctx, api: Arc::new(registry()), assets: Arc::new(assets()) })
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
        self.ctx.set_ext(pumice_game::horizon::BackUpWorlds(Arc::new(|ctx, id, worlds| Box::pin(back_up_worlds(ctx, id, worlds)))));
        // Plugins call the launcher through the same registry as everybody else.
        pumice_extend::set_dispatcher(&self.ctx, self.api.clone());
        each_crate!(init(&self.ctx));
        tokio::spawn(share_crash_rules(self.ctx.clone()));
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

    /// Something runs that ends with the launcher, such as a local server with friends on it.
    pub fn hosts_something(&self) -> bool {
        !pumice_hosting::quitting::hosted(&self.ctx).is_empty()
    }

    /// Tasks that would leave something half done if the process ended now.
    pub fn unfinished(&self) -> Vec<TaskInfo> {
        leave::unfinished(&self.ctx)
    }

    /// Finish the work in progress, then save and stop what must not go on without the launcher.
    /// Call it before the process ends.
    pub async fn shutdown(&self) {
        leave::finish(&self.ctx, leave::DOWNLOADS_MAY_TAKE).await;
        self.stop_servers().await;
        // Servers make a backup when they stop.
        leave::finish(&self.ctx, leave::DOWNLOADS_MAY_TAKE).await;
    }

    /// Only the servers, for somebody who does not want to wait for the rest.
    pub async fn stop_servers(&self) {
        pumice_hosting::shutdown(&self.ctx).await;
    }
}

/// Copy worlds of the Java Edition before Rust Edition opens them for the first time.
async fn back_up_worlds(ctx: Ctx, instance: String, mut worlds: Vec<String>) -> Result<()> {
    use pumice_worlds::worlds::{BackupReason, World, backup};
    const LABEL: &str = "Java Edition";
    // A world that nobody opens stays as it is, and one copy of it is enough.
    let (c, i) = (ctx.clone(), instance.clone());
    let worlds = fsx::blocking(move || {
        let copied = |folder: &String| -> Result<bool> {
            let saved = fsx::mtime_ms(&World::at(&c, &i, folder)?.level_file()).unwrap_or_default();
            Ok(backup::list(&c, &i, Some(folder))?.iter().any(|b| b.label.as_deref() == Some(LABEL) && b.created_at >= saved))
        };
        worlds.retain(|w| !copied(w).unwrap_or_default());
        Ok(worlds)
    })
    .await?;
    if worlds.is_empty() {
        return Ok(());
    }
    let title = text!("task.worlds.backupAll", "Backing up your worlds");
    let spec = TaskSpec::new("worlds.backup", title).subject(&instance);
    let task = ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        fsx::blocking(move || {
            for folder in &worlds {
                t.check()?;
                let w = World::at(&ctx, &instance, folder)?;
                // The label keeps it from being removed with the ordinary ones.
                backup::create(&ctx, &w, BackupReason::Automatic, Some(LABEL.into()), &t)?;
            }
            Ok(())
        })
        .await
    });
    ctx.tasks.wait_ok(&task.id).await.map(|_| ())
}

/// Give the crash rules of active plugins to the crash analyser, and take them back when a plugin
/// is turned off. Waits for the first game or plugin change, so that start-up does no work.
async fn share_crash_rules(ctx: Ctx) {
    use pumice_base::events::{Event, GamePhase};
    let mut rx = ctx.events.subscribe();
    let mut known: Vec<String> = vec![];
    let mut fresh = false;
    loop {
        match rx.recv().await {
            Ok(Event::PluginsChanged) => fresh = false,
            Ok(Event::Game { state }) if state.phase == GamePhase::Preparing => {}
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
        }
        if std::mem::replace(&mut fresh, true) {
            continue;
        }
        let c = ctx.clone();
        let Ok(rules) = fsx::blocking(move || Ok(pumice_extend::crash_rules(&c))).await else { continue };
        for gone in known.iter().filter(|k| !rules.iter().any(|(id, _)| id == *k)) {
            let _ = pumice_insight::crash::add_rules(&ctx, gone, &json!([]));
        }
        for (id, list) in &rules {
            if let Err(e) = pumice_insight::crash::add_rules(&ctx, id, list) {
                tracing::warn!("plugin {id}: {e}");
            }
        }
        known = rules.into_iter().map(|(id, _)| id).collect();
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
    async fn worlds_of_the_java_edition_are_copied_once() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        ctx.instances.create(pumice_base::instance::Instance::new("r".into(), "R".into(), "26.4.1".into(), None)).unwrap();
        let world = ctx.paths.game_dir("r").join("saves/W");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("level.dat"), "x").unwrap();
        let count = || pumice_worlds::worlds::backup::list(&ctx, "r", Some("W")).unwrap().len();
        for _ in 0..2 {
            back_up_worlds(ctx.clone(), "r".into(), vec!["W".into()]).await.unwrap();
            assert_eq!(count(), 1);
        }
    }

    #[tokio::test]
    async fn starting_does_no_work() {
        let dir = tempfile::tempdir().unwrap();
        let p = Pumice::open(Paths::at(dir.path())).unwrap();
        p.init();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let made: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(made, ["instances"], "no database, cache or download may be opened by init");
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
