use super::server::{ServerCase, analyze_server, culprits, rule_set};
use super::*;
use crate::mods::tests::jar;

struct Run {
    _d: tempfile::TempDir,
    ctx: Ctx,
    case: ServerCase,
}

fn run(log: &str) -> Run {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let dir = d.path().join("srv");
    let vars = [
        ("server", "s"),
        ("build", "7"),
        ("port", "25565"),
        ("freePort", "25566"),
        ("moreMemoryMb", "6144"),
        ("lessMemoryMb", "2048"),
        ("lowerView", "7"),
        ("backup", "b1"),
    ];
    let case = ServerCase {
        software: "Paper 1.21.4".into(),
        mc_version: "1.21.4".into(),
        memory_mb: 4096,
        exit_code: Some(1),
        crashed: true,
        vars: vars.map(|(k, v)| (k.to_string(), v.to_string())).into(),
        dir: dir.clone(),
        ..Default::default()
    };
    fsx::write_atomic(&dir.join("logs/latest.log"), log.as_bytes()).unwrap();
    Run { _d: d, ctx, case }
}

impl Run {
    fn plugin(self, file: &str, name: &str, class: &str) -> Self {
        jar(
            &self.case.dir.join("plugins").join(file),
            &[("plugin.yml", &format!("name: {name}\nversion: '1.0'\nmain: {class}\n")), (class, "")],
        );
        self
    }
    fn fabric(self, id: &str, name: &str, class: &str) -> Self {
        let meta = format!(r#"{{"schemaVersion":1,"id":"{id}","name":"{name}","version":"1.0"}}"#);
        jar(&self.case.dir.join(format!("mods/{id}.jar")), &[("fabric.mod.json", &meta), (class, "")]);
        self
    }
    fn go(&self) -> CrashAnalysis {
        analyze_server(&self.ctx, &self.case).unwrap()
    }
}

fn first(log: &str) -> (String, CrashAnalysis) {
    let a = run(log).go();
    (a.diagnoses[0].rule_id.clone(), a)
}

fn method(d: &Diagnosis, id: &str) -> (String, Value) {
    let f = d.fixes.iter().find(|f| f.id.starts_with(id)).unwrap_or_else(|| panic!("no {id} in {:?}", d.fixes));
    match &f.action {
        FixAction::Call { method, params } => (method.clone(), params.clone()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn nothing_points_to_an_instance() {
    for r in &rule_set().unwrap().rules {
        for f in &r.fixes {
            if let FixAction::Call { method, params } = &f.action {
                assert!(method.starts_with("hosting."), "{} calls {method}", r.id);
                assert!(params["server"] == "{server}", "{}", r.id);
            }
            let words = format!("{} {}", f.label.en, f.detail.en);
            assert!(!words.contains("instance") && !words.contains("Content tab"), "{}: {words}", r.id);
        }
        assert!(!r.title.en.contains("the game ran") && !r.explanation.en.contains("instance"), "{}", r.id);
    }
}

#[test]
fn what_only_servers_do() {
    let cases = [
        ("server-eula", "[12:00:00] [main/INFO]: You need to agree to the EULA in order to run the server. Go to eula.txt for more info."),
        (
            "server-port",
            "[12:00:00 WARN]: **** FAILED TO BIND TO PORT!\n[12:00:00 WARN]: The exception was: java.net.BindException: Address already in use: bind\n[12:00:00 WARN]: Perhaps a server is already running on that port?",
        ),
        (
            "server-world-newer",
            "[12:00:00 ERROR]: Encountered an unexpected exception\njava.lang.RuntimeException: Server attempted to load chunk saved with newer version of minecraft! 4189 > 3953\n\tat net.minecraft.world.level.chunk.storage.SerializableChunkData.parse(SerializableChunkData.java:101)",
        ),
        (
            "oom-heap",
            "[12:00:00] [Server thread/ERROR]: Encountered an unexpected exception\njava.lang.OutOfMemoryError: Java heap space\n\tat java.base/java.util.Arrays.copyOf(Arrays.java:3512)",
        ),
        (
            "java-too-old",
            "Unsupported Java detected (61.0). Only up to Java 21 is supported.\nError: LinkageError occurred while loading main class org.bukkit.craftbukkit.Main\n\tjava.lang.UnsupportedClassVersionError: org/bukkit/craftbukkit/Main has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0",
        ),
        (
            "corrupt-chunk",
            "[12:00:00 ERROR]: Couldn't load chunk [4, -9]\njava.io.EOFException: null\n\tat java.base/java.io.DataInputStream.readFully(DataInputStream.java:210)",
        ),
        (
            "fabric-missing-dependency",
            "[12:00:00] [main/ERROR]: Incompatible mods found!\nnet.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\n\t - Install fabric-api, any version.\nMore details:\n\t - Mod 'Lithostitched' (lithostitched) 1.4 requires any version of fabric-api, which is missing!",
        ),
        (
            "fabric-missing-dependency",
            "[14:05:22] [main/INFO]: Reason: [HARD_DEP waystones 21.1.48 {depends balm @ [*]}]\n[14:05:22] [main/INFO]: Fix: add [add:balm 1 ([(-∞,∞)])], remove [], replace []\n[14:05:23] [main/ERROR]: Incompatible mods found!\nnet.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\nHemos encontrado una solución prometedora:\n\t - Instala balm, cualquier versión.\nDependencias no satisfechas:\n\t - ¡El mod 'Waystones' (waystones) 21.1.48 necesita cualquier versión de balm, que no tienes!",
        ),
        (
            "watchdog",
            "[12:00:00] [Server Watchdog/FATAL]: A single server tick took 60.00 seconds (should be max 0.05)\n[12:00:00] [Server Watchdog/FATAL]: Considering it to be crashed, server will forcibly shutdown.",
        ),
        ("heap-too-big", "Error occurred during initialization of VM\nCould not reserve enough space for 16777216KB object heap"),
    ];
    for (want, log) in cases {
        let (id, a) = first(log);
        assert_eq!(id, want, "{:?}", a.diagnoses.iter().map(|d| (&d.rule_id, d.confidence)).collect::<Vec<_>>());
        assert!(!a.diagnoses[0].fixes.is_empty(), "{want} has something to do");
        assert!(!a.diagnoses[0].title.en.contains('{'), "{want}");
        assert!(culprits(&a).is_empty(), "{want} blames no file");
    }
    let (_, a) = first(cases[1].1);
    assert_eq!(method(&a.diagnoses[0], "other-port"), ("hosting.update".into(), json!({ "server": "s", "port": 25566 })));
    let (_, a) = first(cases[3].1);
    assert_eq!(method(&a.diagnoses[0], "more-memory").1["memoryMb"], 6144);
    assert_eq!(method(&a.diagnoses[0], "lower-view").1["values"]["view-distance"], "7");
    let (_, a) = first(cases[4].1);
    assert_eq!(method(&a.diagnoses[0], "use-java").1["javaMajor"], 21);
    let (_, a) = first(cases[2].1);
    assert_eq!(method(&a.diagnoses[0], "restore-backup").1["backup"], "b1");
    let (_, a) = first(cases[6].1);
    assert_eq!(method(&a.diagnoses[0], "install-dependency").1["picks"][0]["projectId"], "fabric-api");
}

#[test]
fn mods_of_the_game() {
    // The three ways it shows: the loader refuses a class, a start point fails, a class is missing.
    let logs = [
        "[12:00:00] [main/ERROR]: Failed to start the minecraft server\njava.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'hudmod' at 'dev.hud.Main'!\n\tat net.fabricmc.loader.impl.FabricLoaderImpl.lambda$invokeEntrypoints$2(FabricLoaderImpl.java:403)\nCaused by: java.lang.RuntimeException: Cannot load class net.minecraft.class_437 in environment type SERVER\n\tat net.fabricmc.loader.impl.transformer.FabricTransformer.transform(FabricTransformer.java:60)\n\tat dev.hud.Main.onInitialize(Main.java:20)",
        "[12:00:00] [main/ERROR]: Failed to start the minecraft server\njava.lang.NoClassDefFoundError: net/minecraft/client/gui/screens/Screen\n\tat dev.hud.Main.onInitialize(Main.java:20)",
        "[12:00:00] [main/ERROR]: Mixin apply for mod hudmod failed hud.mixins.json:ScreenMixin from mod hudmod -> net.minecraft.class_310: java.lang.RuntimeException Cannot load class net.minecraft.class_310 in environment type SERVER",
    ];
    for l in logs {
        let mut r = run(l).fabric("hudmod", "Hud Mod", "dev/hud/Main.class").fabric("chests", "Chests", "dev/chests/Main.class");
        r.case.loader = Some("fabric".into());
        let a = r.go();
        assert_eq!(a.diagnoses[0].rule_id, "server-client-mod", "{l}");
        assert_eq!(a.diagnoses[0].title.en, "Hud Mod only works in the game, not on a server");
        assert_eq!(culprits(&a), ["mods/hudmod.jar"]);
        assert_eq!(method(&a.diagnoses[0], "disable-mod").1, json!({ "server": "s", "paths": ["mods/hudmod.jar"], "enabled": false }));
    }
}

#[test]
fn plugins_by_name() {
    let log = "[12:00:00 ERROR]: [ModernPluginLoadingStrategy] Could not load plugin 'Shop.jar' in folder 'plugins'\norg.bukkit.plugin.UnknownDependencyException: Unknown/missing dependency plugins: [Vault]. Please download and install these plugins to run 'Shop'.\n\tat io.papermc.paper.plugin.entrypoint.strategy.modern.ModernPluginLoadingStrategy.loadProviders(ModernPluginLoadingStrategy.java:82)";
    let mut r = run(log).plugin("Shop.jar", "Shop", "com/shop/Main.class");
    // The server runs on without the plugin.
    r.case.crashed = false;
    r.case.exit_code = None;
    let a = r.go();
    assert_eq!((a.diagnoses[0].rule_id.as_str(), a.diagnoses[0].title.en.as_str()), ("server-plugin-dependency", "Shop needs Vault"));
    assert_eq!(method(&a.diagnoses[0], "search-content").1["query"], "Vault");

    let log = "[12:00:00 ERROR]: Error occurred while enabling Shop v1.0 (Is it up to date?)\njava.lang.NoSuchMethodError: 'void org.bukkit.World.foo()'\n\tat Shop.jar/com.shop.Main.onEnable(Main.java:12) ~[Shop.jar:?]";
    let a = run(log).plugin("Shop.jar", "Shop", "com/shop/Main.class").go();
    let d = a.diagnoses.iter().find(|d| d.rule_id == "server-plugin-enable").unwrap();
    assert_eq!(d.title.en, "The plugin Shop failed while starting");

    let log = "[12:00:00 ERROR]: The server has stopped responding! This is (probably) not a Paper bug.\n[12:00:00 ERROR]: If you see a plugin in the Server thread dump below, then please report it to that author\n[12:00:00 ERROR]: Server thread dump (Look for plugins here before reporting to Paper!):\n[12:00:00 ERROR]: Current Thread: Server thread\n[12:00:00 ERROR]: \tPID: 36 | Suspended: false | Native: false | State: RUNNABLE\n[12:00:00 ERROR]: \tStack:\n[12:00:00 ERROR]: \t\tjava.base@21.0.4/java.lang.Thread.sleep0(Native Method)\n[12:00:00 ERROR]: \t\tShop.jar//com.shop.Task.run(Task.java:20)";
    let a = run(log).plugin("Shop.jar", "Shop", "com/shop/Main.class").go();
    assert_eq!((a.diagnoses[0].rule_id.as_str(), a.diagnoses[0].title.en.as_str()), ("server-plugin-frozen", "Shop froze the server"));
    assert_eq!(culprits(&a), ["plugins/Shop.jar"]);
}

#[test]
fn other_runs_and_quiet_servers() {
    // A report of last week says nothing about today.
    let mut r = run("[12:00:00] [Server thread/INFO]: Done (3.2s)! For help, type \"help\"\n");
    fsx::write_atomic(
        &r.case.dir.join("crash-reports/crash-2020.txt"),
        b"---- Minecraft Crash Report ----\nTime: x\nDescription: Watching Server\n\njava.lang.Error: Watchdog\n\tat a.b.C.d(C.java:1)\n",
    )
    .unwrap();
    r.case.since = now_ms() + 60_000;
    let a = r.go();
    assert!(a.files.is_empty());
    assert_eq!(a.diagnoses[0].rule_id, "exit-1");
    r.case.since = 0;
    assert_eq!(r.go().diagnoses[0].rule_id, "watchdog");
    r.case.crashed = false;
    r.case.exit_code = None;
    assert_eq!(r.go().diagnoses[0].rule_id, "no-crash");

    // Java's own errors are only on the console, and the report hides who played.
    r.case.crashed = true;
    r.case.since = now_ms() + 60_000;
    r.case.console = "Unrecognized VM option 'UseFoo'\nError: Could not create the Java Virtual Machine.".into();
    let a = r.go();
    assert_eq!(a.diagnoses[0].rule_id, "bad-jvm-option");
    assert_eq!(method(&a.diagnoses[0], "reset-jvm").0, "hosting.update");
    assert!(a.report.starts_with("# Minecraft crash"));
}
