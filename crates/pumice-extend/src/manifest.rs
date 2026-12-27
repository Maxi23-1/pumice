//! `plugin.json`: reading, validation, and the permissions a plugin asks for.

use crate::check::Check;
use pumice_base::prelude::*;
use serde_json::Map;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

pub const FORMAT: u64 = 1;
pub const API_VERSION: &str = "1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PluginAccountAccess")]
pub enum AccountAccess {
    #[default]
    None,
    /// Names and status of the accounts. Never tokens.
    Names,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PluginFsAccess")]
pub enum FsAccess {
    Read,
    /// Includes reading.
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginFsPermission")]
pub struct FsPermission {
    /// `$INSTANCE` (the game folder of any instance), optionally followed by a sub-folder.
    /// `$PLUGIN_DATA` is always available.
    pub path: String,
    pub access: FsAccess,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[schemars(rename = "PluginPermissionSet")]
pub struct Permissions {
    /// Groups of launcher methods, such as `instances:read`.
    pub api: Vec<Scope>,
    /// Addresses, such as `https://api.example.com/*`.
    pub net: Vec<String>,
    pub fs: Vec<FsPermission>,
    pub accounts: AccountAccess,
    pub notifications: bool,
    /// Copy text. Reading the clipboard is not possible.
    pub clipboard: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginCommandDef")]
pub struct CommandDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "PluginPanelLocation")]
pub enum PanelLocation {
    Sidebar,
    Home,
    InstanceTab,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginPanelDef")]
pub struct PanelDef {
    pub id: String,
    pub title: String,
    pub location: PanelLocation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// A catalogue of content, or a list of servers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginSourceDef")]
pub struct SourceDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Content kinds it offers, such as `mod`.
    #[serde(default)]
    pub kinds: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PluginSettingType")]
pub enum SettingType {
    Text,
    Number,
    Switch,
    Select,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginSettingOption")]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

/// One setting of a plugin. The launcher draws the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginSettingDef")]
pub struct SettingDef {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: SettingType,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Choices of a `select`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SettingOption>,
}

impl SettingDef {
    pub fn check(&self, v: &Value) -> std::result::Result<(), String> {
        let ok = match self.kind {
            SettingType::Text => v.as_str().is_some_and(|s| s.len() <= 4000),
            SettingType::Switch => v.is_boolean(),
            SettingType::Select => self.options.iter().any(|o| v.as_str() == Some(&o.value)),
            SettingType::Number => v.as_f64().is_some_and(|n| self.min.is_none_or(|m| n >= m) && self.max.is_none_or(|m| n <= m)),
        };
        if ok { Ok(()) } else { Err(format!("this is not a valid value for \"{}\"", self.title)) }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[schemars(rename = "PluginContributes")]
pub struct Contributes {
    pub commands: Vec<CommandDef>,
    pub panels: Vec<PanelDef>,
    pub content_sources: Vec<SourceDef>,
    pub server_sources: Vec<SourceDef>,
    /// JSON files of the package with crash rules.
    pub crash_rules: Vec<String>,
    /// Theme files of the package.
    pub themes: Vec<String>,
    /// Language tag to a JSON file with texts.
    pub locales: BTreeMap<String, String>,
    pub settings: Vec<SettingDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PluginManifest")]
pub struct Manifest {
    pub pumice_plugin: u64,
    /// Reverse domain, such as `com.example.goals`.
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: String,
    #[serde(default)]
    pub min_launcher: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub homepage: String,
    /// Image of the package, served at `/plugin/<id>/<icon>`.
    #[serde(default)]
    pub icon: String,
    /// Script to run. Plugins that only bring themes, texts or rules have none.
    #[serde(default)]
    pub main: Option<String>,
    /// Minisign public key of the author. Updates must be signed with the same key.
    #[serde(default)]
    pub public_key: Option<String>,
    #[serde(default)]
    pub activation: Vec<String>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub contributes: Contributes,
}

/// Compare versions as semver; anything else sorts first.
pub fn version_cmp(a: &str, b: &str) -> Ordering {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Greater,
        (Err(_), Ok(_)) => Ordering::Less,
        _ => a.cmp(b),
    }
}

fn is_plugin_id(id: &str) -> bool {
    id.len() <= 80
        && id.contains('.')
        && id.split('.').all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !p.starts_with('-')
                && !p.ends_with('-')
        })
        && fsx::safe_join(Path::new("x"), id).is_ok()
}

fn is_name(id: &str) -> bool {
    !id.is_empty() && id.len() <= 60 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

const KEYS: &[&str] = &[
    "pumicePlugin",
    "id",
    "name",
    "version",
    "apiVersion",
    "minLauncher",
    "author",
    "description",
    "license",
    "homepage",
    "icon",
    "main",
    "publicKey",
    "activation",
    "permissions",
    "contributes",
    "$schema",
];

/// Deserialise each element on its own, so that a mistake names its place.
fn each<T: serde::de::DeserializeOwned>(o: &Map<String, Value>, prefix: &str, key: &str, c: &mut Check) -> Vec<T> {
    let path = format!("{prefix}{key}");
    match o.get(key) {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) if a.len() <= 100 => a
            .iter()
            .enumerate()
            .filter_map(|(i, v)| match serde_json::from_value(v.clone()) {
                Ok(t) => Some(t),
                Err(e) => {
                    c.error(format!("{path}[{i}]"), e.to_string());
                    None
                }
            })
            .collect(),
        Some(_) => {
            c.error(path, "expected a list with at most 100 entries");
            vec![]
        }
    }
}

fn object<'a>(o: &'a Map<String, Value>, key: &str, c: &mut Check) -> Option<&'a Map<String, Value>> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => {
            c.error(key, "expected an object");
            None
        }
    }
}

/// Read a manifest from untrusted JSON. `has_file` tells whether the package contains a file.
pub fn validate(v: &Value, has_file: &dyn Fn(&str) -> bool) -> (Option<Manifest>, Check) {
    let mut c = Check::default();
    let Some(o) = v.as_object() else {
        c.error("", "plugin.json must hold a JSON object");
        return (None, c);
    };
    c.unknown_keys(o, "", KEYS);
    match o.get("pumicePlugin").and_then(Value::as_u64) {
        Some(FORMAT) => {}
        Some(n) if n > FORMAT => c.error("pumicePlugin", "this plugin was made for a newer version of Pumice"),
        _ => c.error("pumicePlugin", "expected 1"),
    }
    let id = c.text(o, "id", 80, true);
    if !id.is_empty() && !is_plugin_id(&id) {
        c.error("id", "use a reverse domain in lowercase, such as com.example.goals");
    }
    let name = c.text(o, "name", 60, true);
    let version = c.text(o, "version", 40, true);
    if !version.is_empty() && semver::Version::parse(&version).is_err() {
        c.error("version", "expected a version such as 1.2.0");
    }
    let api_version = c.text(o, "apiVersion", 8, true);
    if !api_version.is_empty() && api_version != API_VERSION {
        c.error("apiVersion", format!("this launcher supports \"{API_VERSION}\""));
    }
    let min_launcher = c.text(o, "minLauncher", 40, false);
    if !min_launcher.is_empty() {
        if semver::Version::parse(&min_launcher).is_err() {
            c.error("minLauncher", "expected a version such as 0.1.0");
        } else if version_cmp(&min_launcher, pumice_base::VERSION).is_gt() {
            c.error("minLauncher", format!("the plugin needs Pumice {min_launcher} or newer"));
        }
    }
    let author = c.text(o, "author", 80, false);
    let description = c.text(o, "description", 500, false);
    let license = c.text(o, "license", 60, false);
    let homepage = c.https(o, "homepage");
    let icon = c.text(o, "icon", 120, false);
    let file = |path: &str, f: &str, c: &mut Check| {
        if fsx::safe_join(Path::new("x"), f).is_err() || !has_file(f) {
            c.error(path, format!("the package has no file \"{f}\""));
        }
    };
    if !icon.is_empty() {
        file("icon", &icon, &mut c);
    }
    let main = Some(c.text(o, "main", 120, false)).filter(|m| !m.is_empty());
    if let Some(m) = &main {
        file("main", m, &mut c);
    }
    let public_key = Some(c.text(o, "publicKey", 200, false)).filter(|k| !k.is_empty());
    if public_key.as_deref().is_some_and(|k| minisign_verify::PublicKey::from_base64(k).is_err()) {
        c.error("publicKey", "this is not a minisign public key");
    }

    let permissions = permissions(o, &mut c);
    let contributes = contributes(o, &file, &mut c);
    let activation: Vec<String> = each(o, "", "activation", &mut c);
    for (i, a) in activation.iter().enumerate() {
        let path = format!("activation[{i}]");
        let known = match a.split_once(':') {
            None => {
                let listens = matches!(a.as_str(), "onInstance" | "onGame" | "onCrash");
                if listens && !permissions.api.contains(&Scope::InstancesRead) {
                    c.error(path.as_str(), "this needs the permission instances:read");
                }
                listens || a == "onStartup"
            }
            Some(("onCommand", x)) => contributes.commands.iter().any(|d| d.id == x),
            Some(("onPanel", x)) => contributes.panels.iter().any(|d| d.id == x),
            Some(("onSource", x)) => contributes.content_sources.iter().chain(&contributes.server_sources).any(|d| d.id == x),
            _ => false,
        };
        if !known {
            c.error(path, format!("\"{a}\" is not an activation event, or names something the plugin does not contribute"));
        }
    }
    let needs_code = !activation.is_empty()
        || !contributes.commands.is_empty()
        || !contributes.panels.is_empty()
        || !contributes.content_sources.is_empty()
        || !contributes.server_sources.is_empty();
    if main.is_none() && needs_code {
        c.error("main", "commands, panels, sources and activation events need a script");
    }

    let m = Manifest {
        pumice_plugin: FORMAT,
        id,
        name,
        version,
        api_version,
        min_launcher,
        author,
        description,
        license,
        homepage,
        icon,
        main,
        public_key,
        activation,
        permissions,
        contributes,
    };
    (c.issues.is_empty().then_some(m), c)
}

fn permissions(o: &Map<String, Value>, c: &mut Check) -> Permissions {
    let Some(p) = object(o, "permissions", c) else { return Permissions::default() };
    let known = ["api", "net", "fs", "accounts", "notifications", "clipboard"];
    // An unknown permission is an error: the author believes to have something they do not.
    for k in p.keys().filter(|k| !known.contains(&k.as_str())) {
        c.error(format!("permissions.{k}"), "there is no such permission");
    }
    let api: Vec<Scope> = each(p, "permissions.", "api", c);
    for (i, s) in api.iter().enumerate() {
        let path = format!("permissions.api[{i}]");
        if s.plugin_forbidden() {
            c.error(path, format!("{} is never available to plugins", s.as_str()));
        } else if *s == Scope::AccountsRead {
            c.error(path, "use \"accounts\": \"names\" instead");
        }
    }
    let net: Vec<String> = each(p, "permissions.", "net", c);
    for (i, n) in net.iter().enumerate() {
        if let Err(why) = NetPattern::parse(n) {
            c.error(format!("permissions.net[{i}]"), why);
        }
    }
    let fs: Vec<FsPermission> = each(p, "permissions.", "fs", c);
    for (i, f) in fs.iter().enumerate() {
        if let Err(why) = split_fs(&f.path) {
            c.error(format!("permissions.fs[{i}].path"), why);
        }
    }
    let accounts = match p.get("accounts") {
        None | Some(Value::Null) => AccountAccess::None,
        Some(v) => serde_json::from_value(v.clone()).unwrap_or_else(|_| {
            c.error("permissions.accounts", "expected \"none\" or \"names\"");
            AccountAccess::None
        }),
    };
    let mut flag = |key: &str| match p.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            c.error(format!("permissions.{key}"), "expected true or false");
            false
        }
    };
    let notifications = flag("notifications");
    let clipboard = flag("clipboard");
    Permissions { api, net, fs, accounts, notifications, clipboard }
}

fn contributes(o: &Map<String, Value>, file: &dyn Fn(&str, &str, &mut Check), c: &mut Check) -> Contributes {
    let Some(p) = object(o, "contributes", c) else { return Contributes::default() };
    const PRE: &str = "contributes.";
    c.unknown_keys(p, PRE, &["commands", "panels", "contentSources", "serverSources", "crashRules", "themes", "locales", "settings"]);
    let out = Contributes {
        commands: each(p, PRE, "commands", c),
        panels: each(p, PRE, "panels", c),
        content_sources: each(p, PRE, "contentSources", c),
        server_sources: each(p, PRE, "serverSources", c),
        crash_rules: each(p, PRE, "crashRules", c),
        themes: each(p, PRE, "themes", c),
        settings: each(p, PRE, "settings", c),
        locales: match object(p, "locales", c) {
            None => BTreeMap::new(),
            Some(m) => m.iter().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect(),
        },
    };
    let sources = out.content_sources.iter().chain(&out.server_sources).map(|s| &s.id).collect::<Vec<_>>();
    for (what, ids) in [
        ("commands", out.commands.iter().map(|x| &x.id).collect::<Vec<_>>()),
        ("panels", out.panels.iter().map(|x| &x.id).collect()),
        ("contentSources", sources),
        ("settings", out.settings.iter().map(|x| &x.key).collect()),
    ] {
        let mut seen = HashSet::new();
        for id in ids {
            if !is_name(id) {
                c.error(format!("{PRE}{what}"), format!("\"{id}\" is not a valid id; use letters, digits, dots and dashes"));
            } else if !seen.insert(id) {
                c.error(format!("{PRE}{what}"), format!("\"{id}\" is used twice"));
            }
        }
    }
    for (what, files) in [("crashRules", &out.crash_rules), ("themes", &out.themes)] {
        for (i, f) in files.iter().enumerate() {
            file(&format!("{PRE}{what}[{i}]"), f, c);
        }
    }
    for (lang, f) in &out.locales {
        file(&format!("{PRE}locales.{lang}"), f, c);
    }
    for s in &out.settings {
        if let Err(why) = s.check(&s.default) {
            c.error(format!("{PRE}settings.{}.default", s.key), why);
        }
    }
    out
}

// ---- permissions ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "PluginRisk")]
pub enum Risk {
    Low,
    Medium,
    High,
}

/// One permission in words.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginPermissionItem")]
pub struct PermissionItem {
    /// Stable id to approve or revoke, such as `api:instances:read`.
    pub id: String,
    pub risk: Risk,
    pub title: Text,
}

fn scope_item(s: Scope) -> (Risk, Text) {
    use Risk::*;
    match s {
        Scope::Basic => (Low, text!("plugin.perm.basic", "See the version of the launcher and running tasks")),
        Scope::InstancesRead => (Low, text!("plugin.perm.instancesRead", "See your instances and how long you play")),
        Scope::InstancesWrite => (High, text!("plugin.perm.instancesWrite", "Create, change and delete instances")),
        Scope::GameLaunch => (Medium, text!("plugin.perm.gameLaunch", "Start and stop the game")),
        Scope::GameLogs => (Medium, text!("plugin.perm.gameLogs", "Read game logs, which include chat, and crash reports")),
        Scope::ContentRead => (Low, text!("plugin.perm.contentRead", "Search mods, packs and shaders")),
        Scope::ContentWrite => (High, text!("plugin.perm.contentWrite", "Install and remove mods. Mods can do anything on this computer")),
        Scope::WorldsRead => (Low, text!("plugin.perm.worldsRead", "See your worlds")),
        Scope::WorldsWrite => (High, text!("plugin.perm.worldsWrite", "Change and delete your worlds")),
        Scope::ServersRead => (Low, text!("plugin.perm.serversRead", "See your server list")),
        Scope::ServersWrite => (Medium, text!("plugin.perm.serversWrite", "Change your server list")),
        Scope::Hosting => (High, text!("plugin.perm.hosting", "Run servers on this computer and open them to the internet")),
        Scope::ScreenshotsRead => (Medium, text!("plugin.perm.screenshotsRead", "See your screenshots")),
        Scope::ScreenshotsWrite => (Medium, text!("plugin.perm.screenshotsWrite", "Change and delete your screenshots")),
        Scope::AccountsRead => (Medium, text!("plugin.perm.accountsRead", "See the names of your accounts")),
        Scope::SettingsRead => (Low, text!("plugin.perm.settingsRead", "Read the launcher settings")),
        Scope::SettingsWrite => (Medium, text!("plugin.perm.settingsWrite", "Change the launcher settings")),
        Scope::Themes => (Low, text!("plugin.perm.themes", "Add and change themes")),
        // Refused by `validate`; listed so that a new scope has to be thought about.
        Scope::AccountsWrite | Scope::PluginsManage | Scope::System => {
            (High, text!("plugin.perm.forbidden", "Something plugins are never allowed to do"))
        }
    }
}

impl Permissions {
    /// Every permission with its explanation, most dangerous first.
    pub fn items(&self) -> Vec<PermissionItem> {
        let mut v: Vec<PermissionItem> = vec![];
        let mut add = |id: String, risk: Risk, title: Text| {
            if !v.iter().any(|x| x.id == id) {
                v.push(PermissionItem { id, risk, title });
            }
        };
        for s in &self.api {
            let (risk, title) = scope_item(*s);
            add(format!("api:{}", s.as_str()), risk, title);
        }
        for n in &self.net {
            let local = NetPattern::parse(n).is_ok_and(|p| p.is_private());
            if local {
                add(
                    format!("net:{n}"),
                    Risk::High,
                    text!("plugin.perm.netLocal", "Talk to a program or device on your own network: {address}", address = n),
                );
            } else {
                add(format!("net:{n}"), Risk::Medium, text!("plugin.perm.net", "Send and receive data at {address}", address = n));
            }
        }
        for f in &self.fs {
            let folder = f.path.trim_start_matches("$INSTANCE").trim_matches('/');
            if f.path.starts_with("$PLUGIN") {
                continue;
            }
            match f.access {
                FsAccess::Read => add(
                    format!("fs:read:{}", f.path),
                    Risk::Medium,
                    if folder.is_empty() {
                        text!("plugin.perm.fsReadAll", "Read every file of your instances")
                    } else {
                        text!("plugin.perm.fsRead", "Read files in the {folder} folder of your instances", folder = folder)
                    },
                ),
                FsAccess::Write => add(
                    format!("fs:write:{}", f.path),
                    Risk::High,
                    if folder.is_empty() {
                        text!("plugin.perm.fsWriteAll", "Change every file of your instances")
                    } else {
                        text!("plugin.perm.fsWrite", "Change files in the {folder} folder of your instances", folder = folder)
                    },
                ),
            }
        }
        if self.accounts == AccountAccess::Names {
            let (risk, title) = scope_item(Scope::AccountsRead);
            add("accounts:names".into(), risk, title);
        }
        if self.notifications {
            add("notifications".into(), Risk::Low, text!("plugin.perm.notifications", "Show notifications"));
        }
        if self.clipboard {
            add("clipboard".into(), Risk::Low, text!("plugin.perm.clipboard", "Copy text to the clipboard"));
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.risk));
        v
    }

    pub fn ids(&self) -> BTreeSet<String> {
        self.items().into_iter().map(|i| i.id).collect()
    }
}

/// `https://host/path*`, where the host may start with `*.`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPattern {
    https: bool,
    host: String,
    wildcard: bool,
    port: u16,
    path: String,
    prefix: bool,
}

impl NetPattern {
    pub fn parse(s: &str) -> std::result::Result<Self, String> {
        let bad = "expected an address such as https://api.example.com/*";
        let wildcard = s.contains("://*.");
        let plain = s.replacen("://*.", "://", 1);
        let (plain, prefix) = match plain.strip_suffix('*') {
            Some(p) => (p.to_string(), true),
            None => (plain, false),
        };
        if plain.contains('*') {
            return Err("* may only stand for a sub-domain or for the end of the path".into());
        }
        let u = url::Url::parse(&plain).map_err(|_| bad)?;
        let host = u.host_str().ok_or(bad)?.to_ascii_lowercase();
        // `https://api.example.com*` would also match `api.example.community`.
        let has_path = plain.splitn(4, '/').count() == 4;
        if !has_path || u.query().is_some() || u.fragment().is_some() || !u.username().is_empty() || u.password().is_some() {
            return Err(bad.into());
        }
        let port = u.port_or_known_default().ok_or(bad)?;
        let p = Self { https: u.scheme() == "https", host, wildcard, port, path: u.path().to_string(), prefix };
        if p.wildcard && (p.ip().is_some() || !p.host.contains('.')) {
            return Err("*. must be followed by a full domain such as example.com".into());
        }
        if !p.https && (u.scheme() != "http" || !p.is_private()) {
            return Err("only https is allowed; http works for addresses of the local network".into());
        }
        Ok(p)
    }

    fn ip(&self) -> Option<IpAddr> {
        self.host.trim_matches(['[', ']']).parse().ok()
    }

    /// The pattern itself names this computer or the local network, so the user saw it.
    pub fn is_private(&self) -> bool {
        self.host == "localhost" || self.ip().is_some_and(is_private_ip)
    }

    pub fn matches(&self, u: &url::Url) -> bool {
        let Some(host) = u.host_str() else { return false };
        let host = host.to_ascii_lowercase();
        let host_ok =
            if self.wildcard { host.strip_suffix(&self.host).is_some_and(|h| h.ends_with('.') && h.len() > 1) } else { host == self.host };
        host_ok
            && (u.scheme() == "https") == self.https
            && matches!(u.scheme(), "http" | "https")
            && u.port_or_known_default() == Some(self.port)
            && if self.prefix { u.path().starts_with(&self.path) } else { u.path() == self.path }
    }
}

/// Addresses that are not on the public internet.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => is_private_v4(a),
        IpAddr::V6(a) => is_private_v6(a),
    }
}

fn is_private_v4(a: Ipv4Addr) -> bool {
    let [x, y, z, _] = a.octets();
    a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_multicast()
        || a.is_documentation()
        || x == 0
        || x >= 240
        || (x == 100 && (64..128).contains(&y))
        || (x == 192 && y == 0 && z == 0)
        || (x == 198 && (y == 18 || y == 19))
}

fn is_private_v6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    let embedded = |hi: u16, lo: u16| is_private_v4(Ipv4Addr::from(((hi as u32) << 16) | lo as u32));
    if s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) {
        // Mapped and the old "compatible" form; the latter includes :: and ::1.
        return s[5] == 0 || embedded(s[6], s[7]);
    }
    match s[0] {
        // NAT64 and 6to4 reach an IPv4 address.
        0x0064 if s[1] == 0xff9b => s[2] != 0 || embedded(s[6], s[7]),
        0x2002 => embedded(s[1], s[2]),
        // Teredo hides the address, documentation has none.
        0x2001 if s[1] == 0 || s[1] == 0xdb8 => true,
        x => (x & 0xfe00) == 0xfc00 || (x & 0xffc0) == 0xfe80 || (x & 0xffc0) == 0xfec0 || (x & 0xff00) == 0xff00,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsRoot {
    PluginData,
    /// Files of the package. Read-only and always available.
    Package,
    Instance,
}

/// Split `$ROOT/sub/folder` and normalise the rest.
pub fn split_fs(path: &str) -> std::result::Result<(FsRoot, String), String> {
    let (root, rest) = path.split_once('/').unwrap_or((path, ""));
    let root = match root {
        "$PLUGIN_DATA" => FsRoot::PluginData,
        "$PLUGIN" => FsRoot::Package,
        "$INSTANCE" => FsRoot::Instance,
        _ => return Err("the path must start with $PLUGIN_DATA, $PLUGIN or $INSTANCE".into()),
    };
    let rest = rest.trim_end_matches('/');
    if rest.is_empty() {
        return Ok((root, String::new()));
    }
    let p = fsx::safe_join(Path::new(""), rest).map_err(|e| e.message)?;
    Ok((root, fsx::rel_str(Path::new(""), &p).unwrap_or_default()))
}

/// What a running plugin may do: the part of its manifest the user approved.
#[derive(Debug, Clone, Default)]
pub struct Grants {
    pub scopes: HashSet<Scope>,
    pub net: Vec<NetPattern>,
    /// Folder inside the game folder ("" for all of it) and access.
    pub instance_fs: Vec<(String, FsAccess)>,
    pub notifications: bool,
    pub clipboard: bool,
}

impl Grants {
    pub fn new(p: &Permissions, approved: &BTreeSet<String>) -> Self {
        let has = |id: String| approved.contains(&id);
        let mut scopes: HashSet<Scope> =
            p.api.iter().copied().filter(|s| !s.plugin_forbidden() && has(format!("api:{}", s.as_str()))).collect();
        scopes.insert(Scope::Basic);
        if p.accounts == AccountAccess::Names && has("accounts:names".into()) {
            scopes.insert(Scope::AccountsRead);
        }
        Self {
            scopes,
            net: p.net.iter().filter(|n| has(format!("net:{n}"))).filter_map(|n| NetPattern::parse(n).ok()).collect(),
            instance_fs: p
                .fs
                .iter()
                .filter(|f| has(format!("fs:{}:{}", if f.access == FsAccess::Write { "write" } else { "read" }, f.path)))
                .filter_map(|f| split_fs(&f.path).ok().map(|(r, s)| (r, s, f.access)))
                .filter(|(r, ..)| *r == FsRoot::Instance)
                .map(|(_, s, a)| (s, a))
                .collect(),
            notifications: p.notifications && has("notifications".into()),
            clipboard: p.clipboard && has("clipboard".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Value {
        json!({ "pumicePlugin": 1, "id": "com.example.a", "name": "A", "version": "1.0.0", "apiVersion": "1", "main": "main.js" })
    }

    fn issues(patch: Value) -> Vec<String> {
        let mut v = base();
        pumice_base::settings::merge_patch(&mut v, &patch);
        validate(&v, &|f| f == "main.js" || f == "rules.json").1.issues.into_iter().map(|i| i.path).collect()
    }

    #[test]
    fn problems_name_their_place() {
        assert_eq!(issues(json!({})), Vec::<String>::new());
        for (patch, path) in [
            (json!({"pumicePlugin": 2}), "pumicePlugin"),
            (json!({"id": "Example"}), "id"),
            (json!({"id": "com.example/../../x"}), "id"),
            (json!({"id": "com..a"}), "id"),
            (json!({"version": "one"}), "version"),
            (json!({"apiVersion": "2"}), "apiVersion"),
            (json!({"minLauncher": "99.0.0"}), "minLauncher"),
            (json!({"main": "../../evil.js"}), "main"),
            (json!({"main": null, "activation": ["onStartup"]}), "main"),
            (json!({"homepage": "javascript:alert(1)"}), "homepage"),
            (json!({"activation": ["onStartup", "onCommand:nope"]}), "activation[1]"),
            (json!({"activation": ["onCrash"]}), "activation[0]"),
            (json!({"permissions": {"api": ["instances:read", "system"]}}), "permissions.api[1]"),
            (json!({"permissions": {"api": ["accounts:write"]}}), "permissions.api[0]"),
            (json!({"permissions": {"api": ["plugins:manage"]}}), "permissions.api[0]"),
            (json!({"permissions": {"api": ["root"]}}), "permissions.api[0]"),
            (json!({"permissions": {"process": true}}), "permissions.process"),
            (json!({"permissions": {"net": ["https://ok.test/*", "http://ok.test/*"]}}), "permissions.net[1]"),
            (json!({"permissions": {"net": ["https://*/*"]}}), "permissions.net[0]"),
            (json!({"permissions": {"net": ["https://*.com/*"]}}), "permissions.net[0]"),
            (json!({"permissions": {"net": ["https://a.test*"]}}), "permissions.net[0]"),
            (json!({"permissions": {"fs": [{"path": "C:/Windows", "access": "read"}]}}), "permissions.fs[0].path"),
            (json!({"permissions": {"fs": [{"path": "$INSTANCE/../..", "access": "read"}]}}), "permissions.fs[0].path"),
            (json!({"contributes": {"commands": [{"id": "a"}]}}), "contributes.commands[0]"),
            (json!({"contributes": {"panels": [{"id": "a", "title": "A", "location": "titlebar"}]}}), "contributes.panels[0]"),
            (json!({"contributes": {"crashRules": ["missing.json"]}}), "contributes.crashRules[0]"),
        ] {
            assert_eq!(issues(patch.clone()), [path], "{patch}");
        }
    }

    #[test]
    fn net_patterns() {
        let m = |p: &str, u: &str| NetPattern::parse(p).unwrap().matches(&url::Url::parse(u).unwrap());
        assert!(m("https://api.example.com/*", "https://api.example.com/v1?q=1"));
        assert!(m("https://*.example.com/*", "https://a.b.example.com/"));
        assert!(m("https://a.test/v1/*", "https://a.test/v1/x"));
        assert!(m("http://127.0.0.1:8080/*", "http://0x7f.1:8080/x"));
        for (p, u) in [
            ("https://api.example.com/*", "http://api.example.com/"),
            ("https://api.example.com/*", "https://api.example.com:8443/"),
            ("https://api.example.com/*", "https://api.example.com.evil.test/"),
            ("https://api.example.com/*", "https://api.example.com@evil.test/"),
            ("https://*.example.com/*", "https://example.com/"),
            ("https://*.example.com/*", "https://evilexample.com/"),
            ("https://a.test/v1/*", "https://a.test/v1/../admin"),
            ("https://a.test/v1/*", "https://a.test/v1/%2e%2e/admin"),
            ("https://a.test/exact", "https://a.test/exact/more"),
        ] {
            assert!(!m(p, u), "{p} matched {u}");
        }
    }

    #[test]
    fn private_addresses() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
            "2001:0:1::",
        ] {
            assert!(is_private_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:1.1.1.1", "64:ff9b::101:101"] {
            assert!(!is_private_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn grants_need_both_the_manifest_and_the_user() {
        let p = Permissions {
            api: vec![Scope::InstancesRead, Scope::ContentWrite],
            net: vec!["https://a.test/*".into()],
            ..Default::default()
        };
        let g = Grants::new(&p, &["api:instances:read", "net:https://b.test/*", "clipboard"].map(String::from).into());
        assert!(g.scopes.contains(&Scope::InstancesRead) && g.scopes.contains(&Scope::Basic));
        assert!(!g.scopes.contains(&Scope::ContentWrite));
        assert!(g.net.is_empty() && !g.clipboard);
    }
}
