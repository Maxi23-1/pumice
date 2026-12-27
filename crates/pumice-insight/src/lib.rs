//! Crash diagnosis, statistics, performance recording and the mod bisector.
//!
//! Everything is learnt from outside the game: the event bus, log files and what the JVM records
//! about itself. Nothing is added to an instance.

// The size is that of the shared `pumice_base::Error`; errors are rare and never on a hot path.
#![allow(clippy::result_large_err)]

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

pub mod bisect;
pub mod crash;
pub mod logs;
pub mod mods;
pub mod perf;
pub mod redact;
pub mod stats;
mod store;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    crash::register(r);
    stats::register(r);
    perf::register(r);
    bisect::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(ctx: &Ctx) {
    stats::tracker::start(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_and_schemas() {
        let mut r = Registry::default();
        register(&mut r);
        let names: Vec<_> = r.iter().map(|m| m.name).collect();
        assert_eq!(names.len(), 16, "{names:?}");
        assert!(r.export()["$defs"]["CrashAnalysis"].is_object());
        assert!(r.get("stats.delete").unwrap().destructive);
    }

    #[tokio::test]
    async fn init_touches_nothing_until_the_game_runs() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        init(&ctx);
        ctx.events.emit(Event::SettingsChanged);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!ctx.paths.db().exists());
    }
}
