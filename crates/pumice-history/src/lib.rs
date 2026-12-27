//! Instance timeline with branches, selective syncing between instances, and the A/B lab.

// The size is that of the shared `pumice_base::Error`; errors are rare and never on a hot path.
#![allow(clippy::result_large_err)]

pub mod files;
pub mod lab;
pub mod scratch;
pub mod sync;
#[cfg(test)]
mod testkit;
pub mod textdiff;
pub mod timeline;
mod watch;

use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

pub use watch::before_launch;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    timeline::register(r);
    sync::register(r);
    lab::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(_a: &mut AssetRegistry) {}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(ctx: &Ctx) {
    watch::start(ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;
    use pumice_base::events::{GamePhase, GameState};
    use std::time::Duration;
    use timeline::repo::OutcomeResult;

    #[test]
    fn methods_and_schemas() {
        let mut r = Registry::default();
        register(&mut r);
        let count = |ns: &str| r.iter().filter(|m| m.name.starts_with(ns)).count();
        assert_eq!((count("timeline."), count("sync."), count("lab.")), (18, 10, 7));
        let all = r.export();
        assert!(all["$defs"]["TimelineDiff"].is_object() && all["$defs"]["LabResult"].is_object());
        assert!(r.get("timeline.restore").unwrap().task);
    }

    #[tokio::test]
    async fn init_touches_nothing() {
        let d = tempfile::tempdir().unwrap();
        let ctx = app(d.path());
        let files = || walkdir::WalkDir::new(d.path()).into_iter().count();
        let before = files();
        init(&ctx);
        ctx.events.emit(Event::SettingsChanged);
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(files(), before);
    }

    /// Hook, launch, end of the game and numbers, the way the other crates cause them.
    #[tokio::test]
    async fn a_day_in_the_life() {
        let d = tempfile::tempdir().unwrap();
        let ctx = app(d.path());
        instance(&ctx, "a", "1.21.1");
        instance(&ctx, "b", "1.21.1");
        jar(&ctx, "a", "mods/x.jar", "x", "1", &[]);
        put(&ctx, "a", "options.txt", "fov:0.0\n");
        init(&ctx);
        pumice_base::hooks::before_change(&ctx, "a", text!("timeline.reason.plugin", "Before the plugin P changed files")).await;
        let list = |id: &'static str| {
            let c = ctx.clone();
            fsx::blocking(move || timeline::list(&c, id))
        };
        assert_eq!(list("a").await.unwrap().entries[0].author, timeline::repo::Author::Plugin);

        let options =
            sync::units::SyncItem::Options { categories: vec![sync::catalog::OptionCategory::Video], keys: vec![], except: vec![] };
        let p = sync::SyncCreateParams {
            name: "g".into(),
            mode: sync::SyncMode::Live,
            members: vec!["a".into(), "b".into()],
            everyone: false,
            source: None,
            items: vec![options],
            deletes: false,
        };
        sync::create(&ctx, p).unwrap();
        jar(&ctx, "a", "mods/y.jar", "y", "1", &[]);
        let hook = ctx.ext::<pumice_game::launch::BeforeLaunch>();
        (hook.0)(ctx.clone(), "a".into()).await.unwrap();
        assert_eq!(list("a").await.unwrap().entries[0].changes.mods_added, 1, "what is about to run is on record");

        let mut s = GameState {
            session: "run".into(),
            instance: "a".into(),
            phase: GamePhase::Running,
            pid: None,
            started_at: 1000,
            spawned_at: Some(1000),
            ready_at: Some(21_000),
            ended_at: None,
            exit_code: None,
            account: None,
            target: None,
            crash_report: None,
            killed: false,
        };
        ctx.events.emit(Event::Game { state: s.clone() });
        let until = |want: OutcomeResult| {
            let c = ctx.clone();
            async move {
                for _ in 0..200 {
                    let c2 = c.clone();
                    let l = fsx::blocking(move || timeline::repo::Repo::new(&c2, "a").all()).await.unwrap();
                    if l.last().and_then(|s| s.outcomes.last()).is_some_and(|o| o.result == want) {
                        return l.last().unwrap().outcomes[0].clone();
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                panic!("never {want:?}");
            }
        };
        until(OutcomeResult::Running).await;
        // The player changes a setting while playing.
        put(&ctx, "a", "options.txt", "fov:0.5\n");
        (s.phase, s.ended_at) = (GamePhase::Exited, Some(81_000));
        ctx.events.emit(Event::Game { state: s });
        let o = until(OutcomeResult::Worked).await;
        assert_eq!((o.startup_ms, o.play_secs), (Some(20_000), 60));
        for _ in 0..200 {
            before_launch(&ctx, "b").await.unwrap();
            if get(&ctx, "b", "options.txt").is_some_and(|t| t.contains("fov:0.5")) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the setting never reached the other instance");
    }
}
