use super::{app, jar, server};
use crate::backup::{self, HostBackupReason};
use crate::content;
use crate::create::{self, UpdateServerParams};
use crate::model::*;
use crate::store;
use pumice_base::prelude::*;

#[tokio::test]
async fn jars_from_this_computer() {
    let (d, ctx) = app();
    let paper = server(&ctx, "paper", Software::Paper);
    let fabric = server(&ctx, "fabric", Software::Fabric);
    let vanilla = server(&ctx, "vanilla", Software::Vanilla);
    let plugin = d.path().join("Plug.jar");
    jar(&plugin, &[("plugin.yml", "name: Plug\nversion: 1.2\nmain: a.B\n")]);
    let modded = d.path().join("mod.jar");
    jar(&modded, &[("fabric.mod.json", r#"{"schemaVersion":1,"id":"mymod","version":"1.0","name":"My Mod","environment":"*"}"#)]);
    let nothing = d.path().join("lib.jar");
    jar(&nothing, &[("a.class", "x")]);

    let e = content::add_file(&ctx, &paper, plugin.clone()).await.unwrap();
    assert_eq!((e.path.as_str(), e.name.as_str(), e.version.as_str(), e.sha1.len()), ("plugins/Plug.jar", "Plug", "1.2", 40));
    assert_eq!(content::add_file(&ctx, &paper, plugin.clone()).await.unwrap_err().code, ErrorCode::Conflict, "already there");
    let no = content::add_file(&ctx, &paper, modded.clone()).await.unwrap_err();
    assert_eq!(no.code, ErrorCode::Unsupported);
    assert_eq!(no.message, "mod.jar is a Fabric mod, and Paper takes plugins");
    assert_eq!(content::add_file(&ctx, &fabric, plugin.clone()).await.unwrap_err().message, "Plug.jar is a plugin, and Fabric takes mods");
    assert!(content::add_file(&ctx, &paper, nothing).await.unwrap_err().message.contains("neither"));
    assert_eq!(content::add_file(&ctx, &vanilla, plugin.clone()).await.unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(content::add_file(&ctx, &fabric, modded.clone()).await.unwrap().path, "mods/mod.jar");

    // A hybrid takes both, each in its own folder.
    let hybrid = server(&ctx, "hybrid", Software::ArclightFabric);
    let both = d.path().join("both.jar");
    jar(
        &both,
        &[("plugin.yml", "name: B\nversion: 1\nmain: a.B\n"), ("fabric.mod.json", r#"{"schemaVersion":1,"id":"both","version":"1.0"}"#)],
    );
    for (file, want) in [("Plug.jar", "plugins/Plug.jar"), ("mod.jar", "mods/mod.jar"), ("both.jar", "mods/both.jar")] {
        assert_eq!(content::add_file(&ctx, &hybrid, d.path().join(file)).await.unwrap().path, want);
    }
    let hybrid = store::get(&ctx, "hybrid").unwrap();
    assert_eq!(content::list(&ctx, &hybrid).await.unwrap().len(), 3);

    // Plugins for Sponge are another family, and live with the mods.
    let sponge = server(&ctx, "sponge", Software::SpongeVanilla);
    let s_jar = d.path().join("s.jar");
    jar(&s_jar, &[("META-INF/sponge_plugins.json", r#"{"plugins":[{"id":"s"}]}"#)]);
    assert_eq!(content::add_file(&ctx, &sponge, s_jar.clone()).await.unwrap().path, "mods/s.jar");
    let no = content::add_file(&ctx, &sponge, d.path().join("Plug.jar")).await.unwrap_err();
    assert_eq!(no.message, "Plug.jar is a plugin for Bukkit, Spigot or Paper, which SpongeVanilla does not run");
    assert_eq!(content::add_file(&ctx, &paper, s_jar).await.unwrap_err().message, "s.jar is a plugin for Sponge, which Paper does not run");

    // Off, on, changed by hand, and gone.
    let dir = store::dir(&ctx, "paper");
    let path = vec!["plugins/Plug.jar".to_string()];
    let l = content::toggle(&ctx, &paper, path.clone(), false).await.unwrap();
    assert!(!l[0].enabled && dir.join("plugins/Plug.jar.disabled").is_file());
    let paper = store::get(&ctx, "paper").unwrap();
    std::fs::rename(dir.join("plugins/Plug.jar.disabled"), dir.join("plugins/Plug.jar")).unwrap();
    assert!(content::list(&ctx, &paper).await.unwrap()[0].enabled);
    assert!(content::remove(&ctx, &paper, vec!["plugins/../eula.txt".into()], false).await.is_err());
    assert!(content::remove(&ctx, &paper, path, true).await.unwrap().is_empty());
    assert!(!dir.join("plugins/Plug.jar").exists());
}

#[tokio::test]
async fn updates_are_checked() {
    let (_d, ctx) = app();
    let s = server(&ctx, "u", Software::Paper);
    let p = |f: &dyn Fn(&mut UpdateServerParams)| {
        let mut p = UpdateServerParams { server: "u".into(), ..Default::default() };
        f(&mut p);
        p
    };
    let new = create::update(
        &ctx,
        p(&|p| {
            p.name = Some(" Fun ".into());
            p.port = Some(25999);
            p.memory_mb = Some(1536)
        }),
    )
    .await
    .unwrap();
    assert_eq!((new.name.as_str(), new.port, new.memory_mb), ("Fun", 25999, 1536));
    let file = std::fs::read_to_string(store::dir(&ctx, "u").join("server.properties")).unwrap();
    assert_eq!(file, "server-port=25999\n");
    for bad in [
        p(&|p| p.memory_mb = Some(1)),
        p(&|p| p.memory_mb = Some(9_000_000)),
        p(&|p| p.port = Some(0)),
        p(&|p| p.name = Some(" ".into())),
        p(&|p| p.jvm_args = Some(vec!["-Da=1\n-Db".into()])),
    ] {
        assert_eq!(create::update(&ctx, bad).await.unwrap_err().code, ErrorCode::InvalidInput);
    }
    assert_eq!(store::get(&ctx, "u").unwrap().name, "Fun");
    assert!(store::find(&ctx, "fun").is_ok() && store::get(&ctx, "../u").is_err());
    drop(s);
}

#[tokio::test]
async fn copies_and_old_backups() {
    let (_d, ctx) = app();
    let mut s = server(&ctx, "d", Software::Paper);
    let dir = store::dir(&ctx, "d");
    std::fs::create_dir_all(dir.join("world/region")).unwrap();
    std::fs::write(dir.join("world/level.dat"), b"x").unwrap();
    std::fs::write(dir.join("world/session.lock"), b"x").unwrap();
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    std::fs::write(dir.join("logs/latest.log"), b"x").unwrap();
    let t = create::duplicate(&ctx, "d", Some("Copy".into())).await.unwrap();
    let c = ctx.tasks.wait_ok(&t.id).await.unwrap();
    let copy = store::get(&ctx, c["id"].as_str().unwrap()).unwrap();
    assert!(copy.id == "copy" && copy.port != s.port);
    let to = store::dir(&ctx, "copy");
    assert!(to.join("world/level.dat").exists() && !to.join("world/session.lock").exists() && !to.join("logs").exists());

    s.backups.keep = 2;
    store::save(&ctx, &s).unwrap();
    let make =
        async |reason, label: Option<&str>| backup::create(&ctx, &s, reason, label.map(String::from), &TaskCtx::silent()).await.unwrap();
    make(HostBackupReason::Manual, None).await;
    make(HostBackupReason::Scheduled, Some("keep me")).await;
    for _ in 0..4 {
        make(HostBackupReason::Scheduled, None).await;
    }
    let left = backup::list(&ctx, "d");
    assert_eq!(left.len(), 4, "two automatic ones, the named one and the one made by hand");
    assert_eq!(std::fs::read_dir(backup::dir(&ctx, "d")).unwrap().count(), 8);
    assert!(backup::due(6, 0, 6 * 3_600_000) && !backup::due(6, 1, 6 * 3_600_000) && !backup::due(0, 0, i64::MAX / 2));

    // A backup that cannot be read changes nothing.
    let b = &left[0];
    std::fs::write(backup::dir(&ctx, "d").join(format!("{}.zip", b.id)), b"broken").unwrap();
    assert!(backup::restore(&ctx, "d", &b.id, &TaskCtx::silent()).await.is_err());
    assert!(dir.join("world/level.dat").exists());
    assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".pumice")));
}
