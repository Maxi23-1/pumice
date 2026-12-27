//! Build the command line of the game. Pure: everything it needs comes in through [`Inputs`].

use crate::install::Plan;
use crate::install::plan::AssetMode;
use crate::meta::rules::{mentions_feature, select};
use crate::platform::{Os, Platform};
use pumice_accounts::LaunchAccount;
use pumice_base::events::QuickPlay;
use pumice_base::prelude::*;

/// 13w16a: the first version whose main class understands `--width` and `--server`.
const NEW_MAIN: i64 = 1_366_548_569_000;
/// 1.18.1, the first version with a fixed log4j.
const LOG4J_FIXED: i64 = 1_639_124_580_000;
/// 1.9. Before it, some sorting code breaks the rules that Java 7 started to check.
const SORT_FIXED: i64 = 1_456_707_600_000;

pub struct Inputs<'a> {
    pub plan: &'a Plan,
    pub platform: &'a Platform,
    pub meta: &'a Path,
    pub game_dir: &'a Path,
    pub account: &'a LaunchAccount,
    pub java_major: u32,
    /// `-Xms`, `-Xmx` and the options of the chosen preset.
    pub tuning: &'a [String],
    /// Options that record the run.
    pub recording: &'a [String],
    pub user_jvm: &'a [String],
    pub user_game: &'a [String],
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub target: Option<&'a QuickPlay>,
}

/// The command line, in the parts that matter later. No `Debug`: it contains the access token.
pub struct GameCommand {
    /// Everything before the class path option.
    pub jvm: Vec<String>,
    pub classpath: String,
    pub main_class: String,
    pub game: Vec<String>,
    /// Things the user asked for that this version cannot do.
    pub notes: Vec<Text>,
}

impl GameCommand {
    pub fn all(&self) -> Vec<String> {
        let cp = ["-cp".to_string(), self.classpath.clone(), self.main_class.clone()];
        self.jvm.iter().cloned().chain(cp).chain(self.game.iter().cloned()).collect()
    }

    /// The same, with everything that identifies the session replaced.
    pub fn redacted(&self, account: &LaunchAccount) -> Vec<String> {
        redact(self.all(), account)
    }
}

pub fn redact(args: Vec<String>, a: &LaunchAccount) -> Vec<String> {
    let secret: Vec<&str> = [&a.access_token, &a.xuid, &a.client_id].iter().map(|s| s.as_str()).filter(|s| s.len() > 1).collect();
    args.into_iter().map(|arg| secret.iter().fold(arg, |arg, s| arg.replace(s, "<redacted>"))).collect()
}

/// Replace every `${name}` that `get` knows, also in the middle of a longer string.
pub fn fill(template: &str, get: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        match after.find('}').and_then(|end| Some((end, get(&after[..end])?))) {
            Some((end, value)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str("${");
                rest = after;
            }
        }
    }
    out + rest
}

pub fn build(i: &Inputs) -> GameCommand {
    let p = i.plan;
    let mut notes = vec![];
    let show = |path: &Path| native_path(path, i.platform.os);
    let sep = i.platform.path_separator().to_string();
    let natives = show(&i.meta.join(&p.natives));
    let assets_root = show(&i.meta.join("assets"));
    let game_assets = match p.asset_mode {
        AssetMode::Objects => assets_root.clone(),
        AssetMode::Virtual => show(&i.meta.join("assets/virtual").join(fsx::sanitize_filename(&p.asset_index))),
        AssetMode::Resources => show(&i.game_dir.join("resources")),
    };
    let classpath = p.classpath.iter().map(|f| show(&i.meta.join(&f.path))).collect::<Vec<_>>().join(&sep);
    let client_jar = p.client_jar().and_then(|f| f.path.rsplit('/').next()).unwrap_or_default().to_string();
    let uuid = i.account.uuid.replace('-', "");

    let get = |name: &str| -> Option<String> {
        Some(match name {
            "auth_player_name" => i.account.name.clone(),
            "auth_uuid" => uuid.clone(),
            "auth_access_token" => i.account.access_token.clone(),
            // Only versions before 1.7 read it.
            "auth_session" if i.account.offline => "-".into(),
            "auth_session" => format!("token:{}:{uuid}", i.account.access_token),
            "auth_xuid" => i.account.xuid.clone(),
            "clientid" => i.account.client_id.clone(),
            "user_type" => i.account.user_type.clone(),
            "user_properties" | "user_property_map" => "{}".into(),
            "version_name" => p.version_id.clone(),
            "version_type" => p.version_type.clone(),
            "game_directory" => show(i.game_dir),
            "assets_root" => assets_root.clone(),
            "assets_index_name" => p.asset_index.clone(),
            "game_assets" => game_assets.clone(),
            "natives_directory" => natives.clone(),
            "library_directory" => show(&i.meta.join("libraries")),
            "classpath_separator" => sep.clone(),
            "classpath" => classpath.clone(),
            "launcher_name" => "Pumice".into(),
            "launcher_version" => pumice_base::VERSION.into(),
            "resolution_width" => i.width.to_string(),
            "resolution_height" => i.height.to_string(),
            "quickPlayPath" => "quickPlay/pumice.json".into(),
            "quickPlaySingleplayer" => match i.target {
                Some(QuickPlay::World { folder }) => folder.clone(),
                _ => return None,
            },
            "quickPlayMultiplayer" => match i.target {
                Some(QuickPlay::Server { address }) => address.clone(),
                _ => return None,
            },
            "quickPlayRealms" => match i.target {
                Some(QuickPlay::Realm { id }) => id.clone(),
                _ => return None,
            },
            _ => return None,
        })
    };

    let new_main = p.released_ms >= NEW_MAIN;
    let sized = !i.fullscreen && i.width > 0 && i.height > 0;
    let features = |f: &str| match f {
        "has_custom_resolution" => sized,
        "has_quick_plays_support" => true,
        "is_quick_play_singleplayer" => matches!(i.target, Some(QuickPlay::World { .. })),
        "is_quick_play_multiplayer" => matches!(i.target, Some(QuickPlay::Server { .. })),
        "is_quick_play_realms" => matches!(i.target, Some(QuickPlay::Realm { .. })),
        // Demo mode is for people without the game. Pumice is not for them.
        _ => false,
    };

    // JVM part.
    let mut jvm: Vec<String> = vec![];
    if p.old_format {
        match i.platform.os {
            Os::Windows => {
                // Same trick as in the newer version files: some Intel drivers look for this name.
                jvm.push("-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump".into());
            }
            Os::Macos => jvm.push("-Xdock:name=Minecraft".into()),
            Os::Linux => {}
        }
        jvm.push(format!("-Djava.library.path={natives}"));
        jvm.push("-Dminecraft.launcher.brand=Pumice".into());
        jvm.push(format!("-Dminecraft.launcher.version={}", pumice_base::VERSION));
    }
    let raw = select(&p.args.jvm, i.platform, &features);
    let mut it = raw.into_iter().peekable();
    while let Some(a) = it.next() {
        // The class path goes last, where it can be replaced when the line is too long.
        if matches!(a, "-cp" | "-classpath") && it.peek() == Some(&"${classpath}") {
            it.next();
            continue;
        }
        if a.starts_with("-DignoreList=") {
            // Forge skips jars by file name and expects the client under the name of the version.
            jvm.push(fill(&a.replace("${version_name}.jar", &client_jar), &get));
        } else {
            jvm.push(fill(a, &get));
        }
    }
    if let Some((arg, file)) = &p.logging {
        jvm.push(arg.replace("${path}", &show(&i.meta.join(file))));
    }
    jvm.extend(fixes(p.released_ms, i.java_major));
    jvm.extend(i.tuning.iter().cloned());
    jvm.extend(i.recording.iter().cloned());
    jvm.extend(i.user_jvm.iter().cloned());

    // Game part.
    let mut game: Vec<String> = select(&p.args.game, i.platform, &features).into_iter().map(|a| fill(a, &get)).collect();
    if p.old_format && new_main && sized {
        game.extend(["--width".into(), i.width.to_string(), "--height".into(), i.height.to_string()]);
    }
    if i.fullscreen && new_main {
        game.push("--fullscreen".into());
    }
    match i.target {
        Some(QuickPlay::Server { address }) if !mentions_feature(&p.args.game, "is_quick_play_multiplayer") => {
            if new_main {
                let (host, port) = split_address(address);
                game.extend(["--server".into(), host, "--port".into(), port.to_string()]);
            } else {
                notes.push(text!(
                    "game.note.noDirectServer",
                    "Minecraft {version} cannot join a server on its own. Use the multiplayer menu.",
                    version = p.mc_version
                ));
            }
        }
        Some(QuickPlay::World { folder }) if !mentions_feature(&p.args.game, "is_quick_play_singleplayer") => {
            notes.push(text!(
                "game.note.noDirectWorld",
                "Minecraft {version} cannot open a world on its own. Choose \"{world}\" in the menu.",
                version = p.mc_version,
                world = folder
            ));
        }
        Some(QuickPlay::Realm { .. }) if !mentions_feature(&p.args.game, "is_quick_play_realms") => {
            notes.push(text!(
                "game.note.noDirectRealm",
                "Minecraft {version} cannot open a realm on its own. Use the Realms menu.",
                version = p.mc_version
            ));
        }
        _ => {}
    }
    game.extend(i.user_game.iter().cloned());

    GameCommand { jvm, classpath, main_class: p.main_class.clone(), game, notes }
}

/// Options that repair old versions on current systems.
fn fixes(released_ms: i64, java: u32) -> Vec<String> {
    let mut out = vec![];
    if released_ms < LOG4J_FIXED {
        // Second lock on the Log4Shell door, for log4j 2.10 to 2.14. Older ones rely on the
        // logging file.
        out.push("-Dlog4j2.formatMsgNoLookups=true".into());
    }
    if released_ms < SORT_FIXED && java == 8 {
        // Without it: "Comparison method violates its general contract" while drawing.
        out.push("-Djava.util.Arrays.useLegacyMergeSort=true".into());
    }
    // Otherwise names and chat with accents arrive broken in the log.
    if java >= 19 {
        out.extend(["-Dstdout.encoding=UTF-8".into(), "-Dstderr.encoding=UTF-8".into()]);
    } else {
        out.extend(["-Dsun.stdout.encoding=UTF-8".into(), "-Dsun.stderr.encoding=UTF-8".into()]);
    }
    out
}

/// `host`, `host:port` and `[v6]:port`.
pub fn split_address(a: &str) -> (String, u16) {
    let a = a.trim();
    if let Some((host, rest)) = a.strip_prefix('[').and_then(|r| r.split_once(']')) {
        return (host.into(), rest.strip_prefix(':').and_then(|p| p.parse().ok()).unwrap_or(25565));
    }
    match a.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => match port.parse() {
            Ok(p) => (host.into(), p),
            Err(_) => (a.into(), 25565),
        },
        _ => (a.into(), 25565),
    }
}

/// Paths are stored with forward slashes. Forge compares some of them as text with what Java
/// reports, so give each system its own form.
fn native_path(p: &Path, os: Os) -> String {
    let s = p.to_string_lossy();
    if os == Os::Windows { s.replace('/', "\\") } else { s.into_owned() }
}

/// How long the command line gets on Windows, where 32767 characters is the limit.
pub fn line_length(program: &Path, args: &[String]) -> usize {
    // Two quotes and a space for each argument, and an escape for each quote inside.
    program.as_os_str().len() + 3 + args.iter().map(|a| a.encode_utf16().count() + a.matches('"').count() + 3).sum::<usize>()
}

/// Contents of a Java argument file: one quoted argument per line.
pub fn argfile(args: &[String]) -> String {
    let mut out = String::new();
    for a in args {
        out.push('"');
        out.push_str(&a.replace('\\', "\\\\").replace('"', "\\\""));
        out.push_str("\"\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::plan::{PlanFile, SCHEMA};
    use crate::meta::merge::merge;
    use crate::meta::model::VersionJson;
    use crate::meta::{java_of, libraries, parse_time};
    use crate::platform::{Arch, fake};

    fn json(name: &str) -> VersionJson {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/args/{name}.json"));
        fsx::read_json(&p).unwrap()
    }

    fn plan(vanilla: &str, child: Option<&str>, platform: &Platform, mode: AssetMode) -> Plan {
        let v = json(vanilla);
        let m = child.map_or_else(|| v.clone(), |c| merge(&v, &json(c)));
        let sel = libraries::select(&m.libraries, platform).unwrap();
        let file = |path: String| PlanFile { path, size: 1 };
        let jar = format!("versions/{0}/{0}.jar", v.id);
        Plan {
            schema: SCHEMA,
            platform: platform.id(),
            arch: platform.arch,
            mc_version: v.id.clone(),
            loader: None,
            version_id: m.id.clone(),
            version_type: v.kind.clone().unwrap(),
            released_ms: parse_time(v.release_time.as_deref().unwrap()).unwrap(),
            java_major: java_of(&v),
            main_class: m.main_class.clone().unwrap(),
            args: m.args(),
            old_format: v.arguments.is_none(),
            classpath: sel.classpath.iter().map(|l| file(format!("libraries/{}", l.path))).chain([file(jar)]).collect(),
            required: vec![],
            natives: format!("natives/{}-x64", v.id),
            asset_index: v.assets.clone().unwrap(),
            asset_mode: mode,
            logging: m.logging.and_then(|l| l.client).map(|c| (c.argument, format!("assets/log_configs/{}", c.file.id))),
            installed_at: 0,
        }
    }

    fn account() -> LaunchAccount {
        LaunchAccount {
            id: "a".into(),
            name: "Alex".into(),
            uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
            access_token: "TOKEN123".into(),
            user_type: "msa".into(),
            xuid: "2535400000000000".into(),
            client_id: "CLIENT".into(),
            offline: false,
        }
    }

    fn command(p: &Plan, platform: &Platform, target: Option<QuickPlay>, fullscreen: bool) -> GameCommand {
        let tuning = ["-Xms512m".to_string(), "-Xmx2048m".to_string()];
        build(&Inputs {
            plan: p,
            platform,
            meta: Path::new("/p/meta"),
            game_dir: Path::new("/p/instances/my pack/minecraft"),
            account: &account(),
            java_major: p.java_major,
            tuning: &tuning,
            recording: &[],
            user_jvm: &["-Dmine=1".into()],
            user_game: &[],
            width: 854,
            height: 480,
            fullscreen,
            target: target.as_ref(),
        })
    }

    /// Compare with a file. `UPDATE_GOLDEN=1` writes it, to be read in the diff.
    fn golden(name: &str, c: &GameCommand) {
        let text = c.redacted(&account()).join("\n").replace(pumice_base::VERSION, "VERSION") + "\n";
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/args/{name}.txt"));
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&file, &text).unwrap();
        }
        let want = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
        assert_eq!(text, want, "{name}");
        assert!(!text.contains("TOKEN123") && !text.contains("2535400000000000"), "{name} leaks the session");
        assert!(!text.contains("${"), "{name} has an unknown placeholder");
    }

    #[test]
    fn four_eras() {
        let win = fake(Os::Windows, Arch::X64, "10.0.26300");
        let server = QuickPlay::Server { address: "play.example.net:25570".into() };
        let world = QuickPlay::World { folder: "New World".into() };
        let modern = plan("26.4.1", None, &win, AssetMode::Objects);
        golden("26.4.1-world", &command(&modern, &win, Some(world.clone()), false));
        let forge = plan("1.20.1", Some("forge-1.20.1"), &win, AssetMode::Objects);
        golden("forge-1.20.1-server", &command(&forge, &win, Some(server.clone()), false));
        let old = plan("1.12.2", None, &win, AssetMode::Objects);
        golden("1.12.2-server", &command(&old, &win, Some(server.clone()), false));
        let beta = plan("b1.7.3", None, &win, AssetMode::Resources);
        assert!(beta.uses_lwjgl2() && old.uses_lwjgl2() && !forge.uses_lwjgl2() && !modern.uses_lwjgl2());
        let c = command(&beta, &win, Some(server), false);
        golden("b1.7.3", &c);
        assert_eq!(c.notes.len(), 1, "says that it cannot join on its own");
        assert_eq!(command(&old, &win, Some(world), false).notes.len(), 1);
    }

    #[test]
    fn details() {
        let mac = fake(Os::Macos, Arch::Arm64, "15.2");
        let c = command(&plan("26.4.1", None, &mac, AssetMode::Objects), &mac, None, true);
        let all = c.all();
        assert!(all.contains(&"-XstartOnFirstThread".to_string()) && all.contains(&"--fullscreen".to_string()));
        assert!(!all.contains(&"--width".to_string()) && !all.contains(&"--demo".to_string()));
        assert!(c.classpath.contains(':') && !c.classpath.contains(';'));
        // The client jar is last, and Forge is told its real name.
        let win = fake(Os::Windows, Arch::X64, "10.0.26300");
        let f = command(&plan("1.20.1", Some("forge-1.20.1"), &win, AssetMode::Objects), &win, None, false);
        let ignore = f.jvm.iter().find(|a| a.starts_with("-DignoreList=")).unwrap();
        assert!(ignore.ends_with(",1.20.1.jar"), "{ignore}");
        assert!(f.classpath.ends_with("1.20.1.jar"));
    }

    #[test]
    fn placeholders_and_addresses() {
        let get = |n: &str| (n == "a").then(|| "1".to_string());
        assert_eq!(fill("x${a}/${b}/${a", &get), "x1/${b}/${a");
        assert_eq!(split_address("h:1"), ("h".into(), 1));
        assert_eq!(split_address("[::1]:7"), ("::1".into(), 7));
        assert_eq!(split_address("::1"), ("::1".into(), 25565));
        assert_eq!(split_address("example.net"), ("example.net".into(), 25565));
        assert_eq!(argfile(&["-Dx=C:\\a b\\\"q\"".into()]), "\"-Dx=C:\\\\a b\\\\\\\"q\\\"\"\n");
        assert!(line_length(Path::new("java"), &["a".repeat(100)]) >= 107);
    }
}
