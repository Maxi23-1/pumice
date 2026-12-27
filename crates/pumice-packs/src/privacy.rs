//! What must not leave this computer, and what must not come in.

use pumice_base::prelude::*;

/// Files that hold logins. Never copied by an importer, never exported, never opened.
pub fn is_credential(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('\\', "/");
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    // A mod may be called anything.
    if [".jar", ".jar.disabled", ".zip", ".litemod"].iter().any(|e| name.ends_with(e)) {
        return false;
    }
    // Whole folders: account switchers that hide theirs, and the profile of a built-in browser.
    let folder = |d: &str| {
        d.contains("_ias_")
            || d.contains("credential")
            || d.contains("do_not_send")
            || matches!(
                d,
                "session storage"
                    | "local storage"
                    | "indexeddb"
                    | "login data"
                    | "login data for account"
                    | "cookies"
                    | "trust tokens"
                    | "web data"
            )
    };
    if lower.split('/').any(folder) {
        return true;
    }
    let stem = name.split('.').next().unwrap_or(name);
    // `launcher_accounts*.json`, `microsoft_accounts.json`, `accounts.json`, `accounts.nbt`
    stem.ends_with("accounts") || stem.starts_with("launcher_accounts") || stem.starts_with("accounts")
        || name.contains("msa_credentials") || stem.starts_with("launcher_msa") || stem.ends_with("_msa") || stem == "msa"
        || name.contains("credential")
        // Older versions of the official launcher kept logins here.
        || stem.starts_with("launcher_profiles") || stem.contains("tlauncher_profiles") || stem == "tlauncherprofiles"
        // In-Game Account Switcher and friends
        || stem == "ias" || stem.starts_with("ias_") || name.contains("_ias_") || name.ends_with(".iasx") || name.ends_with(".iasp")
        || stem == "alts" || stem.ends_with("_alts")
        || stem == "token" || stem == "tokens" || stem.ends_with("_token") || stem.ends_with("-token") || stem.ends_with("_tokens")
        || stem == "session" && name.ends_with(".json")
        || matches!(name, "auth.json" | "oauth.json" | ".env" | "clientid_v2.txt" | "refresh_token.txt" | "spotify_auth.json")
        || matches!(name.rsplit('.').next(), Some("pem" | "p12" | "pfx" | "jks" | "keystore"))
        // Prism's and Modrinth's own databases, when an instance folder sits inside the launcher's.
        || name == "app.db" || name.starts_with("app.db-") || name.starts_with("gdl_conf.db")
}

/// Lists of players this computer has met.
pub fn is_personal(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    matches!(
        name,
        "usercache.json"
            | "usernamecache.json"
            | "username-cache.json"
            | "command_history.txt"
            | "realms_persistence.json"
            | "banned-ips.json"
    ) || name.ends_with(".dat_old")
}

/// Rebuilt by the game or the mods, or of no use anywhere else.
pub fn is_junk(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.split('/');
    let top = parts.next().unwrap_or("");
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    matches!(
        top,
        "logs" | "crash-reports" | "debug" | ".mixin.out" | ".cache" | "cache" | "caches" | "tmp" | "temp" | "webcache" | "webcache2"
            | "server-resource-packs" | "downloads" | "natives" | "jcef-cache" | "mcef-cache" | "cef_cache" | "dynamic-resource-pack-cache"
            | ".replay_cache" | "patchy" | "telemetry" | "$recycle.bin" | "__macosx" | "profilekeys" | "quickplay" | ".sl_password"
    ) || lower.split('/').any(|d| matches!(d, "webcache" | "webcache2" | "jcef-cache" | "mcef-cache" | "cef_cache"))
        || top.starts_with("natives-")
        || top.ends_with("-natives")
        || lower.starts_with(".fabric/")
        || lower.starts_with(".quilt/")
        || lower == ".fabric" || lower == ".quilt"
        || lower.starts_with("mods/.connector") || lower.starts_with("mods/.index") || lower.starts_with("mods/.cache")
        || name.ends_with(".log") || name.ends_with(".log.gz") || name.ends_with(".tmp") || name.ends_with(".part")
        || name.starts_with("hs_err_pid") || name.starts_with("replay_pid") || name.ends_with(".hprof")
        || matches!(name, "thumbs.db" | ".ds_store" | "desktop.ini")
        // Prism and Pandora keep notes next to each mod.
        || (top == "mods" && name.starts_with('.') && name.ends_with(".aux.json"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyRisk {
    /// A login, or a file known to hold one.
    Credential,
    /// Something that looks like a password or an API key.
    Secret,
    /// The name of your user account on this computer, inside a path.
    UserName,
    /// Addresses of servers.
    ServerAddress,
    /// Players you met, commands you typed, logs.
    Personal,
}

const SECRET_NAMES: &[&str] = &[
    "token",
    "password",
    "passwd",
    "secret",
    "apikey",
    "api_key",
    "api-key",
    "accesstoken",
    "access_token",
    "refreshtoken",
    "refresh_token",
    "webhook",
    "sessionid",
    "session_id",
    "privatekey",
    "private_key",
];

/// Look inside a small text file. Never returns what it found, only what kind of thing it is.
pub fn risks_in(path: &str, bytes: &[u8]) -> Vec<PrivacyRisk> {
    let mut out = Vec::new();
    if is_credential(path) {
        out.push(PrivacyRisk::Credential);
    }
    if is_personal(path) || path.starts_with("logs/") || path.starts_with("crash-reports/") {
        out.push(PrivacyRisk::Personal);
    }
    if path == "servers.dat" {
        out.push(PrivacyRisk::ServerAddress);
    }
    // Binary files are not searched, and neither is anything too large to be a setting.
    if bytes.len() <= 2 * 1024 * 1024 && !bytes.contains(&0) {
        let text = String::from_utf8_lossy(bytes);
        if text.lines().any(has_secret) {
            out.push(PrivacyRisk::Secret);
        }
        if has_user_path(&text) {
            out.push(PrivacyRisk::UserName);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn has_secret(line: &str) -> bool {
    // JSON web tokens and Discord webhooks give themselves away.
    if line.contains("eyJ")
        && line
            .split(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c)))
            .any(|w| w.starts_with("eyJ") && w.len() > 60 && w.contains('.'))
    {
        return true;
    }
    if line.contains("discord.com/api/webhooks/") || line.contains("discordapp.com/api/webhooks/") {
        return true;
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with("//") {
        return false;
    }
    let Some((name, value)) = line.split_once(['=', ':']) else { return false };
    let name = name.trim().trim_matches(['"', '\'', ' ']).to_ascii_lowercase();
    // The last word of a dotted name is the setting.
    let name = name.rsplit(['.', ' ', '\t']).next().unwrap_or("");
    if !SECRET_NAMES.iter().any(|s| name == *s || name.ends_with(s) && name.len() < 40) {
        return false;
    }
    let value = value.trim().trim_end_matches(',').trim_matches(['"', '\'']);
    value.len() >= 6
        && !matches!(value.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "none" | "changeme" | "disabled")
        && !value.starts_with(['{', '[', '<', '$'])
        && !value.contains(' ')
}

fn has_user_path(text: &str) -> bool {
    let lower = text.to_ascii_lowercase().replace("\\\\", "/").replace('\\', "/");
    ["c:/users/", "/home/", "/users/"].iter().any(|p| {
        lower.match_indices(p).any(|(at, _)| {
            let name: String = lower[at + p.len()..].chars().take_while(|c| c.is_alphanumeric() || "-_. ".contains(*c)).collect();
            // `/home/` is also a word in web addresses and in game commands.
            let rest = lower[at + p.len() + name.len()..].starts_with('/');
            rest && !name.is_empty() && !matches!(name.as_str(), "public" | "default" | "user" | "username")
        })
    })
}

/// JVM arguments that come from somebody else. Returns `(kept, refused)`: a Java argument can run
/// any program, so only the ones that tune the machine pass.
pub fn safe_jvm_args(args: impl IntoIterator<Item = impl AsRef<str>>) -> (Vec<String>, Vec<String>) {
    let (mut kept, mut refused) = (vec![], vec![]);
    for a in args {
        let a = a.as_ref().trim();
        if a.is_empty() {
            continue;
        }
        let l = a.to_ascii_lowercase();
        let fine = if a.contains(['\n', '\r', '\0']) {
            false
        } else if let Some(x) = l.strip_prefix("-xx:") {
            safe_flag(x)
        } else if let Some(x) = l.strip_prefix("-d") {
            safe_property(x)
        } else {
            ["-xmx", "-xms", "-xmn", "-xss"].iter().any(|p| l.starts_with(p))
                || matches!(l.as_str(), "-server" | "-client" | "--enable-preview")
                || l.starts_with("--enable-native-access=")
        };
        if fine { kept.push(a.to_string()) } else { refused.push(a.to_string()) }
    }
    (kept, refused)
}

/// `-XX:` options that switch something or set a number. The ones that take text can name a file to
/// load or a command to run, so only known ones pass.
fn safe_flag(x: &str) -> bool {
    if let Some(name) = x.strip_prefix(['+', '-']) {
        return name != "startattachlistener" && name.chars().all(|c| c.is_ascii_alphanumeric());
    }
    let Some((name, value)) = x.split_once('=') else { return false };
    let number = value.trim_end_matches(['k', 'm', 'g', 't', '%']);
    let number = number.strip_prefix('-').unwrap_or(number);
    let numeric = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit() || c == '.');
    let word = !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric());
    numeric || word && ["shenandoahgcheuristics", "shenandoahgcmode", "nativememorytracking"].contains(&name)
}

/// System properties that cannot name a file, an address or a class of the Java runtime.
fn safe_property(x: &str) -> bool {
    const REFUSED: [&str; 18] = [
        "java.",
        "javax.",
        "jdk.",
        "sun.",
        "com.sun.",
        "http",
        "ftp.",
        "socks",
        "log4j",
        "logback",
        "jna.",
        "org.lwjgl.",
        "fabric.",
        "loader.",
        "quilt.",
        "minecraft.api",
        "authlib",
        "user.",
    ];
    const HARMLESS: [&str; 5] =
        ["java.net.preferipv4stack", "java.net.preferipv6addresses", "java.awt.headless", "sun.rmi.dgc.", "sun.java2d."];
    let (name, value) = x.split_once('=').unwrap_or((x, ""));
    let known = HARMLESS.iter().any(|h| name.starts_with(h)) || !REFUSED.iter().any(|r| name.starts_with(r));
    known && !value.contains(['/', '\\', ':', '$', '%'])
}

/// Take `-Xmx` and `-Xms` out of a list of arguments. Returns `(min, max)` in MiB.
pub fn split_memory(args: Vec<String>) -> (Option<(u32, u32)>, Vec<String>) {
    let (mut min, mut max, mut rest) = (None, None, vec![]);
    for a in args {
        let l = a.to_ascii_lowercase();
        if let Some(v) = l.strip_prefix("-xmx").and_then(megabytes) {
            max = Some(v);
        } else if let Some(v) = l.strip_prefix("-xms").and_then(megabytes) {
            min = Some(v);
        } else {
            rest.push(a);
        }
    }
    (max.map(|m| (min.unwrap_or(512).min(m), m)), rest)
}

fn megabytes(s: &str) -> Option<u32> {
    let digits = s.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let n: u64 = digits.parse().ok()?;
    let mb = match &s[digits.len()..] {
        "" => n / 1024 / 1024,
        "k" => n / 1024,
        "m" => n,
        "g" => n.checked_mul(1024)?,
        "t" => n.checked_mul(1024 * 1024)?,
        _ => return None,
    };
    u32::try_from(mb).ok().filter(|m| (64..=1024 * 1024).contains(m))
}

/// Split a command line the way launchers do: spaces, with quotes.
pub fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut word, mut quote, mut any) = (vec![], String::new(), None, false);
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => (quote, any) = (Some(c), true),
            (None, c) if c.is_whitespace() => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            (_, c) => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_names() {
        for bad in [
            "accounts.json",
            "launcher_accounts.json",
            "launcher_accounts_microsoft_store.json",
            "launcher_msa_credentials.bin",
            "launcher_msa_credentials_microsoft_store.bin",
            "launcher_profiles.json",
            "essential/microsoft_accounts.json",
            "config/ias.json",
            "config/ias_v3.json",
            "x_IAS_y.txt",
            "config/token.txt",
            "config/discord_token.json",
            "wurst/alts.encrypted_json",
            "app.db",
            "app.db-wal",
            "meteor-client/accounts.nbt",
            "keys/me.pem",
            "auth.json",
            "TlauncherProfiles.json",
            "_IAS_ACCOUNTS_DO_NOT_SEND_TO_ANYONE/.hidden/accounts_v1.do_not_send_to_anyone",
            "_IAS_ACCOUNTS_DO_NOT_SEND_TO_ANYONE/.hidden/x",
            "mods/browser/Session Storage/000003.log",
            "config/web/Login Data",
        ] {
            assert!(is_credential(bad), "{bad}");
        }
        for ok in [
            "mods/ias-9.0.jar",
            "mods/accounts.jar.disabled",
            "config/sodium-options.json",
            "options.txt",
            "config/tokenenchanter-common.toml",
            "config/bias.json",
            "saves/w/session.lock",
        ] {
            assert!(!is_credential(ok), "{ok}");
        }
    }

    #[test]
    fn finds_secrets_without_repeating_them() {
        let r = |p: &str, t: &str| risks_in(p, t.as_bytes());
        assert_eq!(r("config/a.toml", "botToken = \"abcdef123456\""), [PrivacyRisk::Secret]);
        assert_eq!(r("config/a.json", "{\n \"password\": \"hunter22\",\n}"), [PrivacyRisk::Secret]);
        assert_eq!(r("config/a.json", "\"password\": \"\""), []);
        assert_eq!(r("config/a.toml", "# token = \"put it here\"\nuseToken = true"), []);
        assert_eq!(r("config/a.txt", "last=C:\\\\Users\\\\someone\\\\Pictures"), [PrivacyRisk::UserName]);
        assert_eq!(r("config/a.txt", "see https://example.com/home/ for help"), []);
        assert_eq!(r("servers.dat", "\0"), [PrivacyRisk::ServerAddress]);
        assert_eq!(r("config/ias.json", "{}"), [PrivacyRisk::Credential]);
        assert_eq!(r("logs/latest.log", "x"), [PrivacyRisk::Personal]);
    }

    #[test]
    fn jvm_arguments() {
        let (k, r) = safe_jvm_args(split_args(
            "-Xmx4G -XX:+UseG1GC \"-Dsome.flag=a b\" -javaagent:x.jar -XX:OnOutOfMemoryError=calc @file -Dlog4j.configurationFile=http://x -cp x",
        ));
        assert_eq!(k, ["-Xmx4G", "-XX:+UseG1GC", "-Dsome.flag=a b"]);
        assert_eq!(r.len(), 6);
        let (m, rest) = split_memory(k);
        assert_eq!((m, rest.len()), (Some((512, 4096)), 2));
        assert_eq!(split_memory(vec!["-Xmx512m".into(), "-Xms1g".into()]).0, Some((512, 512)));
    }

    #[test]
    fn jvm_arguments_that_take_text() {
        // What packs really use, among them the well-known server flags.
        let fine = "-XX:MaxGCPauseMillis=200 -XX:+ParallelRefProcEnabled -XX:G1HeapRegionSize=8M -XX:-UseAdaptiveSizePolicy \
                    -XX:G1MixedGCLiveThresholdPercent=90 -XX:ShenandoahGCHeuristics=compact -Dfml.readTimeout=180 \
                    -Djava.net.preferIPv4Stack=true -Dsun.rmi.dgc.server.gcInterval=2147483646 -Dfile.encoding=UTF-8";
        assert_eq!(safe_jvm_args(split_args(fine)).1, Vec::<String>::new());
        let bad = "-XX:AllocateHeapAt=/tmp/x -XX:JVMCILibPath=x -XX:OnError=calc -XX:Flags=x.txt -XX:CompileCommandFile=x \
                   -XX:+StartAttachListener -XX:VMOptionsFile=x -Djava.system.class.loader=Evil -Dhttp.proxyHost=evil \
                   -Dsome.file=//server/share -Dsome.url=http:x -Dlog4j2.configurationFile=x.xml -Duser.home=x \
                   --add-opens=java.base/java.lang=ALL-UNNAMED -Xbootclasspath/a:x.jar -jar --class-path=x";
        assert_eq!(safe_jvm_args(split_args(bad)).0, Vec::<String>::new());
    }

    #[test]
    fn junk() {
        for j in [
            "logs/latest.log",
            "crash-reports/x.txt",
            "natives-1.12/x.dll",
            ".fabric/remappedJars/a.jar",
            "hs_err_pid1.log",
            "mods/.index/a.pw.toml",
            "mods/mcef-cache/x",
        ] {
            assert!(is_junk(j), "{j}");
        }
        for k in ["mods/a.jar", "config/logs.toml", "saves/logs/level.dat", "resourcepacks/a.zip"] {
            assert!(!is_junk(k), "{k}");
        }
    }
}
