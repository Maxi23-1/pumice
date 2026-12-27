use super::*;
use crate::mods::tests::jar;
use engine::RuleSet;
use pumice_base::instance::{Loader, LoaderKind};

fn text(t: impl Into<String>) -> CrashAnalyzeParams {
    CrashAnalyzeParams { text: Some(t.into()), ..Default::default() }
}

/// A report with the layout of the game.
fn report(description: &str, trace: &str, sections: &str) -> String {
    format!(
        "---- Minecraft Crash Report ----\n// Why did you do that?\n\nTime: 2026-12-20 18:00:00\nDescription: {description}\n\n{trace}\n\n\n\
A detailed walkthrough of the error, its code path and all known details is as follows:\n---------------------------------------------------------------------------------------\n\n{sections}\n\
-- System Details --\nDetails:\n\tMinecraft Version: 1.20.1\n\tOperating System: Windows 11 (amd64) version 10.0\n\tJava Version: 17.0.8, Microsoft\n\
\tMemory: 100 bytes (1 MiB) / 200 bytes (2 MiB) up to 2147483648 bytes (2048 MiB)\n\tJVM Flags: 1 total; -Xmx2G\n\tGraphics card #0 name: NVIDIA GeForce RTX 3060\n\
\tMod List: \n\t\tcreate-1.20.1-0.5.1.jar                           |Create                        |create                        |0.5.1               |DONE      |Manifest: NOSIGNATURE\n\
\t\tjei-1.20.1.jar                                    |Just Enough Items             |jei                           |15.2.0              |DONE      |Manifest: NOSIGNATURE\n"
    )
}

fn hs(signal: &str, frame: &str, libs: &str) -> String {
    format!(
        "#\n# A fatal error has been detected by the Java Runtime Environment:\n#\n#  {signal} (0xc0000005) at pc=0x00007ffb, pid=1234, tid=5678\n#\n# JRE version: OpenJDK Runtime Environment Microsoft (21.0.7+6) (build 21.0.7+6-LTS)\n# Problematic frame:\n# C  [{frame}+0x1234]\n#\n\n\
---------------  S U M M A R Y ------------\n\nCommand Line: -Xmx4G net.fabricmc.loader.impl.launch.knot.KnotClient --username Kid --accessToken abc123secret\n\nHost: AMD Ryzen 5 5600, 12 cores, 31G,  Windows 11\n\n\
Dynamic libraries:\n0x00007ff6 - 0x00007ff7 \tC:\\Java\\bin\\javaw.exe\n0x00007ffb - 0x00007ffc \t{libs}\n\n"
    )
}

/// `(rule, exit code, text)`. Texts imitate the real messages.
fn cases() -> Vec<(&'static str, Option<i32>, String)> {
    let err = |t: &str| format!("[12:00:00] [Render thread/ERROR]: Unreported exception thrown!\n{t}\n");
    let ex =
        |head: &str| format!("[12:00:00] [main/FATAL]: Failed to start\n{head}\n\tat net.minecraft.client.main.Main.main(Main.java:1)\n");
    vec![
        ("oom-heap", None, err("java.lang.OutOfMemoryError: Java heap space\n\tat java.base/java.util.Arrays.copyOf(Arrays.java:3512)")),
        ("oom-gc", None, err("java.lang.OutOfMemoryError: GC overhead limit exceeded\n\tat java.base/java.lang.Object.a(A.java:1)")),
        ("oom-metaspace", None, "java.lang.OutOfMemoryError: Metaspace".into()),
        ("oom-threads", None, "java.lang.OutOfMemoryError: unable to create native thread: possibly out of memory or process/resource limits reached".into()),
        ("oom-direct", None, err("java.lang.OutOfMemoryError: Cannot reserve 1048576 bytes of direct buffer memory (allocated: 1, limit: 2)\n\tat java.base/java.nio.Bits.reserveMemory(Bits.java:178)")),
        ("native-memory", Some(1), "#\n# There is insufficient memory for the Java Runtime Environment to continue.\n# Native memory allocation (mmap) failed to map 268435456 bytes for G1 virtual space\n".into()),
        ("heap-too-big", Some(1), "Error occurred during initialization of VM\nCould not reserve enough space for 16777216KB object heap".into()),
        ("java-32bit", Some(1), "Invalid maximum heap size: -Xmx8G\nThe specified size exceeds the maximum representable size.\nError: Could not create the Java Virtual Machine.".into()),
        ("heap-min-max", Some(1), "Error occurred during initialization of VM\nInitial heap size set to a larger value than the maximum heap size".into()),
        ("java-too-old", Some(1), "Error: LinkageError occurred while loading main class net.minecraft.client.main.Main\n\tjava.lang.UnsupportedClassVersionError: net/minecraft/client/main/Main has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0".into()),
        ("java-too-old", Some(1), " - Replace 'OpenJDK 64-Bit Server VM' (java) 17 with version 21 or later.\n - Mod 'Sodium' (sodium) 0.6.0 requires version 21 or later of 'OpenJDK 64-Bit Server VM' (java), but only the wrong version is present: 17!".into()),
        ("java-too-new", Some(1), ex("java.lang.ClassCastException: class jdk.internal.loader.ClassLoaders$AppClassLoader cannot be cast to class java.net.URLClassLoader")),
        ("bad-jvm-option", Some(1), "Unrecognized VM option 'UseConcMarkSweepGC'\nError: Could not create the Java Virtual Machine.".into()),
        ("gc-conflict", Some(1), "Error occurred during initialization of VM\nMultiple garbage collectors selected".into()),
        ("game-files-missing", Some(1), "Error: Could not find or load main class net.minecraft.client.main.Main".into()),
        ("fabric-missing-dependency", Some(1), "[12:00:00] [main/ERROR]: Incompatible mods found!\nnet.fabricmc.loader.impl.FormattedException: Some of your mods are incompatible with the game or each other!\nA potential solution has been determined:\n\t - Install cloth-config, version 11 or later.\nMore details:\n\t - Mod 'Mod Menu' (modmenu) 9.0.0 requires version 11 or later of cloth-config, which is missing!".into()),
        ("wrong-minecraft-version", Some(1), "\t - Mod 'Lithium' (lithium) 0.11.2 requires version 1.20.1 of 'Minecraft' (minecraft), but only the wrong version is present: 1.21.1!".into()),
        ("wrong-minecraft-version", Some(1), "\tMod ID: 'minecraft', Requested by: 'jei', Expected range: '[1.20.1]', Actual version: '1.21.1'".into()),
        ("fabric-wrong-version", Some(1), "\t - Mod 'Iris' (irisx) 1.7.0 requires version 0.5.8 of mod 'Indium' (indium), but only the wrong version is present: 0.4.0!".into()),
        ("mods-break-each-other", Some(1), "\t - Mod 'Sodium' (sodium) 0.5.8 is incompatible with any version of mod 'OptiFabric' (optifabric), but version 1.13 is present!".into()),
        // Fabric in Spanish, as its `Messages_es.properties` puts it.
        ("fabric-missing-dependency", Some(1), "Incompatible mods found!\n\t - ¡el mod 'Mod Menu' (modmenu) 9.0.0 necesita la versión 11 o posterior de cloth-config, que no tienes!".into()),
        ("wrong-minecraft-version", Some(1), "\t - ¡el mod 'Lithium' (lithium) 0.11.2 necesita la versión 1.20.1 de el mod 'Minecraft' (minecraft), pero sólo tienes una versión incorrecta: 1.21.1!".into()),
        ("fabric-wrong-version", Some(1), "\t - ¡el mod 'Iris' (irisx) 1.7.0 necesita la versión 0.5.8 de el mod 'Indium' (indium), pero sólo tienes una versión incorrecta: 0.4.0!".into()),
        ("mods-break-each-other", Some(1), "\t - ¡el mod 'Sodium' (sodium) 0.5.8 no es compatible con cualquier versión de el mod 'OptiFabric' (optifabric), pero tienes una versión coincidente presente : 1.13!".into()),
        ("fabric-incompatible", Some(1), "[12:00:00] [main/ERROR]: Incompatible mods found!".into()),
        ("quilt-error", Some(1), "[12:00:00] [main/ERROR]: Quilt Loader: Failed to load the game".into()),
        ("forge-dependency", Some(1), "[27Dec2026 12:00:00.000] [main/ERROR] [net.minecraftforge.fml.loading.ModSorter/LOADING]: Missing or unsupported mandatory dependencies:\n\tMod ID: 'curios', Requested by: 'artifacts', Expected range: '[5.2.0,)', Actual version: '[MISSING]'".into()),
        ("forge-dependency", Some(1), "Mod §eartifacts§r requires §6curios§r §o5.2 or above§r, and §6curios§r is not installed".into()),
        ("forge-wrong-version", Some(1), "\tMod ID: 'flywheel', Requested by: 'create', Expected range: '[0.6.10,0.6.11)', Actual version: '0.6.8'".into()),
        ("forge-dependencies", Some(1), "[12:00:00] [main/ERROR]: Missing or unsupported mandatory dependencies:".into()),
        ("duplicate-mods", Some(1), "net.minecraftforge.fml.loading.EarlyLoadingException: Duplicate mods found\n\tMod ID: 'jei' from mod files: jei-1.jar, jei-2.jar".into()),
        ("module-conflict", Some(1), "Exception in thread \"main\" java.lang.module.ResolutionException: Modules alpha and beta export package org.shared.lib to module minecraft\n\tat java.base/java.lang.module.Resolver.resolveFail(Resolver.java:901)".into()),
        ("wrong-loader", Some(1), "File sodium-fabric-0.5.jar is a Fabric mod and cannot be loaded".into()),
        ("missing-language", Some(1), "Mod File kffmod.jar needs language provider kotlinforforge:4.0 or above to load\nMod file requires language provider kotlinforforge:4 or above".into()),
        ("missing-language", Some(1), ex("java.lang.NoClassDefFoundError: kotlin/jvm/internal/Intrinsics")),
        ("iris-without-sodium", Some(1), "\t - Mod 'Iris' (iris) 1.7.0 requires version 0.5.8 of sodium, which is missing!".into()),
        ("optifine-fabric", None, err("java.lang.NullPointerException: x\n\tat net.optifine.Config.initDisplay(Config.java:1)")),
        ("mixin-failed", Some(1), ex("java.lang.RuntimeException: Mixin transformation of net.minecraft.class_310 failed\nCaused by: org.spongepowered.asm.mixin.transformer.throwables.MixinTransformerError: An unexpected critical error was encountered\nCaused by: org.spongepowered.asm.mixin.throwables.MixinApplyError: Mixin [coolmod.mixins.json:MinecraftMixin from mod coolmod] from phase [DEFAULT] in config [coolmod.mixins.json] FAILED during APPLY")),
        ("mod-startup", Some(1), ex("java.lang.RuntimeException: Could not execute entrypoint stage 'main' due to errors, provided by 'badmod'!")),
        ("forge-mod-failed", Some(1), "[12:00:00] [modloading-worker-0/ERROR]: Failed to create mod instance. ModID: badmod, class com.bad.Mod".into()),
        ("client-mod-on-server", Some(1), ex("java.lang.RuntimeException: Attempted to load class net/minecraft/client/gui/screens/Screen for invalid dist DEDICATED_SERVER")),
        ("missing-code", None, report("Initializing game", "java.lang.NoSuchMethodError: 'void net.minecraft.world.Foo.bar()'\n\tat com.simibubi.create.Foo.tick(Foo.java:12) ~[create-1.20.1-0.5.1.jar%23210!/:0.5.1] {re:classloading}", "")),
        ("stack-overflow", None, report("Exception in server tick loop", "java.lang.StackOverflowError: null\n\tat a.b.C.d(C.java:1)", "")),
        ("concurrent-change", None, report("Unexpected error", "java.util.ConcurrentModificationException: null\n\tat java.base/java.util.ArrayList$Itr.next(A.java:1)", "")),
        ("ticking-entity", None, report("Ticking entity", "java.lang.NullPointerException: x\n\tat net.minecraft.world.entity.Mob.tick(Mob.java:1)", "-- Entity being ticked --\nDetails:\n\tEntity Type: alexsmobs:crow (com.github.alexthe666.alexsmobs.entity.EntityCrow)\n\tEntity ID: 12\n\tEntity's Exact location: 10.50, 64.00, -20.50\n")),
        ("ticking-block-entity", None, report("Ticking block entity", "java.lang.NullPointerException: x\n\tat a.b.C.tick(C.java:1)", "-- Block entity being ticked --\nDetails:\n\tName: create:mechanical_press // com.simibubi.create.content.PressBlockEntity\n\tBlock location: World: (100,64,-200), Section: (at 4,0,8 in 6,4,-13)\n")),
        ("server-tick", None, report("Exception in server tick loop", "java.lang.IllegalStateException: x\n\tat a.b.C.tick(C.java:1)", "")),
        ("watchdog", None, report("Watching Server", "java.lang.Error: ServerHangWatchdog detected that a single server tick took 60.00 seconds (should be max 0.05)\n\tat a.b.C.tick(C.java:1)", "")),
        ("manual-crash", None, report("Manually triggered debug crash", "java.lang.Throwable: Manually triggered debug crash\n\tat a.b.C.tick(C.java:1)", "")),
        ("corrupt-level", None, "[12:00:00] [Render thread/ERROR]: Failed to load world data from C:\\Games\\saves\\Base. World files may be corrupted. Shutting down.".into()),
        ("corrupt-chunk", None, "[12:00:00] [IO-Worker-3/ERROR]: Failed to read chunk [12, -7]\njava.io.EOFException: null\n\tat java.base/java.io.DataInputStream.readFully(D.java:1)".into()),
        ("world-locked", None, err("net.minecraft.util.DirectoryLock$LockException: C:\\saves\\W\\session.lock: already locked (possibly by other Minecraft instance?)\n\tat a.b.C.d(C.java:1)")),
        ("datapack-registry", None, "[12:00:00] [Render thread/WARN]: Failed to load datapacks, can't proceed with server load".into()),
        ("corrupt-mod", Some(1), "[12:00:00] [main/ERROR]: Error reading mods/lithium-0.11.jar: java.util.zip.ZipException: zip END header not found".into()),
        ("corrupt-config", Some(1), ex("net.minecraftforge.fml.config.ConfigFileTypeHandler$ConfigLoadingException: Failed loading config file jei-client.toml of type CLIENT for modid jei\nCaused by: com.electronwill.nightconfig.core.io.ParsingException: Not enough data available")),
        ("disk-full", None, "[12:00:00] [Server thread/ERROR]: java.io.IOException: There is not enough space on the disk".into()),
        ("file-locked", None, err("java.nio.file.FileSystemException: options.txt: The process cannot access the file because it is being used by another process\n\tat a.b.C.d(C.java:1)")),
        ("access-denied", None, ex("java.nio.file.AccessDeniedException: config\\jei.toml")),
        ("path-characters", None, ex("java.nio.file.InvalidPathException: Illegal char <?> at index 12: C:\\Games?\\x")),
        ("missing-natives", Some(1), ex("java.lang.UnsatisfiedLinkError: Failed to locate library: lwjgl.dll")),
        ("apple-silicon", Some(1), ex("java.lang.UnsatisfiedLinkError: liblwjgl.dylib: (mach-o file, but is an incompatible architecture (have 'x86_64', need 'arm64'))")),
        ("audio", None, "[12:00:00] [Render thread/ERROR]: Failed to open OpenAL device".into()),
        ("driver-intel", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "ig9icd64.dll", "C:\\x.dll")),
        ("driver-nvidia", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "nvoglv64.dll", "C:\\x.dll")),
        ("driver-amd", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "atio6axx.dll", "C:\\x.dll")),
        ("driver-amd", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "amdvlk64.dll", "C:\\x.dll")),
        ("gl-too-old", Some(1), "[12:00:00] [Render thread/ERROR]: GLFW error 65543: WGL: OpenGL profile requested but WGL_ARB_create_context_profile is unavailable".into()),
        ("gl-unsupported", Some(1), "org.lwjgl.LWJGLException: Pixel format not accelerated".into()),
        ("gl-unsupported", Some(1), "GLFW error 65542: WGL: The driver does not appear to support OpenGL".into()),
        ("vulkan-lost", None, ex("java.lang.IllegalStateException: vkQueueSubmit failed: VK_ERROR_DEVICE_LOST")),
        ("vulkan-missing", Some(1), "[12:00:00] [Render thread/ERROR]: No supported graphics backend was found.".into()),
        ("gpu-memory", None, "[12:00:00] [Render thread/ERROR]: ########## GL ERROR ##########\nOpenGL error 1285: GL_OUT_OF_MEMORY".into()),
        ("shader-error", None, "[12:00:00] [Render thread/ERROR]: Couldn't compile fragment shader for pipeline (minecraft:core/x): 0:12 error".into()),
        ("overlay-crash", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "RTSSHooks64.dll", "C:\\x.dll")),
        ("overlay-present", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "ntdll.dll", "C:\\Programs\\DiscordHook64.dll")),
        ("native-crash", Some(1), hs("EXCEPTION_ACCESS_VIOLATION", "ntdll.dll", "C:\\x.dll")),
        ("exit-access-violation", Some(-1073741819), "[12:00:00] [main/INFO]: hello".into()),
        ("exit-stack-buffer", Some(-1073740791), String::new()),
        ("exit-hang", Some(-805306369), String::new()),
        ("exit-missing-dll", Some(-1073741515), String::new()),
        ("exit-137", Some(137), String::new()),
        ("exit-143", Some(143), String::new()),
        ("exit-130", Some(130), String::new()),
        ("exit-1", Some(1), "[12:00:00] [main/INFO]: hello".into()),
        ("port-in-use", Some(1), "[12:00:00] [Server thread/WARN]: **** FAILED TO BIND TO PORT!".into()),
        ("bad-session", None, "[12:00:00] [Render thread/ERROR]: Failed to log in: Invalid session (Try restarting your game)".into()),
        ("server-mods-differ", None, "[12:00:00] [Netty Client IO #1/ERROR]: Channels [create:main] rejected their client side version number\nMismatched mod channel list".into()),
    ]
}

/// Rules that need an instance; each has its own test below.
const WITH_INSTANCE: [&str; 3] = ["optifine-conflict", "sodium-twins", "killed-by-user"];

#[test]
fn every_rule_has_a_fixture_that_it_wins() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let cases = cases();
    let mut bad = vec![];
    for (id, code, t) in &cases {
        let a = analyze(&ctx, &CrashAnalyzeParams { exit_code: *code, ..text(t.clone()) }).unwrap();
        let got: Vec<_> = a.diagnoses.iter().map(|d| (d.rule_id.as_str(), d.confidence)).collect();
        // This one is only a hint next to the crash itself.
        let ok = if *id == "overlay-present" { got.iter().any(|g| g.0 == *id) } else { got[0].0 == *id };
        if !ok {
            bad.push(format!("{id}: {got:?}"));
        }
        for x in &a.diagnoses {
            for s in [&x.title.en, &x.explanation.en] {
                assert!(!s.contains('{') && !s.contains('}'), "{id}: hole in {s}");
            }
        }
    }
    assert!(bad.is_empty(), "wrong winner:\n{}", bad.join("\n"));
    let rules = rules::builtin();
    assert!(rules.len() >= 45);
    for r in &rules {
        assert!(cases.iter().any(|c| c.0 == r.id) || WITH_INSTANCE.contains(&r.id.as_str()), "{} has no fixture", r.id);
        for b in &r.beats {
            assert!(rules.iter().any(|x| &x.id == b), "{} beats {b}, which does not exist", r.id);
        }
    }
    let mut ids: Vec<_> = rules.iter().map(|r| &r.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), rules.len());
}

/// An instance with real jars.
fn instance(ctx: &Ctx, jars: &[(&str, &str)]) -> String {
    let i = ctx
        .instances
        .create(Instance::new(
            "pack".into(),
            "Pack".into(),
            "1.21.1".into(),
            Some(Loader { kind: LoaderKind::Fabric, version: "0.16".into() }),
        ))
        .unwrap();
    for (id, package) in jars {
        jar(
            &ctx.paths.game_dir("pack").join(format!("mods/{id}.jar")),
            &[
                (
                    "fabric.mod.json",
                    &format!(r#"{{"id":"{id}","name":"{} Mod","version":"1.0","mixins":["{id}.mixins.json"]}}"#, id.to_uppercase()),
                ),
                (&format!("{}/Main.class", package.replace('.', "/")), ""),
            ],
        );
    }
    i.id.clone()
}

fn call_of<'a>(a: &'a CrashAnalysis, fix: &str) -> (&'a str, &'a Value) {
    let f = a.diagnoses.iter().flat_map(|d| &d.fixes).find(|f| f.id == fix).unwrap_or_else(|| panic!("no fix {fix}: {:?}", a.diagnoses));
    match &f.action {
        FixAction::Call { method, params } => (method, params),
        _ => panic!("{fix} is not a call"),
    }
}

#[test]
fn rules_that_look_at_installed_mods() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[("optifabric", "me.modmuss50.optifabric"), ("sodium", "net.caffeinemc.x"), ("rubidium", "me.x.rubidium")]);
    let a = analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), exit_code: Some(1), ..text("[12:00:00] [main/INFO]: x") })
        .unwrap();
    let ids: Vec<_> = a.diagnoses.iter().map(|d| d.rule_id.as_str()).collect();
    assert!(ids.contains(&"optifine-conflict") && ids.contains(&"sodium-twins"), "{ids:?}");
    assert_eq!(a.diagnoses.iter().find(|d| d.rule_id == "optifine-conflict").unwrap().suspects.len(), 2);

    // One jar with two names is not a pair.
    let one = engine::Input {
        mods: ModIndex {
            mods: vec![crate::mods::ModInfo {
                path: "mods/embeddium.jar".into(),
                enabled: true,
                ids: vec!["embeddium".into(), "rubidium".into()],
                ..Default::default()
            }],
        },
        ..Default::default()
    };
    assert!(RuleSet::new(rules::builtin()).unwrap().run(&one).is_empty());
}

#[test]
fn java_versions_are_exact() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[]);
    for (class, java) in [(52, 8), (60, 16), (61, 17), (65, 21), (69, 25)] {
        let t = format!(
            "java.lang.UnsupportedClassVersionError: x/Y has been compiled by a more recent version of the Java Runtime (class file version {class}.0), this version of the Java Runtime only recognizes class file versions up to 51.0"
        );
        let a = analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..text(t) }).unwrap();
        assert_eq!(a.diagnoses[0].title.en, format!("This needs Java {java}"));
        assert_eq!(call_of(&a, "install-java"), ("java.install", &json!({"major": java})));
    }
    for (v, m) in [("17.0.8, Microsoft", Some(17)), ("1.8.0_51, Oracle", Some(8)), ("25", Some(25)), ("x", None)] {
        assert_eq!(java_major(v), m, "{v}");
    }
}

#[test]
fn memory_fix_keeps_other_overrides() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[]);
    ctx.instances.update("pack", |i| i.overrides.width = Some(1920)).unwrap();
    let t = report("Unexpected error", "java.lang.OutOfMemoryError: Java heap space\n\tat a.b.C.d(C.java:1)", "");
    let a = analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..text(t) }).unwrap();
    assert_eq!(a.facts.max_memory_mb, Some(2048));
    let (method, p) = call_of(&a, "more-memory");
    assert_eq!((method, &p["id"], &p["overrides"]["width"]), ("instances.update", &json!("pack"), &json!(1920)));
    let o: pumice_base::instance::Overrides = serde_json::from_value(p["overrides"].clone()).unwrap();
    assert!(matches!(o.memory, Some(MemoryChoice::Fixed { max_mb, .. }) if max_mb > 2048));
    assert_eq!(memory_steps(2048, 16384), (Some(4096), Some(1024)));
    assert_eq!(memory_steps(16384, 16384), (None, Some(8192)));
    assert_eq!(memory_steps(4096, 4096), (None, Some(2048)));
}

#[test]
fn stack_frames_name_the_mod() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[("alpha", "dev.alpha"), ("beta", "io.beta")]);
    let run = |t: String| analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..text(t) }).unwrap();
    let a = run(report(
        "Rendering screen",
        "java.lang.IllegalStateException: odd\n\tat net.minecraft.class_1.a(X.java:1)\n\tat knot//dev.alpha.gui.Panel.draw(Panel.java:7)",
        "",
    ));
    assert_eq!((a.diagnoses[0].rule_id.as_str(), a.diagnoses[0].suspects[0].mod_id.as_str()), ("mod-in-trace", "alpha"));
    assert_eq!(a.diagnoses[0].title.en, "ALPHA Mod probably caused it");
    assert_eq!(
        call_of(&a, "disable-mod:alpha"),
        ("content.toggle", &json!({"instance": "pack", "paths": ["mods/alpha.jar"], "enabled": false}))
    );
    assert_eq!(call_of(&a, "bisect").0, "bisect.start");
    let a = run(cases().into_iter().find(|c| c.0 == "fabric-missing-dependency").unwrap().2);
    assert_eq!(
        call_of(&a, "install-dependency"),
        ("content.install", &json!({"instance": "pack", "items": [{"provider": "modrinth", "projectId": "cloth-config"}]}))
    );
    // A world repair needs to know the world, and nobody has played one here.
    let a = run("[12:00:00] [IO-Worker-3/ERROR]: Failed to read chunk [12, -7]".into());
    assert!(a.diagnoses[0].fixes.iter().all(|f| f.id != "repair-world"));
    sessions::begin(&ctx, "s", &ctx.instances.get("pack").unwrap(), 1, None, 1).unwrap();
    sessions::visit_begin(&ctx, "s", "world", "Base", 2).unwrap();
    let a = run("[12:00:00] [IO-Worker-3/ERROR]: Failed to read chunk [12, -7]".into());
    assert_eq!(
        call_of(&a, "repair-world"),
        ("worlds.repair", &json!({"instance": "pack", "world": "Base", "fixes": ["drop_damaged_chunks"]}))
    );
    // Injected methods carry the id of the mod.
    let a = run(report(
        "Rendering screen",
        "java.lang.IllegalStateException: odd\n\tat net.minecraft.class_1.handler$zbc000$beta$onDraw(X.java:1)",
        "",
    ));
    assert_eq!(a.diagnoses[0].suspects[0].file.as_deref(), Some("mods/beta.jar"));
    // Mixin config names do too.
    let a = run("[12:00:00] [main/ERROR]: Mixin apply for mod alpha failed alpha.mixins.json:FooMixin from mod alpha -> net.minecraft.class_1: org.spongepowered.asm.mixin.injection.throwables.InvalidInjectionException x".into());
    assert_eq!(
        (a.diagnoses[0].rule_id.as_str(), a.diagnoses[0].title.en.as_str()),
        ("mixin-failed", "ALPHA Mod could not change the game")
    );
    // Forge names the jar in the frame, even when it is not installed here.
    let a = run(cases().into_iter().find(|c| c.0 == "missing-code").unwrap().2);
    assert_eq!((a.diagnoses[0].suspects[0].mod_id.as_str(), a.diagnoses[0].suspects[0].name.as_str()), ("create", "Create"));
}

#[test]
fn details_reach_the_texts() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let get = |id: &str| {
        let (_, exit_code, t) = cases().into_iter().find(|c| c.0 == id).unwrap();
        analyze(&ctx, &CrashAnalyzeParams { exit_code, ..text(t) }).unwrap()
    };
    let a = get("ticking-entity");
    assert!(a.diagnoses[0].explanation.en.contains("alexsmobs:crow at position 10.50, 64.00, -20.50"));
    let a = get("ticking-block-entity");
    assert!(a.diagnoses[0].explanation.en.contains("create:mechanical_press at position 100,64,-200"));
    assert_eq!(a.diagnoses[0].title.args["block"], "create:mechanical_press");
    assert_eq!(get("fabric-missing-dependency").diagnoses[0].title.en, "Mod Menu needs cloth-config");
    assert!(get("watchdog").diagnoses[0].explanation.en.contains("took 60.00 seconds"));
    assert!(get("driver-intel").diagnoses[0].explanation.en.contains("ig9icd64.dll"));
    let a = get("missing-code");
    let f = &a.facts;
    assert_eq!(
        (f.exception.as_deref(), f.mc_version.as_deref(), f.gpu.as_deref(), f.mod_count),
        (Some("java.lang.NoSuchMethodError"), Some("1.20.1"), Some("NVIDIA GeForce RTX 3060"), Some(2))
    );
    let a = get("driver-nvidia");
    assert_eq!((a.facts.java.as_deref(), a.facts.max_memory_mb), (Some("21.0.7+6"), Some(4096)));
}

#[test]
fn unknown_crashes_still_get_an_answer() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let a = analyze(&ctx, &text("nothing to see")).unwrap();
    assert_eq!(a.diagnoses[0].rule_id, "unknown");
    assert!(analyze(&ctx, &CrashAnalyzeParams::default()).is_err());
    instance(&ctx, &[]);
    let p = |file: &str| CrashAnalyzeParams { instance: Some("pack".into()), file: Some(file.into()), ..Default::default() };
    assert!(analyze(&ctx, &p("../../settings.json")).is_err());
    assert!(analyze(&ctx, &p("crash-reports/none.txt")).is_err());
}

#[test]
fn a_game_that_closed_well_is_not_explained_away() {
    use crate::stats::db;
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[]);
    // What every start with an offline account logs.
    let log = "[12:00:00] [Download-2/ERROR]: Failed to fetch user properties\n\
               com.mojang.authlib.exceptions.InvalidCredentialsException: Status: 401\n\tat a.b.C.d(C.java:1)\n\
               [12:00:09] [Render thread/INFO]: Stopping!\n";
    fsx::write_atomic(&ctx.paths.game_dir("pack").join("logs/latest.log"), log.as_bytes()).unwrap();
    let i = ctx.instances.get("pack").unwrap();
    let run = |id: &str, exit_code| {
        let t = now_ms();
        db::begin(&ctx, id, &i, t, Some(t), t).unwrap();
        db::finish(&ctx, id, &db::End { at: t + 1, exit_code: Some(exit_code), crashed: exit_code != 0, ..Default::default() }).unwrap();
        let p = CrashAnalyzeParams { instance: Some("pack".into()), session: Some(id.into()), ..Default::default() };
        analyze(&ctx, &p).unwrap().diagnoses[0].rule_id.clone()
    };
    assert_eq!(run("good", 0), "no-crash");
    assert_eq!(run("bad", 1), "unknown", "and an offline account is not the reason either");
}

#[test]
fn an_error_logged_on_the_way_is_not_the_crash() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let log = "[12:00:00] [main/WARN]: Could not check for updates\njava.lang.NoSuchMethodError: x\n\tat a.b.C.d(C.java:1)\n[12:00:01] [main/INFO]: fine\n";
    let a = analyze(&ctx, &text(log)).unwrap();
    assert!(a.diagnoses.iter().all(|d| d.confidence <= 0.55), "{:?}", a.diagnoses);
}

#[test]
fn files_of_an_instance_and_the_shared_report() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[]);
    let game = ctx.paths.game_dir("pack");
    fsx::write_atomic(
        &game.join("hs_err_pid1.log"),
        hs("EXCEPTION_ACCESS_VIOLATION", "nvoglv64.dll", "C:\\Users\\Marta Gil\\AppData\\x.dll").as_bytes(),
    )
    .unwrap();
    fsx::write_atomic(
        &game.join("crash-reports/crash-2026-12-20_18.00.00-client.txt"),
        report("Ticking entity", "java.lang.NullPointerException: C:\\Users\\Marta Gil\\x\n\tat a.b.C.d(C.java:1)", "").as_bytes(),
    )
    .unwrap();
    fsx::write_atomic(&game.join("logs/latest.log"), b"[12:00:00] [main/INFO]: Setting user: DragonKid\n").unwrap();
    let l = list(&ctx, "pack");
    assert_eq!(l.len(), 2);
    let titles: Vec<_> = l.iter().map(|f| f.title.as_str()).collect();
    assert!(titles.contains(&"Ticking entity: NullPointerException") && titles.contains(&"EXCEPTION_ACCESS_VIOLATION"), "{titles:?}");
    let a = analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..Default::default() }).unwrap();
    assert_eq!(a.files.len(), 3);
    assert!(a.report.contains("NullPointerException") && a.report.contains("| Java |"));
    for leak in ["Marta", "Gil", "abc123secret", "DragonKid"] {
        assert!(!a.report.contains(leak), "{leak} leaked:\n{}", a.report);
    }
}

#[test]
fn plugins_add_rules_as_json() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    let t = |en: &str| json!({"key": "", "en": en});
    let rule = json!([{
        "id": "gizmo", "confidence": 0.99, "any": [{"type": "line", "pattern": "Gizmo (?P<what>[a-z]+) exploded"}],
        "title": t("The {what} exploded"), "explanation": t("Boom"),
        "fixes": [{"id": "read", "label": t("Read"), "detail": t(""), "action": {"type": "link", "url": "https://example.com/{what}"}, "safe": true}]
    }]);
    assert_eq!(add_rules(&ctx, "acme", &rule).unwrap(), 1);
    let a = analyze(&ctx, &text("[12:00:00] [main/ERROR]: Gizmo flux exploded")).unwrap();
    assert_eq!((a.diagnoses[0].rule_id.as_str(), a.diagnoses[0].title.en.as_str()), ("acme:gizmo", "The flux exploded"));
    assert_eq!(a.diagnoses[0].fixes[0].action, FixAction::Link { url: "https://example.com/flux".into() });
    let bad = |c: Value| {
        add_rules(&ctx, "acme", &json!([{"id": "x", "confidence": 1.0, "any": c, "title": t(""), "explanation": t("")}])).is_err()
    };
    assert!(bad(json!([{"type": "line", "pattern": "("}])) && bad(json!([])));
    add_rules(&ctx, "acme", &json!([])).unwrap();
    assert_ne!(analyze(&ctx, &text("[12:00:00] [main/ERROR]: Gizmo flux exploded")).unwrap().diagnoses[0].rule_id, "acme:gizmo");
}

/// Prints the speed on a 200 MB log. Only an optimised build gives real numbers.
#[test]
#[ignore = "slow, writes 200 MB"]
fn live_huge_log() {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    instance(&ctx, &[]);
    let line = "[12:00:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 2034ms or 40 ticks behind\n";
    let mut s = line.repeat(200 * 1024 * 1024 / line.len());
    s.push_str("[12:00:01] [main/FATAL]: Failed\njava.lang.OutOfMemoryError: Java heap space\n\tat a.b.C.d(C.java:1)\n");
    fsx::write_atomic(&ctx.paths.game_dir("pack").join("logs/latest.log"), s.as_bytes()).unwrap();
    drop(s);
    let t = std::time::Instant::now();
    let a = analyze(&ctx, &CrashAnalyzeParams { instance: Some("pack".into()), ..Default::default() }).unwrap();
    eprintln!("200 MB in {:?}", t.elapsed());
    assert_eq!(a.diagnoses[0].rule_id, "oom-heap");
}
