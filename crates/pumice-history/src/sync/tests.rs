use super::units::SyncItem as Item;
use super::*;
use crate::testkit::*;
use pumice_worlds::nbt::{Compound, Compression, List, NbtFile, Tag};

fn lab() -> (tempfile::TempDir, Ctx) {
    let d = tempfile::tempdir().unwrap();
    let ctx = app(d.path());
    instance(&ctx, "new", "1.21.1");
    instance(&ctx, "same", "1.21.1");
    instance(&ctx, "old", "1.12.2");
    (d, ctx)
}
fn options(cats: &[OptionCategory]) -> Item {
    Item::Options { categories: cats.to_vec(), keys: vec![], except: vec![] }
}
fn group(ctx: &Ctx, members: &[&str], items: Vec<Item>) -> SyncGroup {
    let members = members.iter().map(|s| s.to_string()).collect();
    create(
        ctx,
        SyncCreateParams { name: "My group".into(), mode: SyncMode::Live, members, everyone: false, source: None, items, deletes: false },
    )
    .unwrap()
}
async fn sync(ctx: &Ctx, g: &SyncGroup) -> SyncReport {
    apply(ctx, &g.id, false, &TaskCtx::silent()).await.unwrap()
}
fn opt(ctx: &Ctx, id: &str, key: &str) -> Option<String> {
    get(ctx, id, "options.txt")?.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':').map(str::to_string))
}
fn servers(ctx: &Ctx, id: &str, list: &[(&str, &str, Option<&str>)]) {
    let tags = list
        .iter()
        .map(|(name, ip, icon)| {
            let mut c = Compound::new();
            c.set("name", *name);
            c.set("ip", *ip);
            if let Some(i) = icon {
                c.set("icon", *i);
            }
            c.set("unknown", 7i32);
            Tag::Compound(c)
        })
        .collect();
    let mut root = Compound::new();
    root.set("servers", List::from_items(tags).unwrap());
    NbtFile::new(root, Compression::None).save(&ctx.paths.game_dir(id).join("servers.dat")).unwrap();
}
fn names(ctx: &Ctx, id: &str) -> Vec<String> {
    let f = NbtFile::load(&ctx.paths.game_dir(id).join("servers.dat")).unwrap();
    f.compound().unwrap().list("servers").unwrap().items().iter().map(|t| t.as_compound().unwrap().str("name").unwrap()).collect()
}

#[tokio::test]
async fn options_across_versions() {
    let (_d, ctx) = lab();
    let mine = "version:3955\nfov:0.5\ngraphicsMode:1\nkey_key.jump:key.keyboard.j\nkey_key.swapOffhand:key.keyboard.g\nkey_key.jei.recipe:key.keyboard.r\nsimulationDistance:9\nresourcePacks:[\"x\"]\nlastServer:secret\n";
    put(&ctx, "new", "options.txt", mine);
    put(
        &ctx,
        "old",
        "options.txt",
        "version:1343\nfov:0.0\nfancyGraphics:false\nkey_key.jump:57\nkey_key.swapHands:33\nresourcePacks:[]\nmod.thing:5\n",
    );
    let g = group(&ctx, &["new", "old"], vec![options(&[OptionCategory::Video, OptionCategory::Keybinds])]);
    let plan = apply(&ctx, &g.id, true, &TaskCtx::silent()).await.unwrap();
    let before = tree(&ctx, "old");
    let r = sync(&ctx, &g).await;
    assert_eq!(before["options.txt"].lines().next(), Some("version:1343"));
    let after = get(&ctx, "old", "options.txt").unwrap();
    let want = "version:1343\nfov:0.5\nfancyGraphics:true\nkey_key.jump:36\nkey_key.swapHands:34\nresourcePacks:[]\nmod.thing:5\n";
    assert_eq!(after, want, "order, unknown keys and keys that are not shared stay as they were");
    assert_eq!(get(&ctx, "new", "options.txt").unwrap(), mine);
    let list = |r: &SyncReport| {
        let old = r.instances.iter().find(|i| i.instance == "old").unwrap();
        old.changes.iter().map(|c| (c.key.clone(), c.after.clone(), c.skipped.is_some())).collect::<Vec<_>>()
    };
    assert_eq!(list(&plan), list(&r), "the preview says exactly what happens");
    assert!(list(&r).iter().any(|(k, _, s)| k == "options/simulationDistance" && *s));
    assert!(list(&r).iter().any(|(k, _, s)| k == "options/key_key.jei.recipe" && *s));
    let again = sync(&ctx, &g).await;
    assert!(again.instances.is_empty() && again.history.is_none(), "{again:?}");
}

#[tokio::test]
async fn live_around_launches() {
    let (_d, ctx) = lab();
    put(&ctx, "new", "options.txt", "fov:0.0\ngamma:0.5\nrenderDistance:12\n");
    put(&ctx, "same", "options.txt", "fov:1.0\ngamma:1.0\nrenderDistance:8\n");
    let item = Item::Options { categories: vec![OptionCategory::Video], keys: vec![], except: vec!["renderDistance".into()] };
    let g = group(&ctx, &["new", "same"], vec![item]);
    // Starting the other member first still begins with the values of the source.
    live::before_launch(&ctx, "same").await.unwrap();
    assert_eq!((opt(&ctx, "same", "fov").unwrap(), opt(&ctx, "same", "renderDistance").unwrap()), ("0.0".into(), "8".into()));
    // Change one thing while playing, and another one in the other instance.
    put(&ctx, "same", "options.txt", "fov:0.7\ngamma:0.5\nrenderDistance:8\n");
    live::after_exit(&ctx, "same").await.unwrap();
    assert_eq!(opt(&ctx, "new", "fov").unwrap(), "0.0", "nobody is touched while they are not started");
    put(&ctx, "new", "options.txt", "fov:0.0\ngamma:0.1\nrenderDistance:12\n");
    live::before_launch(&ctx, "new").await.unwrap();
    assert_eq!((opt(&ctx, "new", "fov").unwrap(), opt(&ctx, "new", "gamma").unwrap()), ("0.7".into(), "0.1".into()));
    live::before_launch(&ctx, "same").await.unwrap();
    assert_eq!((opt(&ctx, "same", "fov").unwrap(), opt(&ctx, "same", "gamma").unwrap()), ("0.7".into(), "0.1".into()));

    // The same key on both sides: the newer one stays, and the other one is on record.
    put(&ctx, "new", "options.txt", "fov:0.2\ngamma:0.1\nrenderDistance:12\n");
    live::after_exit(&ctx, "new").await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    put(&ctx, "same", "options.txt", "fov:0.3\ngamma:0.1\nrenderDistance:8\n");
    live::before_launch(&ctx, "same").await.unwrap();
    live::before_launch(&ctx, "new").await.unwrap();
    assert_eq!(opt(&ctx, "new", "fov").unwrap(), "0.3");
    let h = history(&ctx, &SyncHistoryParams { group: Some(g.id.clone()), instance: None }).unwrap();
    let c: Vec<_> = h.iter().flat_map(|h| &h.conflicts).collect();
    assert_eq!((c.len(), c[0].kept.as_deref(), c[0].lost.as_deref(), c[0].lost_from.as_str()), (1, Some("0.3"), Some("0.2"), "NEW"));

    update(&ctx, serde_json::from_value(json!({ "group": g.id, "paused": true })).unwrap()).unwrap();
    put(&ctx, "new", "options.txt", "fov:0.9\n");
    live::before_launch(&ctx, "new").await.unwrap();
    live::before_launch(&ctx, "same").await.unwrap();
    assert_eq!(opt(&ctx, "same", "fov").unwrap(), "0.3");
}

#[tokio::test]
async fn servers_are_joined() {
    let (_d, ctx) = lab();
    servers(&ctx, "new", &[("Hub", "Play.Example.org", Some("ICON-A")), ("Only new", "a.net", None)]);
    servers(&ctx, "old", &[("Mine", "b.net", None), ("Hub old name", "play.example.org:25565", Some("ICON-B"))]);
    let g = group(&ctx, &["new", "old"], vec![Item::Servers]);
    sync(&ctx, &g).await;
    assert_eq!(names(&ctx, "new"), ["Hub", "Only new", "Mine"]);
    assert_eq!(names(&ctx, "old"), ["Mine", "Hub", "Only new"]);
    let f = NbtFile::load(&ctx.paths.game_dir("old").join("servers.dat")).unwrap();
    let hub = f.compound().unwrap().list("servers").unwrap().get(1).unwrap().as_compound().unwrap().clone();
    assert_eq!((hub.str("icon").unwrap().as_str(), hub.int("unknown")), ("ICON-B", Some(7)), "its own icon and unknown tags stay");
    // Removing one here neither brings it back here nor removes it there.
    servers(&ctx, "new", &[("Hub", "play.example.org", None), ("Mine", "b.net", None)]);
    sync(&ctx, &g).await;
    sync(&ctx, &g).await;
    assert_eq!((names(&ctx, "new").len(), names(&ctx, "old").len()), (2, 3));
    // With `deletes`, it goes everywhere.
    update(&ctx, serde_json::from_value(json!({ "group": g.id, "deletes": true })).unwrap()).unwrap();
    servers(&ctx, "new", &[("Hub", "play.example.org", None)]);
    sync(&ctx, &g).await;
    assert_eq!(names(&ctx, "old"), ["Hub", "Only new"]);
}

#[tokio::test]
async fn config_files_join_line_by_line() {
    let (_d, ctx) = lab();
    let base = "[a]\nx = 1\n\n[b]\ny = 1\n\n[c]\nz = 1\n";
    put(&ctx, "new", "config/m.toml", base);
    put(&ctx, "new", "config/n.toml", "k = 1\n");
    put(&ctx, "new", "config/skip.json", "{}");
    let g = group(&ctx, &["new", "same"], vec![Item::Config { paths: vec!["config/*.toml".into()] }]);
    sync(&ctx, &g).await;
    assert_eq!(get(&ctx, "same", "config/m.toml").unwrap(), base);
    assert!(get(&ctx, "same", "config/skip.json").is_none());
    put(&ctx, "new", "config/m.toml", &base.replace("x = 1", "x = 2"));
    put(&ctx, "same", "config/m.toml", &base.replace("z = 1", "z = 3"));
    let r = sync(&ctx, &g).await;
    assert!(r.conflicts.is_empty(), "different places do not clash");
    for i in ["new", "same"] {
        assert_eq!(get(&ctx, i, "config/m.toml").unwrap(), base.replace("x = 1", "x = 2").replace("z = 1", "z = 3"));
    }
    std::fs::write(ctx.paths.game_dir("same").join("config/n.toml"), "k = 2 # edited in place\n").unwrap();
    assert_eq!(get(&ctx, "new", "config/n.toml").unwrap(), "k = 1\n", "the two never share an editable file");
}

#[tokio::test]
async fn undo_and_history() {
    let (_d, ctx) = lab();
    put(&ctx, "new", "options.txt", "fov:0.0\nao:true\n");
    put(&ctx, "old", "options.txt", "fov:1.0\nao:1\n");
    put(&ctx, "new", "resourcepacks/P.zip", "pack");
    put(&ctx, "old", "resourcepacks/Q.zip", "other");
    let g = group(&ctx, &["new", "old"], vec![options(&[OptionCategory::Video]), Item::ResourcePacks { names: vec![] }]);
    let before = tree(&ctx, "old");
    let r = sync(&ctx, &g).await;
    assert_eq!(opt(&ctx, "old", "fov").unwrap(), "0.0");
    assert!(get(&ctx, "old", "resourcepacks/P.zip").is_some() && get(&ctx, "new", "resourcepacks/Q.zip").is_some());
    let id = r.history.unwrap();
    undo(&ctx, &id, &TaskCtx::silent()).await.unwrap();
    assert_eq!(tree(&ctx, "old"), before);
    assert!(get(&ctx, "new", "resourcepacks/Q.zip").is_none());
    assert!(undo(&ctx, &id, &TaskCtx::silent()).await.is_err());
    // The next launch does not do it again behind the player's back.
    live::before_launch(&ctx, "old").await.unwrap();
    assert_eq!(tree(&ctx, "old"), before);
    // Until the group moves on.
    put(&ctx, "new", "options.txt", "fov:0.25\nao:true\n");
    live::after_exit(&ctx, "new").await.unwrap();
    live::before_launch(&ctx, "old").await.unwrap();
    assert_eq!(opt(&ctx, "old", "fov").unwrap(), "0.25");
    assert!(history(&ctx, &SyncHistoryParams::default()).unwrap().iter().any(|h| h.undone));
}

#[tokio::test]
async fn one_time_copies_and_mods() {
    let (_d, ctx) = lab();
    jar(&ctx, "new", "mods/a-1.jar", "a", "1", &[]);
    jar(&ctx, "new", "mods/b-1.jar.disabled", "b", "1", &[]);
    jar(&ctx, "same", "mods/a-0.9.jar", "a", "0.9", &[]);
    jar(&ctx, "same", "mods/own.jar", "own", "1", &[]);
    let p = SyncCopyParams { from: "new".into(), to: vec!["same".into(), "old".into()], items: vec![Item::Mods { projects: vec![] }] };
    let plan = copy_once(&ctx, &p, true, &TaskCtx::silent()).await.unwrap();
    assert!(get(&ctx, "same", "mods/a-1.jar").is_none(), "a preview changes nothing");
    assert!(plan.instances[1].changes.iter().all(|c| c.skipped.is_some()), "a file for 1.21 has no place in 1.12");
    copy_once(&ctx, &p, false, &TaskCtx::silent()).await.unwrap();
    let files: Vec<String> = tree(&ctx, "same").into_keys().collect();
    assert_eq!(files, ["mods/a-1.jar", "mods/b-1.jar.disabled", "mods/own.jar"]);
    let lock = ContentLock::load(&ctx, "same").unwrap();
    assert_eq!((lock.entries.len(), lock.get("mods/b-1.jar").unwrap().enabled), (3, false));
    assert!(tree(&ctx, "old").is_empty());
}

#[tokio::test]
async fn catalogue_and_limits() {
    let (_d, ctx) = lab();
    put(&ctx, "new", "options.txt", "fov:0.0\nkey_key.jump:key.keyboard.space\nlastServer:x\n");
    jar(&ctx, "new", "mods/sodium.jar", "sodium", "1", &[]);
    put(&ctx, "new", "config/sodium-options.json", "{}");
    put(&ctx, "new", "screenshots/a.png", "png");
    pumice_content::scan::scan(&ctx, "new").await.unwrap();
    let c = catalogue(&ctx, &ctx.instances.get("new").unwrap()).unwrap();
    let titles: Vec<&str> = c.items.iter().map(|i| i.title.en.as_str()).collect();
    assert_eq!(titles, ["Key bindings", "Video", "All mods", "Screenshots", "Settings of all mods", "Mod sodium (sodium-options.json)"]);
    for bad in ["options.txt", "../x", "mods/a.jar", "saves", "*", "logs/x"] {
        assert!(Item::Path { path: bad.into() }.check().is_err(), "{bad}");
    }
    assert!(Item::Config { paths: vec!["mods".into()] }.check().is_err());
    assert!(
        create(
            &ctx,
            SyncCreateParams {
                name: "x".into(),
                mode: SyncMode::Live,
                members: vec!["new".into(), "NEW".into()],
                everyone: false,
                source: None,
                items: vec![Item::Servers],
                deletes: false
            }
        )
        .is_err()
    );
}

#[tokio::test]
async fn everyone_takes_in_instances_made_later() {
    let d = tempfile::tempdir().unwrap();
    let ctx = app(d.path());
    let p = SyncCreateParams {
        name: "All".into(),
        mode: SyncMode::Live,
        members: vec![],
        everyone: true,
        source: None,
        items: vec![options(&[OptionCategory::Keybinds])],
        deletes: false,
    };
    // Made before there is any instance, as the first start does.
    let g = create(&ctx, p).unwrap();
    assert!(g.members.is_empty());
    instance(&ctx, "one", "1.21.1");
    put(&ctx, "one", "options.txt", "version:3955\nkey_key.jump:key.keyboard.j\n");
    live::before_launch(&ctx, "one").await.unwrap();
    live::after_exit(&ctx, "one").await.unwrap();
    instance(&ctx, "two", "1.21.1");
    assert_eq!(load(&ctx, &g.id).unwrap().members.len(), 2);
    live::before_launch(&ctx, "two").await.unwrap();
    assert_eq!(opt(&ctx, "two", "key_key.jump").as_deref(), Some("key.keyboard.j"));
}
