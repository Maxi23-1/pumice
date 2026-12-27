//! Per-process state of the crate, created on first use.

use crate::builtin::Builtin;
use crate::catalogue::Catalogue;
use crate::records::Records;
use crate::vault::SecretStore;
use crate::wiring::Wiring;
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::time::Instant;

pub struct State {
    pub records: Records,
    pub vault: Arc<SecretStore>,
    /// One refresh at a time per account.
    refreshing: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Players whose picture could not be found, and when to ask again.
    pub unknown_players: Mutex<HashMap<String, Instant>>,
    /// Serialises changes of the wardrobe index.
    pub wardrobe: Mutex<()>,
    pub builtin: Mutex<Builtin>,
    pub catalogue: Catalogue,
}

impl State {
    pub fn refresh_lock(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.refreshing.lock().entry(id.to_owned()).or_default().clone()
    }
}

pub fn state(ctx: &Ctx) -> Arc<State> {
    // Read first: `ext_with` holds the lock that `ext` needs.
    let wiring = ctx.ext::<Wiring>();
    ctx.ext_with(|| State {
        records: Records::new(ctx.paths.root()),
        vault: Arc::new(SecretStore::new(ctx.paths.root(), wiring.keys.clone())),
        refreshing: Mutex::default(),
        unknown_players: Mutex::default(),
        wardrobe: Mutex::default(),
        builtin: Mutex::default(),
        catalogue: Catalogue::default(),
    })
}
