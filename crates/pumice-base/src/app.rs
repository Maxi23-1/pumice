//! The application context: one value that carries every shared service.

use crate::db::Db;
use crate::error::Result;
use crate::events::EventBus;
use crate::instance::InstanceStore;
use crate::net::Net;
use crate::paths::Paths;
use crate::settings::SettingsStore;
use crate::store::ObjectStore;
use crate::tasks::TaskManager;
use parking_lot::Mutex;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

pub type Ctx = Arc<App>;

pub struct App {
    pub paths: Arc<Paths>,
    pub settings: Arc<SettingsStore>,
    pub events: EventBus,
    pub tasks: TaskManager,
    pub net: Net,
    pub db: Arc<Db>,
    pub store: ObjectStore,
    pub instances: InstanceStore,
    ext: Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl App {
    /// Reads `settings.json` and nothing else. Everything heavier is opened on first use.
    pub fn new(paths: Paths) -> Result<Ctx> {
        std::fs::create_dir_all(paths.root())?;
        let settings = Arc::new(SettingsStore::load(paths.settings()));
        let paths = Arc::new(paths.with_instances_dir(settings.get().dirs.instances.as_deref()));
        paths.ensure()?;
        let events = EventBus::default();
        let db = Arc::new(Db::new(&paths.db()));
        Ok(Arc::new(Self {
            tasks: TaskManager::new(events.clone()),
            net: Net::new(settings.clone(), db.clone()),
            store: ObjectStore::new(paths.store()),
            instances: InstanceStore::new(paths.clone(), events.clone()),
            ext: Mutex::new(HashMap::new()),
            paths,
            settings,
            events,
            db,
        }))
    }

    /// Per-crate state, created on first use: `ctx.ext::<Processes>()`.
    pub fn ext<T: Default + Send + Sync + 'static>(&self) -> Arc<T> {
        self.ext_with(T::default)
    }

    pub fn ext_with<T: Send + Sync + 'static>(&self, init: impl FnOnce() -> T) -> Arc<T> {
        let mut map = self.ext.lock();
        let any = map.entry(TypeId::of::<T>()).or_insert_with(|| Arc::new(init())).clone();
        any.downcast::<T>().expect("entries are keyed by their own type")
    }

    /// Replace per-crate state. For tests and for wiring one crate into another.
    pub fn set_ext<T: Send + Sync + 'static>(&self, value: T) {
        self.ext.lock().insert(TypeId::of::<T>(), Arc::new(value));
    }

    /// An app rooted in a temporary folder.
    pub fn for_tests(root: &std::path::Path) -> Ctx {
        Self::new(Paths::at(root)).expect("a temporary folder is writable")
    }
}
