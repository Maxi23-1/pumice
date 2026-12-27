//! Fixtures are generated from the documented formats, never copied from a real install.

use super::run::{ImportMode, ImportParams, ImportResult};
use super::*;
use pumice_base::content::ContentLock;
use pumice_base::instance::{GameKind, JavaChoice, LoaderKind};
use pumice_base::rusqlite::Connection;
use pumice_base::settings::MemoryChoice;
use pumice_base::zipx;
use std::collections::BTreeMap;

struct Lab {
    ctx: Ctx,
    dir: tempfile::TempDir,
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(&dir.path().join("app"));
        ctx.set_ext(Env::at(&dir.path().join("pc")));
        Self { ctx, dir }
    }
    fn pc(&self, rel: &str) -> PathBuf {
        self.dir.path().join("pc").join(rel)
    }
    fn write(&self, rel: &str, text: &str) {
        fsx::write_atomic(&self.pc(rel), text.as_bytes()).unwrap();
    }
    fn jar(&self, rel: &str, id: &str) {
        let mut z = zipx::Writer::create(&self.pc(rel)).unwrap();
        z.add_bytes("fabric.mod.json", format!(r#"{{"schemaVersion":1,"id":"{id}","version":"1","name":"{id}"}}"#).as_bytes()).unwrap();
        z.finish().unwrap();
    }
    async fn scan(&self, launcher: Launcher) -> Vec<SourceInstance> {
        super::scan(&self.ctx, ScanParams { launcher, path: None, sizes: true }).await.unwrap()
    }
    async fn import(&self, launcher: Launcher) -> ImportResult {
        self.import_with(ImportParams { launcher, path: None, instances: None, mode: ImportMode::Copy, settings: true, playtime: true })
            .await
    }
    async fn import_with(&self, p: ImportParams) -> ImportResult {
        // The other launcher's folder must look the same afterwards, down to the dates.
        let before = snapshot(&self.dir.path().join("pc"));
        let r = run::run(&self.ctx, p, &TaskCtx::silent()).await.unwrap();
        assert_eq!(before, snapshot(&self.dir.path().join("pc")), "an import changed the original");
        r
    }
    fn game(&self, id: &str) -> PathBuf {
        self.ctx.paths.game_dir(id)
    }
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (u64, Option<i64>)> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| (e.path().to_path_buf(), (e.metadata().unwrap().len(), fsx::mtime_ms(e.path()))))
        .collect()
}

const PRISM: &str = "data/PrismLauncher";

fn prism(l: &Lab) {
    let r = |s: &str| format!("{PRISM}/{s}");
    l.write(
        &r("prismlauncher.cfg"),
        "[General]\nInstanceDir=instances\nMaxMemAlloc=5000\nMinMemAlloc=600\nJvmArgs=-XX:+UseZGC -javaagent:x\nPreLaunchCommand=calc\n",
    );
    l.write(&r("accounts.json"), "SECRET");
    l.write(&r("icons/cube.png"), "png");
    l.write(&r("instgroups.json"), r#"{"formatVersion":"1","groups":{"Friends":{"hidden":false,"icon":"x","instances":["one"]}}}"#);
    let i = |s: &str| format!("{PRISM}/instances/one/{s}");
    l.write(&i("instance.cfg"), "[General]\nConfigVersion=1.3\nname=One ☺\nnotes=hi\\nthere\niconKey=cube\nlastLaunchTime=1700000000000\ntotalTimePlayed=3600\nOverrideMemory=true\nMinMemAlloc=1000\nMaxMemAlloc=4000\nOverrideJavaArgs=true\nJvmArgs=-Dok=1 -agentpath:evil\nManagedPack=true\nManagedPackType=modrinth\nManagedPackID=proj\nManagedPackVersionID=ver\nInstanceAccountId=SECRET\n");
    l.write(&i("mmc-pack.json"), r#"{"components":[{"uid":"org.lwjgl3","version":"3"},{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.5"},{"uid":"custom.thing","version":"1"}],"formatVersion":1}"#);
    l.jar(&i("minecraft/mods/alpha.jar"), "alpha");
    l.jar(&i("minecraft/mods/beta.jar.disabled"), "beta");
    l.write(&i("minecraft/mods/.index/alpha.pw.toml"), "name = \"A\"\nfilename = \"alpha.jar\"\n[download]\nmode = \"url\"\n[update.modrinth]\nmod-id = \"projalpha\"\nversion = \"veralpha\"\n");
    l.write(&i("minecraft/mods/.index/beta.pw.toml"), "filename = \"beta.jar\"\n[update.curseforge]\nproject-id = 12\nfile-id = 34\n");
    for (p, t) in [
        ("options.txt", "fov:1"),
        ("servers.dat", "x"),
        ("saves/W/level.dat", "x"),
        ("screenshots/a.png", "x"),
        ("config/a.toml", "1"),
        ("logs/latest.log", "JUNK"),
        ("crash-reports/a.txt", "JUNK"),
        (".fabric/remappedJars/a.jar", "JUNK"),
        ("natives/a.dll", "JUNK"),
        ("config/ias.json", "SECRET"),
        ("launcher_accounts.json", "SECRET"),
        ("essential/microsoft_accounts.json", "SECRET"),
        ("config/discord_token.txt", "SECRET"),
        ("usercache.json", "SECRET"),
    ] {
        l.write(&i(&format!("minecraft/{p}")), t);
    }
}

#[tokio::test]
async fn prism_from_detect_to_undo() {
    let l = Lab::new();
    prism(&l);
    let d = detect(&l.ctx, DetectParams::default()).await.unwrap();
    assert_eq!((d.len(), d[0].launcher, d[0].instances), (1, Launcher::Prism, 1));

    let s = l.scan(Launcher::Prism).await;
    let one = &s[0];
    assert_eq!(
        (one.name.as_str(), one.mc_version.as_deref(), one.group.as_deref(), one.play_time_secs),
        ("One ☺", Some("1.21.1"), Some("Friends"), 3600)
    );
    assert_eq!((one.mods, one.worlds, one.imported.is_none(), one.icon.as_deref()), (2, 1, true, Some("data:image/png;base64,cG5n")));
    assert_eq!(one.warnings.len(), 2, "a refused argument and a custom component");

    let r = l.import(Launcher::Prism).await;
    assert!(r.instances[0].error.is_none(), "{:?}", r.instances[0].error);
    let id = r.instances[0].instance.clone().unwrap();
    let i = l.ctx.instances.get(&id).unwrap();
    assert_eq!(
        (i.name.as_str(), i.notes.as_str(), i.group.as_deref(), i.play_time_secs, i.last_played),
        ("One ☺", "hi\nthere", Some("Friends"), 3600, Some(1_700_000_000_000))
    );
    assert_eq!(i.overrides.memory, Some(MemoryChoice::Fixed { min_mb: 1000, max_mb: 4000 }));
    assert_eq!((i.overrides.jvm_args.clone(), i.java.clone()), (Some(vec!["-Dok=1".to_string()]), JavaChoice::Auto));
    assert_eq!(i.pack.as_ref().unwrap().project_id.as_deref(), Some("proj"));
    assert!(i.look.icon.as_ref().unwrap().starts_with("file:icon-"));
    assert_eq!(l.scan(Launcher::Prism).await[0].imported.as_deref(), Some(id.as_str()));

    let g = l.game(&id);
    for kept in [
        "options.txt",
        "servers.dat",
        "saves/W/level.dat",
        "screenshots/a.png",
        "config/a.toml",
        "mods/alpha.jar",
        "mods/beta.jar.disabled",
    ] {
        assert!(g.join(kept).is_file(), "{kept}");
    }
    for e in walkdir::WalkDir::new(l.dir.path().join("app")).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let text = String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned();
        assert!(!text.contains("SECRET") && !text.contains("JUNK"), "{} was taken over", e.path().display());
    }
    let lock = ContentLock::load(&l.ctx, &id).unwrap();
    let o = |p: &str| lock.get(p).unwrap().origin.clone().map(|o| (o.provider, o.project_id, o.version_id)).unwrap();
    assert_eq!(o("mods/alpha.jar"), ("modrinth".into(), "projalpha".into(), "veralpha".into()));
    assert_eq!(o("mods/beta.jar"), ("curseforge".into(), "12".into(), "34".into()));

    // Editing our copy leaves the original alone.
    std::fs::write(g.join("options.txt"), "fov:2").unwrap();
    assert_eq!(std::fs::read_to_string(l.pc(&format!("{PRISM}/instances/one/minecraft/options.txt"))).unwrap(), "fov:1");

    let h = history::list(&l.ctx).await.unwrap();
    assert_eq!((h.len(), h[0].id.as_str(), h[0].undone_at), (1, r.id.as_deref().unwrap(), None));
    let undo = |force| history::undo(&l.ctx, UndoParams { id: h[0].id.clone(), force, permanent: false });
    let e = undo(false).await.unwrap_err();
    assert_eq!((e.code, &e.details.unwrap()["changed"][0]), (ErrorCode::Conflict, &json!("One ☺")));
    assert!(g.is_dir());
    assert_eq!(undo(true).await.unwrap().removed, std::slice::from_ref(&id));
    assert!(!g.exists() && l.ctx.instances.get(&id).is_err());
    assert!(undo(true).await.is_err(), "only once");
    assert!(l.pc(PRISM).join("instances/one/minecraft/options.txt").is_file());

    // Unchanged imports need no confirmation, and a new instance with an old id is not touched.
    let r = l.import(Launcher::Prism).await;
    let id = r.instances[0].instance.clone().unwrap();
    let u = history::undo(&l.ctx, UndoParams { id: r.id.unwrap(), force: false, permanent: false }).await.unwrap();
    assert_eq!(u.removed, std::slice::from_ref(&id));
    let r = l.import(Launcher::Prism).await;
    crate::util::delete_instance(&l.ctx, &id, true).unwrap();
    l.ctx.instances.create(Instance::new(id.clone(), "Another".into(), "1.8.9".into(), None)).unwrap();
    let u = history::undo(&l.ctx, UndoParams { id: r.id.unwrap(), force: true, permanent: false }).await.unwrap();
    assert_eq!((u.removed.len(), u.missing), (0, vec![id.clone()]));
    assert!(l.ctx.instances.get(&id).is_ok());
}

#[tokio::test]
async fn global_settings_apply_and_revert() {
    let l = Lab::new();
    prism(&l);
    let get = |apply| settings(&l.ctx, SettingsParams { launcher: Launcher::Prism, path: None, apply });
    let g = get(false).await.unwrap();
    assert_eq!((g.min_mb, g.max_mb, g.jvm_args.clone()), (Some(600), Some(5000), vec!["-XX:+UseZGC".to_string()]));
    assert_eq!(g.left_out, ["-javaagent:x", "PreLaunchCommand"]);
    let before = l.ctx.settings.get().game.clone();
    assert!(get(true).await.unwrap().applied);
    assert_eq!(l.ctx.settings.get().game.memory, MemoryChoice::Fixed { min_mb: 600, max_mb: 5000 });
    assert!(l.ctx.settings.get().game.pre_launch.is_empty());
    let h = history::list(&l.ctx).await.unwrap();
    assert!(h[0].settings);
    assert!(history::undo(&l.ctx, UndoParams { id: h[0].id.clone(), force: false, permanent: false }).await.unwrap().settings_restored);
    assert_eq!(l.ctx.settings.get().game, before);
}

#[tokio::test]
async fn old_multimc_forks_and_extra_folders() {
    let l = Lab::new();
    // MultiMC: no section, groups beside the instances, no component file.
    l.write("home/MultiMC/multimc.cfg", "InstanceDir=inst\n");
    l.write("home/MultiMC/inst/old/instance.cfg", "name=Old\nIntendedVersion=1.7.10\nForgeVersion=10.13.4.1614\n");
    l.write("home/MultiMC/inst/old/.minecraft/config/a.cfg", "1");
    l.write("home/MultiMC/inst/instgroups.json", r#"{"formatVersion":"1","groups":{"G":{"hidden":true,"instances":["old"]}}}"#);
    // A fork nobody told us about, with a second instances folder.
    let more = l.pc("elsewhere");
    let list = serde_json::to_string(&[more.display().to_string()]).unwrap().replace('\\', "\\\\").replace('"', "\\\"");
    l.write("data/SomeFork/somefork.cfg", &format!("[General]\nAdditionalInstanceDirs=\"{list}\"\n"));
    l.write("data/SomeFork/instances/a/instance.cfg", "[General]\nname=A\n");
    l.write("elsewhere/b/instance.cfg", "[General]\nname=B\n");
    l.write(
        "elsewhere/b/mmc-pack.json",
        r#"{"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.minecraftforge","version":"47.2.0"}]}"#,
    );
    // Not a launcher: a folder with a setting file of the same name.
    l.write("data/Other/other.cfg", "x=1");

    let d = detect(&l.ctx, DetectParams::default()).await.unwrap();
    let mut got: Vec<_> = d.iter().map(|d| (d.launcher, d.name.as_str(), d.instances)).collect();
    got.sort();
    assert_eq!(got, [(Launcher::Multimc, "MultiMC", 1), (Launcher::PrismFork, "SomeFork", 2)]);
    let s = l.scan(Launcher::Multimc).await;
    assert_eq!(
        (s[0].mc_version.as_deref(), s[0].loader.as_ref().unwrap().version.as_str(), s[0].group.as_deref()),
        (Some("1.7.10"), "10.13.4.1614", Some("G"))
    );

    // One without a version fails on its own; the other is imported.
    let r = l.import(Launcher::PrismFork).await;
    let by = |n: &str| r.instances.iter().find(|i| i.name == n).unwrap();
    assert_eq!(by("A").error.as_ref().unwrap().code, ErrorCode::Unsupported);
    assert!(by("B").instance.is_some());
    assert_eq!(l.ctx.instances.list().len(), 1);
}

/// Both schemas of the Modrinth App, with the rows only in the write-ahead log.
fn modrinth_db(l: &Lab, new: bool) -> Connection {
    let root = l.pc("data/ModrinthApp");
    std::fs::create_dir_all(root.join("profiles")).unwrap();
    let c = Connection::open(root.join("app.db")).unwrap();
    c.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
         CREATE TABLE minecraft_users (access_token TEXT); INSERT INTO minecraft_users VALUES ('SECRET');
         CREATE TABLE settings (id INTEGER, custom_dir TEXT, mc_memory_max INTEGER, mc_game_resolution_x INTEGER, mc_game_resolution_y INTEGER,
            mc_force_fullscreen INTEGER, extra_launch_args JSONB, hook_pre_launch TEXT, hook_wrapper TEXT, hook_post_exit TEXT);
         INSERT INTO settings VALUES (0, NULL, 6000, 1600, 900, 0, jsonb('[\"-Da=1\",\"-javaagent:x\"]'), 'calc', NULL, '');",
    )
    .unwrap();
    if new {
        c.execute_batch(
            "CREATE TABLE instances (id TEXT, path TEXT, name TEXT, icon_path TEXT, applied_content_set_id TEXT, install_stage TEXT, created INTEGER, last_played INTEGER, submitted_time_played INTEGER, recent_time_played INTEGER);
             CREATE TABLE instance_content_sets (id TEXT, instance_id TEXT, game_version TEXT, loader TEXT, loader_version TEXT);
             CREATE TABLE instance_links (instance_id TEXT, link_kind TEXT, modrinth_project_id TEXT, modrinth_version_id TEXT);
             CREATE TABLE instance_groups (id TEXT, name TEXT); CREATE TABLE instance_group_memberships (instance_id TEXT, group_id TEXT);
             CREATE TABLE instance_launch_overrides (instance_id TEXT, overrides JSONB);
             INSERT INTO instances VALUES ('i1','folder','Pretty name',NULL,'c1','installed',1700000000,1700000100,60,40), ('i2','half','Half',NULL,NULL,'pack_installing',0,NULL,0,0), ('i3','../../evil','Evil',NULL,NULL,'installed',0,NULL,0,0);
             INSERT INTO instance_content_sets VALUES ('c1','i1','1.21.1','neoforge','21.1.200');
             INSERT INTO instance_links VALUES ('i1','modpack','projproj','ververve');
             INSERT INTO instance_groups VALUES ('g','Group'); INSERT INTO instance_group_memberships VALUES ('i1','g');
             INSERT INTO instance_launch_overrides VALUES ('i1', jsonb('{\"memory\":{\"maximum\":7000},\"game_resolution\":[800,600],\"extra_launch_args\":[\"-Db=2\"],\"hooks\":{\"wrapper\":\"x\"}}'));",
        )
        .unwrap();
    } else {
        c.execute_batch(
            "CREATE TABLE profiles (path TEXT, install_stage TEXT, name TEXT, icon_path TEXT, game_version TEXT, mod_loader TEXT, mod_loader_version TEXT, groups JSONB, linked_project_id TEXT, linked_version_id TEXT,
                created INTEGER, last_played INTEGER, submitted_time_played INTEGER, recent_time_played INTEGER, override_java_path TEXT, override_extra_launch_args JSONB, override_mc_memory_max INTEGER,
                override_mc_game_resolution_x INTEGER, override_mc_game_resolution_y INTEGER, override_hook_pre_launch TEXT, override_hook_wrapper TEXT, override_hook_post_exit TEXT);
             INSERT INTO profiles VALUES ('folder','installed','Pretty name',NULL,'1.21.1','neoforge','21.1.200',jsonb('[\"Group\"]'),'projproj','ververve',1700000000,1700000100,60,40,NULL,jsonb('[\"-Db=2\"]'),7000,800,600,NULL,'x',NULL);",
        )
        .unwrap();
    }
    l.write("data/ModrinthApp/profiles/folder/options.txt", "x");
    std::fs::create_dir_all(root.join("profiles/half")).unwrap();
    c
}

#[tokio::test]
async fn modrinth_app_both_schemas() {
    for new in [true, false] {
        let l = Lab::new();
        // Kept open, as the app would: the rows are not in the main file yet.
        let _app = modrinth_db(&l, new);
        assert!(l.pc("data/ModrinthApp/app.db-wal").metadata().unwrap().len() > 0);
        let d = detect(&l.ctx, DetectParams::default()).await.unwrap();
        assert_eq!((d[0].launcher, d[0].instances), (Launcher::ModrinthApp, 2));
        let s = l.scan(Launcher::ModrinthApp).await;
        assert_eq!(s.len(), 1, "half-installed ones and unsafe paths are left out");
        let i = &s[0];
        assert_eq!(
            (i.id.as_str(), i.name.as_str(), i.play_time_secs, i.last_played, i.group.as_deref()),
            ("folder", "Pretty name", 100, Some(1_700_000_100_000), Some("Group"))
        );
        let r = l.import(Launcher::ModrinthApp).await;
        let i = l.ctx.instances.get(r.instances[0].instance.as_ref().unwrap()).unwrap();
        assert_eq!(
            (i.loader.as_ref().unwrap().kind, i.overrides.width, i.overrides.jvm_args.clone()),
            (LoaderKind::Neoforge, Some(800), Some(vec!["-Db=2".to_string()])),
            "new schema: {new}"
        );
        assert_eq!(i.overrides.memory, Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 7000 }));
        assert!(i.overrides.wrapper.is_none() && r.instances[0].warnings.iter().any(|w| w.en.contains("wrapper")));
        let g = settings(&l.ctx, SettingsParams { launcher: Launcher::ModrinthApp, path: None, apply: false }).await.unwrap();
        assert_eq!(
            (g.max_mb, g.width, g.jvm_args, g.left_out),
            (Some(6000), Some(1600), vec!["-Da=1".to_string()], vec!["-javaagent:x".to_string(), "pre_launch".into()])
        );
        assert_eq!(std::fs::read_dir(l.ctx.paths.tmp()).unwrap().count(), 0, "the copy of the database is deleted");
    }
}

#[test]
fn modrinth_queries_never_name_login_tables() {
    let source = include_str!("modrinth.rs");
    for table in ["minecraft_users", "modrinth_users", "device_tokens", "SELECT *"] {
        assert!(!source.contains(table), "{table}");
    }
}

#[tokio::test]
async fn curseforge_app() {
    let l = Lab::new();
    let r = "home/curseforge/minecraft/Instances";
    l.write(&format!("{r}/A/minecraftinstance.json"), r#"{"name":"Cf","gameVersion":"1.20.1","baseModLoader":{"name":"forge-47.2.0","minecraftVersion":"1.20.1","versionJson":"{}"},"isMemoryOverride":true,"allocatedMemory":6144,
        "lastPlayed":"2024-01-02T03:04:05.123Z","playedCount":5,"projectID":7,"fileID":8,"installedAddons":[{"addonID":11,"installedFile":{"id":22,"fileName":"x.jar","FileNameOnDisk":"disk.jar"}}]}"#);
    l.jar(&format!("{r}/A/mods/disk.jar"), "x");
    l.write(
        &format!("{r}/B/minecraftinstance.json"),
        r#"{"name":"Vanilla","gameVersion":"1.21","baseModLoader":null,"lastPlayed":"0001-01-01T00:00:00","allocatedMemory":9000}"#,
    );
    let s = l.scan(Launcher::Curseforge).await;
    assert_eq!(
        (s.len(), s[0].name.as_str(), s[0].last_played, s[1].loader.is_none(), s[1].last_played),
        (2, "Cf", Some(1_704_164_645_123), true, None)
    );
    let out = l.import(Launcher::Curseforge).await;
    let id = out.instances[0].instance.clone().unwrap();
    let i = l.ctx.instances.get(&id).unwrap();
    assert_eq!((i.launches, i.pack.as_ref().unwrap().version_id.as_deref()), (5, Some("8")));
    let o = ContentLock::load(&l.ctx, &id).unwrap().entries[0].origin.clone().unwrap();
    assert_eq!((o.project_id.as_str(), o.version_id.as_str()), ("11", "22"));
    assert!(!l.game(&id).join("minecraftinstance.json").exists());
    let b = l.ctx.instances.get(out.instances[1].instance.as_ref().unwrap()).unwrap();
    assert_eq!(b.overrides.memory, None, "the number only counts with its switch on");
}

#[tokio::test]
async fn official_launcher_with_shared_folder() {
    let l = Lab::new();
    let m = "data/.minecraft";
    let own = l.pc("own folder");
    l.write("own folder/mods/x.txt", "1");
    let profiles = json!({ "accessToken": "SECRET", "authenticationDatabase": { "x": "SECRET" }, "profiles": {
        "a": { "name": "", "type": "latest-release", "lastVersionId": "latest-release", "lastUsed": "2024-01-01T00:00:00.000Z" },
        "b": { "name": "Fab", "type": "custom", "lastVersionId": "fabric-loader-0.16.5-1.21.1", "javaArgs": "-Xmx4G -XX:+UseG1GC", "icon": "data:image/png;base64,cG5n" },
        "c": { "name": "Neo", "type": "custom", "lastVersionId": "neoforge-21.1.200" },
        "d": { "name": "Own", "type": "custom", "lastVersionId": "1.8.9", "gameDir": own },
    }});
    l.write(&format!("{m}/launcher_profiles.json"), &profiles.to_string());
    l.write(&format!("{m}/launcher_accounts.json"), "SECRET");
    l.write(&format!("{m}/versions/version_manifest_v2.json"), r#"{"latest":{"release":"26.4","snapshot":"26w50a"}}"#);
    l.write(
        &format!("{m}/versions/neoforge-21.1.200/neoforge-21.1.200.json"),
        r#"{"id":"neoforge-21.1.200","inheritsFrom":"1.21.1","arguments":{"game":["--fml.neoForgeVersion","21.1.200"]}}"#,
    );
    // An HMCL-style isolated version.
    l.write(
        &format!("{m}/versions/My Pack/My Pack.json"),
        r#"{"id":"My Pack","inheritsFrom":"1.20.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.15.0"}]}"#,
    );
    l.write(&format!("{m}/versions/My Pack/options.txt"), "x");
    for p in ["saves/W/level.dat", "options.txt", "assets/big", "libraries/big", "webcache2/x", "launcher_log.txt", "feather/x.json"] {
        l.write(&format!("{m}/{p}"), "x");
    }
    let s = l.scan(Launcher::Official).await;
    let row = |n: &str| s.iter().find(|i| i.name == n).unwrap_or_else(|| panic!("{n}"));
    assert_eq!(s.len(), 5);
    assert_eq!(row("Latest release").mc_version.as_deref(), Some("26.4"));
    assert_eq!((row("Fab").mc_version.as_deref(), row("Fab").loader.as_ref().unwrap().version.as_str()), (Some("1.21.1"), "0.16.5"));
    assert_eq!((row("Neo").mc_version.as_deref(), row("Neo").loader.as_ref().unwrap().kind), (Some("1.21.1"), LoaderKind::Neoforge));
    assert_eq!(
        (row("My Pack").mc_version.as_deref(), row("My Pack").loader.as_ref().unwrap().version.as_str()),
        (Some("1.20.1"), "0.15.0")
    );
    assert_eq!((row("Fab").shares_with.len(), row("Own").shares_with.len()), (2, 0));

    let r = l.import(Launcher::Official).await;
    let g = |n: &str| l.game(r.instances.iter().find(|i| i.name == n).unwrap().instance.as_ref().unwrap());
    let with_world = ["Latest release", "Fab", "Neo"].iter().filter(|n| g(n).join("saves/W/level.dat").is_file()).count();
    assert_eq!(with_world, 1, "three profiles share one folder, and its worlds are copied once");
    for own in
        ["assets", "libraries", "webcache2", "launcher_log.txt", "feather", "versions", "launcher_accounts.json", "launcher_profiles.json"]
    {
        assert!(!g("Fab").join(own).exists(), "{own}");
    }
    let fab = l.ctx.instances.list().into_iter().find(|i| i.name == "Fab").unwrap();
    assert_eq!(
        (fab.overrides.memory.clone(), fab.overrides.jvm_args.clone()),
        (Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 4096 }), Some(vec!["-XX:+UseG1GC".to_string()]))
    );
    assert!(g("My Pack").join("options.txt").is_file() && !g("My Pack").join("My Pack.json").exists());
}

#[tokio::test]
async fn smaller_launchers() {
    let l = Lab::new();
    // ATLauncher moves disabled mods to a folder of their own.
    l.write("data/ATLauncher/configs/ATLauncher.json", r#"{"maximumMemory":3000,"javaParameters":"-XX:+UseZGC"}"#);
    l.write("data/ATLauncher/configs/accounts.json", "SECRET");
    l.write("data/ATLauncher/instances/P/instance.json", r#"{"id":"1.21.1","launcher":{"name":"Atl","loaderVersion":{"type":"Quilt","version":"0.26.0"},"maximumMemory":6144,"lastPlayed":"2024-01-01T00:00:00Z","numPlays":3,
        "mods":[{"file":"off.jar","disabled":true,"curseForgeProjectId":5,"curseForgeFileId":6},{"file":"on.jar","modrinthProject":{"id":"pp"},"modrinthVersion":{"id":"vv"}}]}}"#);
    l.jar("data/ATLauncher/instances/P/mods/on.jar", "on");
    l.jar("data/ATLauncher/instances/P/disabledmods/off.jar", "off");
    let r = l.import(Launcher::Atlauncher).await;
    let id = r.instances[0].instance.clone().unwrap();
    assert!(l.game(&id).join("mods/off.jar.disabled").is_file() && !l.game(&id).join("disabledmods").exists());
    let lock = ContentLock::load(&l.ctx, &id).unwrap();
    assert_eq!(lock.get("mods/off.jar").unwrap().origin.as_ref().unwrap().provider, "curseforge");
    assert_eq!(
        settings(&l.ctx, SettingsParams { launcher: Launcher::Atlauncher, path: None, apply: false }).await.unwrap().max_mb,
        Some(3000)
    );

    l.write("data/gdlauncher_next/instances/Leg/config.json", r#"{"loader":{"loaderType":"forge","loaderVersion":"1.20.1-47.2.0","mcVersion":"1.20.1"},"timePlayed":90,"lastPlayed":1700000000000,"javaArgs":["-Da=1"],"javaMemory":2048}"#);
    let s = l.scan(Launcher::GdlauncherLegacy).await;
    assert_eq!((s[0].name.as_str(), s[0].play_time_secs, s[0].loader.as_ref().unwrap().version.as_str()), ("Leg", 5400, "47.2.0"));

    let carbon = l.pc("carbon data");
    l.write("data/gdlauncher_carbon/runtime_path_override", &carbon.display().to_string());
    l.write("carbon data/instances/c/instance.json", r#"{"_version":"1","name":"Carbon","last_played":"2024-01-01T00:00:00+00:00","seconds_played":77,"modpack":{"platform":"Curseforge","project_id":1,"file_id":2},
        "game_configuration":{"version":{"release":"1.21.1","modloaders":[{"type":"Neoforge","version":"21.1.200"}]},"memory":{"min_mb":1,"max_mb":2000},"game_resolution":"custom:1280x720"},"notes":"n"}"#);
    l.write("carbon data/instances/c/instance/options.txt", "x");
    let db = Connection::open(l.pc("data/gdlauncher_carbon/gdl_conf.db")).unwrap();
    db.execute_batch("CREATE TABLE Instance (id INTEGER, shortpath TEXT, groupId INTEGER); CREATE TABLE InstanceGroup (id INTEGER, name TEXT); INSERT INTO Instance VALUES (1,'c',9); INSERT INTO InstanceGroup VALUES (9,'CG');").unwrap();
    drop(db);
    let s = l.scan(Launcher::Gdlauncher).await;
    assert_eq!(
        (s[0].group.as_deref(), s[0].play_time_secs, s[0].loader.as_ref().unwrap().kind, s[0].size),
        (Some("CG"), 77, LoaderKind::Neoforge, Some(1))
    );

    let inst = l.pc("far/x1");
    l.write("data/xmcl/instances.json", &json!({ "selectedInstance": "", "instances": [inst, l.pc("far/bed")] }).to_string());
    l.write("data/xmcl/root", &l.pc("far").display().to_string());
    l.write("far/x1/instance.json", r#"{"name":"X","runtime":{"minecraft":"1.21.1","forge":"","neoForged":"","fabricLoader":"0.16.5"},"assignMemory":true,"minMemory":100,"maxMemory":999,"playtime":5000,"upstream":{"type":"modrinth-modpack","projectId":"p","versionId":"v"},"prependCommand":"evil"}"#);
    l.write("far/bed/instance.json", r#"{"name":"Bed","edition":"bedrock"}"#);
    let s = l.scan(Launcher::Xmcl).await;
    assert_eq!((s.len(), s[0].play_time_secs, s[0].loader.as_ref().unwrap().version.as_str(), s[0].warnings.len()), (1, 5, "0.16.5", 1));

    l.write("local/.ftba/storage/settings.json", "{}");
    l.write("local/.ftba/instances/categories.json", r#"[{"uuid":"u","name":"Cat"}]"#);
    l.write("local/.ftba/instances/ab/instance.json", r#"{"uuid":"ab","id":1,"versionId":2,"name":"Ftb","mcVersion":"1.12.2","modLoader":"1.12.2-forge-14.23.5.2860","memory":4000,"categoryId":"u","packType":1,"totalPlayTime":61000,"lastPlayed":1700000000}"#);
    fsx::write_atomic(&l.pc("local/.ftba/instances/ab/.ftbapp/logo"), b"\0png").unwrap();
    let s = l.scan(Launcher::Ftb).await;
    assert_eq!(
        (s[0].loader.as_ref().unwrap().version.as_str(), s[0].group.as_deref(), s[0].play_time_secs, s[0].last_played),
        ("14.23.5.2860", Some("Cat"), 61, Some(1_700_000_000_000))
    );
    assert_eq!(s[0].icon.as_deref(), Some("data:image/png;base64,cG5n"));

    l.write("data/.technic/installedPacks", r#"{"installedPacks":{"good":{"name":"good","build":"latest","directory":"%MODPACKS%\\good"},"evil":{"directory":"%MODPACKS%\\..\\..\\evil"},"old":{"directory":"%MODPACKS%\\old"}}}"#);
    l.write("data/.technic/modpacks/good/bin/version.json", r#"{"id":"1.7.10-Forge10.13.4.1614-1.7.10","inheritsFrom":"1.7.10","libraries":[{"name":"net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10"}]}"#);
    l.write("data/.technic/modpacks/good/config/a", "1");
    l.write("data/.technic/modpacks/old/config/a", "1");
    std::fs::create_dir_all(l.pc("data/evil")).unwrap();
    let s = l.scan(Launcher::Technic).await;
    assert_eq!((s.len(), s[0].loader.as_ref().unwrap().version.as_str(), s[1].mc_version.is_none()), (2, "10.13.4.1614", true));

    l.write(
        "data/horizon-launcher/instances.json",
        r#"{"instances":{"h":{"name":"Hor","version":"native-1","played_secs":9,"last_played":1700000000}}}"#,
    );
    l.write("data/horizon-launcher/accounts.json", "SECRET");
    let r = l.import(Launcher::Horizon).await;
    let i = l.ctx.instances.get(r.instances[0].instance.as_ref().unwrap()).unwrap();
    assert_eq!((i.game, i.play_time_secs, i.last_played), (GameKind::Horizon, 9, Some(1_700_000_000_000)));

    l.jar("home/.lunarclient/profiles/lunar/1.21/mods/fabric-1.21.1/m.jar", "m");
    l.jar("data/.feather/user-mods/1.20.1-fabric/f.jar", "f");
    l.write("home/.dawn/x", "");
    let r = l.import(Launcher::Lunar).await;
    assert!(l.game(r.instances[0].instance.as_ref().unwrap()).join("mods/m.jar").is_file());
    assert_eq!(l.scan(Launcher::Feather).await[0].mc_version.as_deref(), Some("1.20.1"));

    let d = detect(&l.ctx, DetectParams::default()).await.unwrap();
    let dawn = d.iter().find(|d| d.launcher == Launcher::Dawn).unwrap();
    assert!(dawn.instances == 0 && dawn.note.is_some());
    let mut kinds: Vec<_> = d.iter().map(|d| d.launcher).collect();
    kinds.sort();
    use Launcher::*;
    assert_eq!(kinds, [Atlauncher, GdlauncherLegacy, Gdlauncher, Xmcl, Ftb, Technic, Lunar, Feather, Dawn, Horizon]);
}

/// A junction on Windows, which needs no special rights, and a symlink elsewhere.
fn link_dir(at: &Path, to: &Path) {
    #[cfg(windows)]
    let [at, to] = [at, to].map(|p| p.display().to_string().replace('/', "\\"));
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(at).arg(to).output().unwrap().status.success());
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
}

#[tokio::test]
async fn pandora_shares_worlds_through_links() {
    let l = Lab::new();
    l.write("data/PandoraLauncher/synced/saves/W/level.dat", "world");
    for n in ["one", "two", "three."] {
        let n = n.trim_end_matches('.');
        l.write(&format!("data/PandoraLauncher/instances/{n}/info_v1.json"), r#"{"minecraft_version":"1.21.1","loader":"fabric","preferred_loader_version":"0.16.5","memory":{"enabled":false,"max":4000},"group":"G"}"#);
        l.write(
            &format!("data/PandoraLauncher/instances/{n}/stats_v1.json"),
            r#"{"total_playtime_secs":12,"session_count":2,"last_played_unix_ms":1700000000000}"#,
        );
        l.write(&format!("data/PandoraLauncher/instances/{n}/.minecraft/options.txt"), "x");
        link_dir(&l.pc(&format!("data/PandoraLauncher/instances/{n}/.minecraft/saves")), &l.pc("data/PandoraLauncher/synced/saves"));
    }
    // A loop: a folder that leads back to the one that holds it.
    link_dir(&l.pc("data/PandoraLauncher/instances/one/.minecraft/config"), &l.pc("data/PandoraLauncher/instances/one/.minecraft"));
    let r = l.import(Launcher::Pandora).await;
    let has = r.instances.iter().filter(|i| l.game(i.instance.as_ref().unwrap()).join("saves/W/level.dat").is_file()).count();
    assert_eq!((r.instances.len(), has), (3, 1));
    assert_eq!(r.instances.iter().filter(|i| i.warnings.iter().any(|w| w.key == "importers.sharedLink")).count(), 2);
    // Undoing removes copies, never what a link of the other launcher led to.
    history::undo(&l.ctx, UndoParams { id: r.id.unwrap(), force: false, permanent: false }).await.unwrap();
    assert!(l.pc("data/PandoraLauncher/synced/saves/W/level.dat").is_file());
}

#[tokio::test]
async fn choosing_folders_and_modes() {
    let l = Lab::new();
    prism(&l);
    let at = |p: PathBuf| detect(&l.ctx, DetectParams { path: Some(p) });
    for p in [PRISM.to_string(), format!("{PRISM}/instances"), format!("{PRISM}/instances/one")] {
        assert_eq!(at(l.pc(&p)).await.unwrap()[0].path, l.pc(PRISM));
    }
    assert!(at(l.pc("data")).await.unwrap().is_empty());
    let base = ImportParams {
        launcher: Launcher::Prism,
        path: None,
        instances: Some(vec!["one".into()]),
        mode: ImportMode::WithoutWorlds,
        settings: false,
        playtime: false,
    };
    let r = l.import_with(base.clone()).await;
    let i = l.ctx.instances.get(r.instances[0].instance.as_ref().unwrap()).unwrap();
    assert!(!l.game(&i.id).join("saves").exists());
    assert_eq!((i.overrides.memory.clone(), i.play_time_secs, i.last_played), (None, 0, None));
    let gone = ImportParams { instances: Some(vec!["nope".into()]), ..base.clone() };
    assert_eq!(run::run(&l.ctx, gone, &TaskCtx::silent()).await.unwrap_err().code, ErrorCode::NotFound);
    assert!(root_of(&l.ctx, Launcher::Technic, None).is_err());
}

/// Real installs of the person running the tests, read-only. Prints counts and nothing else.
#[tokio::test]
#[ignore = "looks at this computer"]
async fn live_detect_and_scan() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = pumice_base::App::for_tests(dir.path());
    let env = ctx.ext_with(Env::system);
    let t = std::time::Instant::now();
    let found = roots::detect(&env, None);
    let took = t.elapsed();
    let mut lines = vec![format!("detect: {} launchers in {took:?}", found.len())];
    for d in &found {
        let t = std::time::Instant::now();
        let s = super::scan(&ctx, ScanParams { launcher: d.launcher, path: Some(d.path.clone()), sizes: true }).await.unwrap();
        lines.push(format!(
            "{:?}: {} detected, {} scanned, {} with a version, {} with a loader, {} mods, {} worlds, {} MB, {:?}",
            d.launcher,
            d.instances,
            s.len(),
            s.iter().filter(|i| i.mc_version.is_some()).count(),
            s.iter().filter(|i| i.loader.is_some()).count(),
            s.iter().map(|i| i.mods).sum::<u32>(),
            s.iter().map(|i| i.worlds).sum::<u32>(),
            s.iter().filter_map(|i| i.size).sum::<u64>() >> 20,
            t.elapsed()
        ));
    }
    eprintln!("{}", lines.join("\n"));
    assert!(took.as_millis() < 300, "{took:?}");
}
