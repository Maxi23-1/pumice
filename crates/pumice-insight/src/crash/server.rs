//! Crashes of servers. Most rules of the game apply, with buttons that act on the server; the rest
//! here is what only servers do.

use super::engine::{self, Diagnosis, FixAction, FixTemplate, Input, Rule, RuleSet, Vars};
use super::rules::{self, call, ex, exm, line, manual, var};
use super::*;
use crate::mods::ModIndex;
use engine::SuspectFrom::{Reported, Stack};

/// What is known about a run of a server.
#[derive(Debug, Clone, Default)]
pub struct ServerCase {
    pub dir: PathBuf,
    /// `Paper 1.21.4 (build 232)`, for the report.
    pub software: String,
    pub loader: Option<String>,
    pub mc_version: String,
    pub memory_mb: u32,
    /// When the run began. Older files belong to other runs.
    pub since: i64,
    pub exit_code: Option<i32>,
    /// It ended by itself. Otherwise only clear problems are reported.
    pub crashed: bool,
    /// Lines that are not in `latest.log`: Java prints its own errors only on the console.
    pub console: String,
    /// `server`, and optionally `build`, `port`, `freePort`, `moreMemoryMb`, `lessMemoryMb`,
    /// `lowerView` and `backup`. Fixes that need a missing one are not offered.
    pub vars: Vars,
}

/// Rules about screens, sound, accounts and other things a server does not have.
const NOT_HERE: &[&str] = &[
    "apple-silicon",
    "audio",
    "bad-session",
    "client-mod-on-server",
    "driver-amd",
    "driver-intel",
    "driver-nvidia",
    "exit-access-violation",
    "exit-hang",
    "exit-stack-buffer",
    "gl-too-old",
    "gl-unsupported",
    "gpu-memory",
    "iris-without-sodium",
    "killed-by-user",
    "optifine-conflict",
    "optifine-fabric",
    "overlay-crash",
    "overlay-present",
    "port-in-use",
    "server-mods-differ",
    "shader-error",
    "sodium-twins",
    "vulkan-lost",
    "vulkan-missing",
];

fn update(id: &str, change: Value, label: Text, detail: Text) -> FixTemplate {
    let mut params = json!({ "server": "{server}" });
    if let (Some(p), Value::Object(c)) = (params.as_object_mut(), change) {
        p.extend(c);
    }
    call(id, "hosting.update", params, label, detail)
}

fn disable() -> FixTemplate {
    FixTemplate {
        per_suspect: true,
        ..call(
            "disable-mod",
            "hosting.content.toggle",
            json!({ "server": "{server}", "paths": ["{path}"], "enabled": false }),
            text!("crash.fix.disableMod", "Turn off {mod}"),
            text!(
                "crash.server.fix.disable.detail",
                "The file stays in its folder but does not load. You can turn it on again at any time."
            ),
        )
    }
}
fn update_one() -> FixTemplate {
    FixTemplate {
        per_suspect: true,
        ..call(
            "update-mod",
            "hosting.content.update",
            json!({ "server": "{server}", "paths": ["{path}"] }),
            text!("crash.server.fix.update", "Update {mod}"),
            text!("crash.server.fix.update.detail", "Looks for a newer version that fits this server. Its settings stay."),
        )
    }
}
fn update_all() -> FixTemplate {
    call(
        "update-mods",
        "hosting.content.update",
        json!({ "server": "{server}", "paths": [] }),
        text!("crash.server.fix.updateAll", "Update everything that is installed"),
        text!(
            "crash.server.fix.updateAll.detail",
            "Mods and plugins made for the same Minecraft version and up to date rarely break each other."
        ),
    )
}
fn install() -> FixTemplate {
    call(
        "install-dependency",
        "hosting.content.install",
        json!({ "server": "{server}", "picks": [{ "provider": "modrinth", "projectId": "{needsProject}" }] }),
        text!("crash.fix.installDependency", "Install {needs}"),
        text!("crash.server.fix.install.detail", "Downloads the version that fits this server."),
    )
}
/// Plugins have no ids that a catalogue knows, so a person has to pick the right one.
fn search_for() -> FixTemplate {
    call(
        "search-content",
        "hosting.content.search",
        json!({ "server": "{server}", "query": "{needs}" }),
        text!("crash.server.fix.search", "Search for {needs}"),
        text!("crash.server.fix.search.detail", "Opens the list of plugins, where you can install it."),
    )
}
fn more_memory() -> FixTemplate {
    update(
        "more-memory",
        json!({ "memoryMb": "{#moreMemoryMb}" }),
        text!("crash.server.fix.moreMemory", "Give the server {moreMemoryMb} MB of memory"),
        text!("crash.server.fix.nextStart", "It counts from the next start."),
    )
}
fn less_memory() -> FixTemplate {
    update(
        "less-memory",
        json!({ "memoryMb": "{#lessMemoryMb}" }),
        text!("crash.server.fix.lessMemory", "Lower the server's memory to {lessMemoryMb} MB"),
        text!("crash.server.fix.lessMemory.detail", "Your computer and the game need memory too."),
    )
}
fn lower_view() -> FixTemplate {
    call(
        "lower-view",
        "hosting.setProperties",
        json!({ "server": "{server}", "values": { "view-distance": "{lowerView}", "simulation-distance": "{lowerView}" } }),
        text!("crash.server.fix.lowerView", "Lower the view distance to {lowerView}"),
        text!(
            "crash.server.fix.lowerView.detail",
            "The server keeps a smaller part of the world awake around each player. It is the setting that helps most."
        ),
    )
}
fn no_limit() -> FixTemplate {
    call(
        "no-time-limit",
        "hosting.setProperties",
        json!({ "server": "{server}", "values": { "max-tick-time": "-1" } }),
        text!("crash.server.fix.noLimit", "Remove the time limit"),
        text!(
            "crash.server.fix.noLimit.detail",
            "The server then waits instead of ending itself. Good for a slow computer, but it hides a mod that is really stuck."
        ),
    )
}
fn auto_java() -> FixTemplate {
    update(
        "auto-java",
        json!({ "java": { "mode": "auto" } }),
        text!("crash.fix.autoJava", "Use the right Java automatically"),
        text!("crash.server.fix.autoJava.detail", "Pumice downloads the Java version that this server asks for."),
    )
}
fn this_java() -> FixTemplate {
    update(
        "use-java",
        json!({ "java": { "mode": "auto" }, "javaMajor": "{#java}" }),
        text!("crash.server.fix.useJava", "Use Java {java}"),
        text!("crash.server.fix.useJava.detail", "Pumice downloads it when it is missing. The rest of your computer does not change."),
    )
}
fn repair() -> FixTemplate {
    call(
        "repair",
        "hosting.changeVersion",
        json!({ "server": "{server}", "build": "{build}" }),
        text!("crash.server.fix.repair", "Install the server files again"),
        text!("crash.server.fix.repair.detail", "The world, the settings, the mods and the plugins stay."),
    )
}
fn restore() -> FixTemplate {
    FixTemplate {
        safe: false,
        auto: false,
        ..call(
            "restore-backup",
            "hosting.restoreBackup",
            json!({ "server": "{server}", "backup": "{backup}" }),
            text!("crash.server.fix.restore", "Go back to the last backup"),
            text!(
                "crash.server.fix.restore.detail",
                "What was built since then is not in it. How the server is now is kept as a backup too."
            ),
        )
    }
}

/// The same repair, done to a server. `None` when there is no such thing.
fn on_server(f: FixTemplate) -> Option<FixTemplate> {
    Some(match f.id.as_str() {
        "disable-mod" => disable(),
        "update-mods" => update_one(),
        "right-version" => update_one(),
        "install-dependency" => install(),
        "more-memory" => more_memory(),
        "less-memory" | "auto-memory" => less_memory(),
        "lower-settings" => lower_view(),
        "auto-java" => auto_java(),
        "install-java" => this_java(),
        "repair" => repair(),
        "restore-backup" => restore(),
        "reset-jvm" => update(
            "reset-jvm",
            json!({ "jvmArgs": [], "jvmPreset": "auto" }),
            text!("crash.fix.resetJvm", "Remove the custom Java options"),
            text!("crash.fix.resetJvm.detail", "The launcher goes back to options that are known to work."),
        ),
        "allow-folder" => manual(
            "allow-folder",
            text!("crash.server.fix.allow", "Allow Java in your antivirus"),
            text!(
                "crash.server.fix.allow.detail",
                "In Windows Security, look for ransomware protection and allow Java there. Close programs that have files of the server open."
            ),
        ),
        // Pages, tabs and worlds of an instance.
        "bisect" | "repair-world" | "reinstall-mod" | "remove-duplicate" | "remove-datapacks" | "lighter-world" | "driver-any"
        | "move-instances" => {
            return None;
        }
        _ => f,
    })
}

/// Say "server" where the text of the game talks about playing.
fn words(r: &mut Rule) {
    let (title, why) = match r.id.as_str() {
        "oom-heap" => (
            text!("crash.server.oom.title", "The server ran out of memory"),
            text!(
                "crash.server.oom.why",
                "It may only use the memory you give it, and it filled all of it. More players, mods, plugins and a higher view distance need more."
            ),
        ),
        "oom-gc" => (
            text!("crash.server.oomGc.title", "The server was almost out of memory and could not keep up"),
            text!("crash.server.oomGc.why", "Java spent nearly all its time looking for free memory and found almost none, so it gave up."),
        ),
        "oom-threads" => (
            text!("crash.server.threads.title", "The computer could not start more work for the server"),
            text!(
                "crash.server.threads.why",
                "This happens when the computer is nearly out of memory, or when a mod or plugin starts threads without end."
            ),
        ),
        "oom-direct" => (
            text!("crash.server.direct.title", "The server ran out of memory for the network and the disk"),
            text!(
                "crash.server.direct.why",
                "Besides its normal memory, the server uses a second kind for connections and chunks, and that one filled up."
            ),
        ),
        "native-memory" => (
            r.title.clone(),
            text!(
                "crash.server.native.why",
                "It was not the limit of the server: the whole computer had no memory left to give. Other programs were using it, or the server was given too much."
            ),
        ),
        "heap-too-big" => (
            text!("crash.server.heap.title", "The server was given more memory than your computer has free"),
            text!(
                "crash.server.heap.why",
                "Java tried to reserve all of it and the computer did not have that much. Choose a smaller number."
            ),
        ),
        "bad-jvm-option" => (
            r.title.clone(),
            text!(
                "crash.server.option.why",
                "The server starts Java with a custom option that this Java version does not know: {option}. Options from the internet are often made for another version."
            ),
        ),
        "gc-conflict" => (
            r.title.clone(),
            text!("crash.server.gc.why", "Java can only use one memory cleaner at a time, and the options of this server ask for two."),
        ),
        "game-files-missing" => (
            text!("crash.server.files.title", "Files of the server are missing or damaged"),
            text!(
                "crash.server.files.why",
                "Java could not find the server itself. A download may have been cut off, or an antivirus removed a file."
            ),
        ),
        "wrong-minecraft-version" => (
            r.title.clone(),
            text!(
                "crash.server.wrongMinecraft.why",
                "Every mod file is made for certain Minecraft versions, and {mod} does not support the one of this server."
            ),
        ),
        "mod-startup" | "forge-mod-failed" => (
            r.title.clone(),
            text!(
                "crash.server.entrypoint.why",
                "Every mod gets a moment to prepare itself when the server starts. {mod} had an error in that moment, so the server could not go on."
            ),
        ),
        "server-tick" => (
            text!("crash.server.tick.title", "Something in the world made the server stop"),
            text!(
                "crash.server.tick.why",
                "The server moves the whole world twenty times a second. Something in one of those steps failed, most often because of a mod or plugin."
            ),
        ),
        "watchdog" => (
            text!("crash.server.watchdog.title", "The server froze and ended itself"),
            text!(
                "crash.server.watchdog.why",
                "One step of the world must take less than a blink, but this one did not end within the time limit. A mod or plugin in a loop, very big farms, a slow disk or too little memory cause this."
            ),
        ),
        "disk-full" => (
            r.title.clone(),
            text!(
                "crash.server.disk.why",
                "The server could not save because there is no space left. Free some space before starting it again, or the world could be damaged."
            ),
        ),
        "corrupt-level" | "corrupt-chunk" => (
            r.title.clone(),
            text!(
                "crash.server.corrupt.why",
                "A file of the world cannot be read. This happens when the computer or the server stops while saving. A backup from before brings it back."
            ),
        ),
        "duplicate-mods" => (
            r.title.clone(),
            text!(
                "crash.server.duplicate.why",
                "There are two files of the same mod or plugin, and the server does not know which one to use. Turn one of them off."
            ),
        ),
        "exit-1" => (
            text!("crash.server.exit1.title", "The server ended without saying why"),
            text!(
                "crash.server.exit1.why",
                "There is no crash report and the log has no clear error. A mod that fails very early, damaged files or a wrong Java can cause this."
            ),
        ),
        "exit-137" => (
            text!("crash.server.exit137.title", "The system ended the server, probably to save memory"),
            text!(
                "crash.server.exit137.why",
                "When the computer runs out of memory, the system ends the biggest program, and that was the server."
            ),
        ),
        "exit-143" | "exit-130" => (
            text!("crash.server.exit143.title", "Another program asked the server to end"),
            text!(
                "crash.server.exit143.why",
                "The server did not fail. The system or another program told it to stop, for example because the computer was turned off."
            ),
        ),
        _ => return,
    };
    (r.title, r.explanation) = (title, why);
}

/// A plugin jar in a frame of Paper: `Shop.jar//com.example.Shop.tick(Shop.java:20)`.
const PLUGIN_FRAME: &str = r"(?P<file>[A-Za-z0-9_.+\-\[\]() ]+\.jar)//(?P<cls>[a-zA-Z0-9_.$]+)\.[a-zA-Z0-9_$<>]+\(";
const CLIENT_CLASS: &str = r"(?P<cls>(?:net[./]minecraft[./]client|com[./]mojang[./]blaze3d|org[./]lwjgl)[./][\w./$]+)";

fn only_servers() -> Vec<Rule> {
    let frozen = [
        line(r"(?i)a single server tick took (?P<seconds>[0-9.,]+) seconds"),
        line(r"Description: Watching Server"),
        line(r"The server has stopped responding!"),
        line(r"Considering it to be crashed, server will forcibly shutdown"),
    ];
    vec![
        Rule::new(
            "server-eula",
            0.99,
            text!("crash.server.eula.title", "Mojang's licence for servers was not accepted"),
            text!("crash.server.eula.why", "Everyone who runs a Minecraft server has to agree to it first. You can read it at minecraft.net/eula."),
        )
        .any([line(r"You need to agree to the EULA")])
        .fix(FixTemplate {
            safe: false,
            auto: false,
            ..call(
                "accept-eula",
                "hosting.acceptEula",
                json!({ "server": "{server}", "accept": true }),
                text!("crash.server.fix.eula", "I accept the licence"),
                text!("crash.server.fix.eula.detail", "Only do this after reading it."),
            )
        })
        .beats(&["exit-1"]),
        Rule::new(
            "server-port",
            0.98,
            text!("crash.server.port.title", "Port {port} is already in use"),
            text!("crash.server.port.why", "Only one program can use a network port at a time. Often it is another Minecraft server that is still running."),
        )
        .any([line(r"FAILED TO BIND TO PORT|Failed to bind to port|(?i:address already in use)"), ex(r"^java\.net\.BindException$")])
        .fix(update(
            "other-port",
            json!({ "port": "{#freePort}" }),
            text!("crash.server.fix.port", "Use port {freePort}"),
            text!("crash.server.fix.port.detail", "Nobody uses it right now. Friends need the new address."),
        ))
        .beats(&["exit-1", "server-tick"]),
        Rule::new(
            "server-client-mod",
            0.96,
            text!("crash.server.clientMod.title", "{mod} only works in the game, not on a server"),
            text!("crash.server.clientMod.why", "It asked for a part of Minecraft that draws the screen, and a server has no screen. Turn it off here. Players can keep it."),
        )
        .all([
            // Any of these is enough by itself.
            line(&format!(
                r"for invalid dist DEDICATED_SERVER|in environment type SERVER|(?:NoClassDefFoundError|ClassNotFoundException|ClassMetadataNotFoundException): {CLIENT_CLASS}|only (?:be )?(?:runs?|used|loaded|installed) on (?:the )?client"
            )),
        ])
        .any([
            line(r"provided by '(?P<modId>[^']+)'"),
            line(r"Failed to create mod instance\. ModID: (?P<modId>[a-z0-9_-]+)"),
            line(r"[\w.\-]+\.json:\S+ from mod (?P<modId>[a-z0-9_-]+)"),
            line(r"(?P<mod>[^(]{2,60}?) \((?P<modId>[a-z0-9_-]+)\) (?:has failed to load correctly|encountered an error during)"),
            line(r"Attempted to load class (?P<cls>\S+) for invalid dist DEDICATED_SERVER"),
            line(r"Cannot load class (?P<cls>\S+) in environment type SERVER"),
            line(CLIENT_CLASS),
            line(r"for invalid dist DEDICATED_SERVER|in environment type SERVER|only (?:be )?(?:runs?|used|loaded|installed) on (?:the )?client"),
        ])
        .suspects([var("modId"), Stack, Reported])
        .fix(disable())
        .beats(&["missing-code", "exit-1", "mod-startup", "forge-mod-failed", "mixin-failed", "server-tick", "fabric-incompatible", "server-plugin-enable"]),
        Rule::new(
            "server-plugin-dependency",
            0.9,
            text!("crash.missingDependency.title", "{mod} needs {needs}"),
            text!("crash.server.pluginNeeds.why", "Some plugins are built on top of others. {mod} was not loaded because {needs} is not installed."),
        )
        .any([
            line(r"Unknown/missing dependency plugins: \[(?P<needs>[^\],]+)[^\]]*\]\. Please download and install these plugins to run '(?P<mod>(?P<modId>[^']+))'"),
            exm(r"UnknownDependencyException$", r"^(?:Unknown dependency )?(?P<needs>[A-Za-z0-9_\-]+)(?:\.|$)"),
        ])
        .suspects([var("modId"), var("file")])
        .fix(search_for())
        .fix(disable())
        .beats(&["server-plugin-load"]),
        Rule::new(
            "server-plugin-folia",
            0.85,
            text!("crash.server.folia.title", "{file} does not support this kind of server"),
            text!("crash.server.folia.why", "Folia and Canvas split the world into parts that run at the same time. Only plugins made for that are loaded."),
        )
        .any([line(r"Could not load (?:plugin )?'(?:plugins[/\\])?(?P<file>[^']+)'.*not marked as supporting Folia")])
        .suspects([var("file")])
        .fix(disable())
        .beats(&["server-plugin-load"]),
        Rule::new(
            "server-plugin-version",
            0.85,
            text!("crash.server.pluginApi.title", "{mod} is made for a newer Minecraft"),
            text!("crash.server.pluginApi.why", "The plugin asks for version {range}, which this server does not have. Look for an older file of the plugin, or update the server."),
        )
        .any([line(r"Unsupported API version (?P<range>[0-9.]+)")])
        .suspects([var("file")])
        .fix(disable())
        .beats(&["server-plugin-load"]),
        Rule::new(
            "server-plugin-twice",
            0.88,
            text!("crash.server.pluginTwice.title", "The plugin {mod} is installed twice"),
            text!("crash.server.duplicate.why", "There are two files of the same mod or plugin, and the server does not know which one to use. Turn one of them off."),
        )
        .any([line(r"Ambiguous plugin name [`'](?P<mod>[^`']+)' for files [`'](?:plugins[/\\])?(?P<a>[^`']+)' and [`'](?:plugins[/\\])?(?P<b>[^`']+)'")])
        .suspects([var("a"), var("b")])
        .fix(disable()),
        Rule::new(
            "server-plugin-enable",
            0.82,
            text!("crash.server.pluginEnable.title", "The plugin {mod} failed while starting"),
            text!("crash.server.pluginEnable.why", "The server goes on without it. Most often it is made for another Minecraft version, or its settings have a mistake."),
        )
        .any([
            line(r"Error occurred while enabling (?P<mod>(?P<modId>\S+)) v\S* ?\(Is it up to date\?\)"),
            line(r"Error initializing plugin '(?P<mod>(?P<modId>[^']+))'"),
        ])
        .suspects([var("modId")])
        .fix(update_one())
        .fix(disable()),
        Rule::new(
            "server-plugin-load",
            0.75,
            text!("crash.server.pluginLoad.title", "{file} could not be loaded"),
            text!("crash.server.pluginLoad.why", "The server skipped this plugin. The file may be damaged, or made for another kind of server or another version."),
        )
        .any([line(r"Could not load (?:plugin )?'(?:plugins[/\\])?(?P<file>[^']+)' in (?:folder )?'"), line(r"Error loading plugin: .*?(?P<file>[^/\\' ]+\.jar)")])
        .suspects([var("file")])
        .fix(update_one())
        .fix(disable()),
        Rule::new(
            "server-plugin-frozen",
            0.93,
            text!("crash.server.pluginFrozen.title", "{mod} froze the server"),
            text!("crash.server.pluginFrozen.why", "The server did not get an answer for so long that it ended itself, and it was busy with the code of {mod} at that moment."),
        )
        .all([line(PLUGIN_FRAME)])
        .any(frozen)
        .suspects([var("file")])
        .fix(update_one())
        .fix(disable())
        .fix(no_limit())
        .beats(&["watchdog", "server-tick"]),
        Rule::new(
            "server-world-newer",
            0.96,
            text!("crash.server.worldNewer.title", "The world was saved with a newer Minecraft"),
            text!("crash.server.worldNewer.why", "Worlds cannot go back to an older version. Update the server, or go back to a backup from before the update."),
        )
        .any([line(r"created by a newer version of|saved with newer version of minecraft|saved in a newer version|Loading a newer version is not supported")])
        .fix(restore())
        .beats(&["corrupt-chunk", "corrupt-level", "exit-1", "server-tick"]),
    ]
}

/// The rules for servers, compiled once.
pub fn rule_set() -> Result<&'static RuleSet> {
    static SET: std::sync::OnceLock<RuleSet> = std::sync::OnceLock::new();
    if let Some(s) = SET.get() {
        return Ok(s);
    }
    let mut all: Vec<Rule> = rules::builtin().into_iter().filter(|r| !NOT_HERE.contains(&r.id.as_str())).collect();
    for r in &mut all {
        words(r);
        r.fixes = std::mem::take(&mut r.fixes).into_iter().filter_map(on_server).collect();
        match r.id.as_str() {
            "watchdog" => r.fixes = vec![update_one(), disable(), lower_view(), more_memory(), no_limit()],
            "oom-heap" | "oom-gc" => r.fixes = vec![more_memory(), lower_view(), rules::close_programs()],
            "duplicate-mods" => r.fixes = vec![disable()],
            "datapack-registry" => r.fixes = vec![update_all(), restore()],
            "forge-dependencies" | "fabric-incompatible" => r.fixes = vec![update_all()],
            _ => {}
        }
    }
    all.extend(only_servers());
    let set = RuleSet::new(all)?;
    Ok(SET.get_or_init(|| set))
}

/// Explain why a server stopped, or what is wrong with one that runs. Blocking.
pub fn analyze_server(ctx: &App, case: &ServerCase) -> Result<CrashAnalysis> {
    let rules = rule_set()?;
    let mut input = Input {
        exit_code: case.exit_code,
        mods: ModIndex::load_dir(ctx, &case.dir, &["mods", "plugins"], &Default::default()).unwrap_or_default(),
        loader: case.loader.clone(),
        vars: case.vars.clone(),
        ..Default::default()
    };
    // File times are rounded to seconds on some disks.
    let of_this_run = |p: &Path| fsx::mtime_ms(p).is_some_and(|t| t >= case.since - 2_000);
    let mut files: Vec<Source> = vec![];
    if case.crashed {
        for kind in [CrashFileKind::CrashReport, CrashFileKind::JvmError] {
            let newest = list_in(&case.dir).into_iter().find(|f| f.kind == kind && f.time >= case.since - 2_000);
            files.extend(newest.map(|f| Source { content: Content::File(case.dir.join(&f.file)), name: f.file }));
        }
    }
    let log = case.dir.join("logs/latest.log");
    if of_this_run(&log) {
        files.push(Source { name: "logs/latest.log".into(), content: Content::File(log) });
    }
    if !case.console.trim().is_empty() {
        files.push(Source { name: "console".into(), content: Content::Text(case.console.clone()) });
    }
    let mut facts = LogFacts::default();
    for s in &files {
        read_source(rules, &mut input, &mut facts, s)?;
    }
    distinct_traces(&mut input);
    let mut facts = key_facts(&input, facts, None);
    facts.mc_version = Some(case.mc_version.clone());
    facts.loader = Some(case.software.clone());
    facts.max_memory_mb = facts.max_memory_mb.or(Some(case.memory_mb as u64));
    facts.gpu = None;
    input.java = facts.java.as_deref().and_then(java_major);

    let mut diagnoses = rules.run(&input);
    if case.crashed {
        diagnoses.retain(|d| d.confidence >= 0.2);
        unknown(&input, &mut diagnoses);
    } else {
        diagnoses.retain(|d| d.confidence >= 0.7);
        if diagnoses.is_empty() {
            let r = Rule::new(
                "no-crash",
                0.9,
                text!("crash.server.none.title", "Nothing is wrong"),
                text!("crash.server.none.why", "The log of this server shows no problem that Pumice knows."),
            );
            diagnoses.push(engine::finish_rule(&r, &input, vec![]));
        }
    }
    diagnoses.truncate(6);
    let mut a = CrashAnalysis {
        instance: None,
        session: None,
        files: files.into_iter().map(|f| f.name).collect(),
        diagnoses,
        facts,
        stack_trace: stack_of(&input),
        report: String::new(),
    };
    a.report = markdown(&a, &input);
    Ok(a)
}

/// When no rule is sure, what the stack trace names is the best lead.
fn unknown(input: &Input, out: &mut Vec<Diagnosis>) {
    if out.first().is_some_and(|d| d.confidence >= 0.5) {
        return;
    }
    let suspects = suspects_of(input);
    if suspects.is_empty() {
        let r = Rule::new(
            "unknown",
            0.2,
            text!("crash.server.unknown.title", "The server stopped, and the cause is not clear"),
            text!("crash.server.unknown.why", "This does not look like any problem that Pumice knows. The last lines of the log usually say more. If you added a mod or plugin lately, turn it off first."),
        )
        .fix(update_all())
        .fix(repair())
        .fix(manual(
            "ask",
            text!("crash.server.fix.ask", "Ask for help"),
            text!("crash.server.fix.ask.detail", "Copy the report below. It holds no names, addresses or passwords."),
        ));
        out.push(engine::finish_rule(&r, input, vec![]));
        return;
    }
    let r = Rule::new(
        "mod-in-trace",
        0.55,
        text!("crash.modInTrace.title", "{mod} probably caused it"),
        text!("crash.server.modInTrace.why", "The code of {mod} was running when the server stopped. That makes it the first suspect, although something else may have confused it."),
    )
    .fix(update_one())
    .fix(disable());
    out.insert(0, engine::finish_rule(&r, input, suspects));
}

/// Mods and plugins to switch off, the most likely first. Empty when the cause is something else.
pub fn culprits(a: &CrashAnalysis) -> Vec<String> {
    let Some(d) = a.diagnoses.first().filter(|d| d.confidence >= 0.5) else { return vec![] };
    let mut out: Vec<String> = vec![];
    for f in d.fixes.iter().filter(|f| f.id.starts_with("disable-mod")) {
        if let FixAction::Call { params, .. } = &f.action {
            out.extend(params["paths"][0].as_str().map(str::to_string));
        }
    }
    out
}
