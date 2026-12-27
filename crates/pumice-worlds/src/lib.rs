//! NBT, worlds, data packs, multiplayer servers and screenshots.

#![allow(clippy::result_large_err, reason = "the shared error type of pumice-base is 152 bytes")]

pub mod nbt;
pub mod region;
mod running;
pub mod screenshots;
pub mod serverlist;
pub mod servers;
pub mod worlds;

pub use servers::ping;

use pumice_base::assets::{Asset, AssetRegistry};
use pumice_base::prelude::*;

/// Add this crate's methods to the registry.
pub fn register(r: &mut Registry) {
    nbt::api::register(r);
    worlds::register(r);
    servers::register(r);
    serverlist::register(r);
    screenshots::register(r);
}

/// Add this crate's binary asset providers.
pub fn register_assets(a: &mut AssetRegistry) {
    a.add("screenshot", screenshots::asset);
    a.add("server-icon", servers::icon_asset);
    // `/world-icon/<instance>/<folder>`
    a.add("world-icon", |ctx, r| async move {
        let w = worlds::World::find(&ctx, &ctx.instances.find(r.seg(0)?)?.id, r.seg(1)?)?;
        let bytes = fsx::blocking(move || Ok(std::fs::read(w.dir.join("icon.png"))?)).await?;
        Ok(Asset { mime: "image/png", bytes, immutable: r.param("v").is_some() })
    });
}

/// Called once after start-up, on the async runtime. Must return quickly.
pub fn init(ctx: &Ctx) {
    running::watch(ctx);
}

/// `/provider/a/b` with every segment percent-encoded.
pub(crate) fn asset_path(provider: &str, segments: &[&str]) -> String {
    let mut out = format!("/{provider}");
    for s in segments {
        out.push('/');
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

/// An asset address that changes with the file, so that the UI can cache it forever.
pub(crate) fn asset_url(provider: &str, segments: &[&str], version: i64) -> String {
    format!("{}?v={version}", asset_path(provider, segments))
}

#[cfg(test)]
mod tests {
    use super::*;
    use worlds::testing;

    #[tokio::test]
    async fn methods_and_assets_work_together() {
        let (_d, ctx, id) = testing::app();
        let mut r = Registry::default();
        register(&mut r);
        let mut a = AssetRegistry::default();
        register_assets(&mut a);
        // Every schema can be generated.
        let api = r.export();
        for (space, count) in [("nbt.", 7), ("worlds.", 24), ("servers.", 9), ("serverlist.", 2), ("screenshots.", 6)] {
            let n = api["methods"].as_object().unwrap().keys().filter(|k| k.starts_with(space)).count();
            assert_eq!(n, count, "{space}");
        }

        let w = testing::old_world(&ctx, &id, "My #1 wörld");
        std::fs::write(w.dir.join("icon.png"), b"png").unwrap();
        let list = r.call(&ctx, "worlds.list", json!({ "instance": id })).await.unwrap();
        let icon = list[0]["icon"].as_str().unwrap();
        assert_eq!(a.serve(&ctx, icon).await.unwrap().bytes, b"png");

        let target = json!({"instance": id, "world": "My #1 wörld"});
        let mut p = target.clone();
        p["at"] = json!("Data.GameRules");
        let doc = r.call(&ctx, "nbt.read", p).await.unwrap();
        assert_eq!(doc["root"]["children"][0]["preview"], "false");

        let mut p = target.clone();
        p["edits"] = json!([{"op": "set", "path": "Data.SpawnY", "value": {"type": "int", "value": 99}}]);
        assert_eq!(r.call(&ctx, "nbt.apply", p).await.unwrap()["changed"], true);
        let d = r.call(&ctx, "nbt.diff", target.clone()).await.unwrap();
        assert_eq!((&d["changes"][0]["path"], &d["changes"][0]["after"]), (&json!("Data.SpawnY"), &json!("99")));
        r.call(&ctx, "nbt.undo", target.clone()).await.unwrap();

        let mut p = target.clone();
        p["chunk"] = json!([0, 0]);
        p["edits"] = json!([{"op": "set", "path": "InhabitedTime", "value": {"snbt": "5L"}}]);
        r.call(&ctx, "nbt.apply", p.clone()).await.unwrap();
        p["at"] = json!("InhabitedTime");
        assert_eq!(r.call(&ctx, "nbt.read", p).await.unwrap()["root"]["preview"], "5L");

        let t = r.call(&ctx, "worlds.backup", target).await.unwrap();
        let done = ctx.tasks.wait_ok(t["id"].as_str().unwrap()).await.unwrap();
        assert_eq!(done["world"], "My #1 wörld");

        if cfg!(windows) {
            let _open = w.lock(&ctx).unwrap();
            for path in ["saves/My #1 wörld/level.dat", "SAVES/my #1 wörld/level.dat"] {
                let p = json!({"instance": id, "path": path, "edits": [{"op": "remove", "path": "Data.Time"}]});
                assert_eq!(r.call(&ctx, "nbt.apply", p).await.unwrap_err().code, ErrorCode::Conflict);
            }
        }
        for bad in ["../../settings.json", "C:/x", "/etc/passwd"] {
            assert!(r.call(&ctx, "nbt.read", json!({"instance": id, "path": bad})).await.is_err());
        }
    }

    #[tokio::test]
    async fn a_running_game_protects_its_files() {
        use pumice_base::events::{GamePhase, GameState};
        let (_d, ctx, id) = testing::app();
        init(&ctx);
        let mut state = GameState {
            session: "s".into(),
            instance: id.clone(),
            phase: GamePhase::Running,
            pid: None,
            started_at: 0,
            spawned_at: None,
            ready_at: None,
            ended_at: None,
            exit_code: None,
            account: None,
            target: None,
            crash_report: None,
            killed: false,
        };
        let server = servers::ServerPatch { address: Some("a.b".into()), ..Default::default() };
        ctx.events.emit(Event::Game { state: state.clone() });
        while !running::is_running(&ctx, &id) {
            tokio::task::yield_now().await;
        }
        assert_eq!(servers::dat::add(&ctx, &id, &server, None).unwrap_err().code, ErrorCode::Conflict);
        state.phase = GamePhase::Exited;
        ctx.events.emit(Event::Game { state });
        while running::is_running(&ctx, &id) {
            tokio::task::yield_now().await;
        }
        servers::dat::add(&ctx, &id, &server, None).unwrap();
    }
}
