//! What a server is, on disk and in answers.

use pumice_base::content::{ContentEntry, ContentKind};
use pumice_base::events::NoticeAction;
use pumice_base::instance::{JavaChoice, LoaderKind};
use pumice_base::prelude::*;
use pumice_content::modfile;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Software {
    Paper,
    Purpur,
    Leaf,
    Pufferfish,
    Divinemc,
    Leaves,
    Folia,
    Canvas,
    Spigot,
    SpongeVanilla,
    Fabric,
    Quilt,
    Neoforge,
    Forge,
    ArclightNeoforge,
    ArclightForge,
    ArclightFabric,
    Mohist,
    Youer,
    SpongeNeo,
    SpongeForge,
    Vanilla,
}

/// What a server can be extended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Extends {
    /// Players need nothing special.
    Plugins,
    /// Players usually need the same mods.
    Mods,
    /// Hybrids: mods and plugins side by side.
    Both,
    Nothing,
}

impl Extends {
    pub fn plugins(self) -> bool {
        matches!(self, Self::Plugins | Self::Both)
    }
    pub fn mods(self) -> bool {
        matches!(self, Self::Mods | Self::Both)
    }
}

/// The two families of plugins. A plugin of one does nothing on the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginApi {
    Bukkit,
    Sponge,
}

impl Software {
    /// In the order they are offered inside their group.
    pub const ALL: [Self; 22] = [
        Self::Paper,
        Self::Purpur,
        Self::Leaf,
        Self::Pufferfish,
        Self::Divinemc,
        Self::Leaves,
        Self::Folia,
        Self::Canvas,
        Self::Spigot,
        Self::SpongeVanilla,
        Self::Fabric,
        Self::Neoforge,
        Self::Forge,
        Self::Quilt,
        Self::ArclightNeoforge,
        Self::ArclightForge,
        Self::ArclightFabric,
        Self::Mohist,
        Self::Youer,
        Self::SpongeNeo,
        Self::SpongeForge,
        Self::Vanilla,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Paper => "Paper",
            Self::Purpur => "Purpur",
            Self::Leaf => "Leaf",
            Self::Pufferfish => "Pufferfish",
            Self::Divinemc => "DivineMC",
            Self::Leaves => "Leaves",
            Self::Folia => "Folia",
            Self::Canvas => "Canvas",
            Self::Spigot => "Spigot",
            Self::SpongeVanilla => "SpongeVanilla",
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::Neoforge => "NeoForge",
            Self::Forge => "Forge",
            Self::ArclightNeoforge => "Arclight NeoForge",
            Self::ArclightForge => "Arclight Forge",
            Self::ArclightFabric => "Arclight Fabric",
            Self::Mohist => "Mohist",
            Self::Youer => "Youer",
            Self::SpongeNeo => "SpongeNeo",
            Self::SpongeForge => "SpongeForge",
            Self::Vanilla => "Minecraft",
        }
    }

    pub fn extends(self) -> Extends {
        match (self.loader().is_some(), self.plugin_api().is_some()) {
            (true, true) => Extends::Both,
            (true, false) => Extends::Mods,
            (false, true) => Extends::Plugins,
            (false, false) => Extends::Nothing,
        }
    }

    /// Whose mods it runs.
    pub fn loader(self) -> Option<LoaderKind> {
        Some(match self {
            Self::Fabric | Self::ArclightFabric => LoaderKind::Fabric,
            Self::Quilt => LoaderKind::Quilt,
            Self::Neoforge | Self::ArclightNeoforge | Self::Youer | Self::SpongeNeo => LoaderKind::Neoforge,
            Self::Forge | Self::ArclightForge | Self::Mohist | Self::SpongeForge => LoaderKind::Forge,
            _ => return None,
        })
    }

    pub fn plugin_api(self) -> Option<PluginApi> {
        match self {
            Self::SpongeVanilla | Self::SpongeNeo | Self::SpongeForge => Some(PluginApi::Sponge),
            Self::Vanilla | Self::Fabric | Self::Quilt | Self::Neoforge | Self::Forge => None,
            _ => Some(PluginApi::Bukkit),
        }
    }

    /// Plugins that ask for Paper's additions work, not only those written for Spigot.
    pub fn is_paper(self) -> bool {
        self.plugin_api() == Some(PluginApi::Bukkit)
            && !matches!(self, Self::Spigot | Self::ArclightNeoforge | Self::ArclightForge | Self::ArclightFabric | Self::Mohist)
    }

    /// The world is split over threads, which breaks plugins that were not made for it.
    pub fn is_regionized(self) -> bool {
        matches!(self, Self::Folia | Self::Canvas)
    }

    pub fn of_loader(kind: Option<LoaderKind>) -> Result<Self> {
        Ok(match kind {
            None => Self::Vanilla,
            Some(LoaderKind::Fabric) => Self::Fabric,
            Some(LoaderKind::Quilt) => Self::Quilt,
            Some(LoaderKind::Neoforge) => Self::Neoforge,
            Some(LoaderKind::Forge) => Self::Forge,
            Some(LoaderKind::Optifine) => Self::Vanilla,
        })
    }

    /// Tags under which catalogues list what runs here, best first.
    pub fn content_loaders(self, mc: &str, kind: ContentKind) -> Vec<String> {
        let v: &[&str] = if kind == ContentKind::Plugin {
            match self.plugin_api() {
                Some(PluginApi::Sponge) => &["sponge"],
                // Nothing but what was made for it is offered.
                Some(_) if self.is_regionized() => &["folia"],
                Some(_) if matches!(self, Self::Purpur | Self::Divinemc | Self::Youer) => &["purpur", "paper", "spigot", "bukkit"],
                Some(_) if self.is_paper() => &["paper", "spigot", "bukkit"],
                Some(_) => &["spigot", "bukkit"],
                None => &[],
            }
        } else {
            match self.loader() {
                Some(LoaderKind::Fabric) => &["fabric"],
                Some(LoaderKind::Quilt) => &["quilt", "fabric"],
                Some(LoaderKind::Forge) => &["forge"],
                Some(LoaderKind::Neoforge) if mc == "1.20.1" => &["neoforge", "forge"],
                Some(LoaderKind::Neoforge) => &["neoforge"],
                _ => &[],
            }
        };
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Whether a jar whose metadata is for `loader` runs here, and as what. The names are those of
    /// `modfile`, and `sponge`.
    pub fn reads(self, loader: &str) -> Option<ContentKind> {
        let plugin = match self.plugin_api() {
            Some(PluginApi::Bukkit) => loader == "bukkit" || (loader == "paper" && self.is_paper()),
            Some(PluginApi::Sponge) => loader == "sponge",
            None => false,
        };
        if plugin {
            return Some(ContentKind::Plugin);
        }
        self.loader().is_some_and(|l| modfile::accepts(l.as_str()).contains(&loader)).then_some(ContentKind::Mod)
    }

    /// What it takes, the main kind first.
    pub fn content_kinds(self) -> &'static [ContentKind] {
        match self.extends() {
            Extends::Plugins => &[ContentKind::Plugin],
            Extends::Mods => &[ContentKind::Mod],
            Extends::Both => &[ContentKind::Mod, ContentKind::Plugin],
            Extends::Nothing => &[],
        }
    }

    /// Where files of a kind go. Sponge reads its plugins from the folder of the mods.
    pub fn content_folder(self, kind: ContentKind) -> &'static str {
        if kind == ContentKind::Plugin && self.plugin_api() == Some(PluginApi::Bukkit) { "plugins" } else { "mods" }
    }

    pub fn content_folders(self) -> Vec<&'static str> {
        let mut v: Vec<_> = self.content_kinds().iter().map(|k| self.content_folder(*k)).collect();
        v.dedup();
        v
    }
}

/// Which Java options are added to the memory size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JvmPreset {
    /// The options recommended by the makers of the server software, or Aikar's.
    #[default]
    Auto,
    /// Only what is written in `jvmArgs`.
    None,
}

/// When backups are made without asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct BackupPolicy {
    /// Every so many hours while the server runs and somebody played. 0 never.
    pub every_hours: u32,
    /// Also when the server stops after somebody played.
    pub on_stop: bool,
    /// Automatic backups kept. Named ones are never removed. 0 keeps all.
    pub keep: u32,
}

impl Default for BackupPolicy {
    fn default() -> Self {
        Self { every_hours: 6, on_stop: false, keep: 8 }
    }
}

/// `server.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    /// Folder name. Never changes.
    pub id: String,
    pub name: String,
    pub software: Software,
    pub mc_version: String,
    /// Build of the software or version of the loader.
    #[serde(default)]
    pub build: Option<String>,
    /// The build was marked as a test version by its makers.
    #[serde(default)]
    pub experimental: bool,
    /// Java version the software asks for.
    #[serde(default)]
    pub java_major: u32,
    #[serde(default)]
    pub java: JavaChoice,
    pub memory_mb: u32,
    #[serde(default)]
    pub jvm_preset: JvmPreset,
    /// Extra Java options.
    #[serde(default)]
    pub jvm_args: Vec<String>,
    /// Options recommended by the makers for this version.
    #[serde(default)]
    pub recommended_flags: Vec<String>,
    /// What follows the Java options: `-jar server.jar nogui`. Empty until installed.
    #[serde(default)]
    pub launch_args: Vec<String>,
    pub port: u16,
    /// Start again after a crash, unless it keeps crashing.
    #[serde(default)]
    pub auto_restart: bool,
    /// Let the server go on when the launcher closes.
    #[serde(default)]
    pub keep_running: bool,
    #[serde(default)]
    pub backups: BackupPolicy,
    /// Plugins or mods, with where each file came from.
    #[serde(default)]
    pub content: Vec<ContentEntry>,
    /// Same forms as the icon of an instance.
    #[serde(default)]
    pub icon: Option<String>,
    /// Markdown.
    #[serde(default)]
    pub notes: String,
    pub created_at: i64,
    #[serde(default)]
    pub last_started: Option<i64>,
    /// Instance it was made to match.
    #[serde(default)]
    pub from_instance: Option<String>,
    /// How long recent starts took, oldest first.
    #[serde(default)]
    pub startups: Vec<Startup>,
    /// Why mods are switched off that Pumice took out itself, by path.
    #[serde(default)]
    pub taken_out: BTreeMap<String, TakenOut>,
    /// Mods came from an instance and the server never started yet: when one keeps it from starting,
    /// Pumice may take it out and try again.
    #[serde(default)]
    pub proving: bool,
}

/// A mod that Pumice switched off. The file stays next to the others.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TakenOut {
    pub at: i64,
    pub reason: Text,
    /// Found out by a failed start, not before.
    #[serde(default)]
    pub by_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Startup {
    pub at: i64,
    /// Milliseconds from starting Java to accepting players.
    pub ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServerPhase {
    /// Files are still being installed, or that failed.
    NotInstalled,
    #[default]
    Stopped,
    Starting,
    Running,
    Stopping,
    /// Ended by itself. `failure` says why.
    Crashed,
}

impl ServerPhase {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping)
    }
}

/// Why a server did not start or stopped by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    Eula,
    PortInUse,
    WrongJava,
    MissingDependency,
    /// A mod that only works in the game itself.
    ClientOnlyMod,
    IncompatibleContent,
    OutOfMemory,
    /// Java could not reserve the memory it was told to use.
    MemoryUnavailable,
    WorldTooNew,
    WorldInUse,
    WorldDamaged,
    DamagedFiles,
    /// The server stopped answering and ended itself.
    Hung,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: FailureCode,
    pub reason: Text,
    /// What to do about it.
    pub advice: Option<Text>,
    /// One click that solves it.
    pub fix: Option<NoticeAction>,
    /// The line of the log that gave it away.
    pub line: Option<String>,
    /// Relative path of the crash report.
    pub report: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlinePlayer {
    pub name: String,
    pub uuid: Option<String>,
    pub since: i64,
}

/// How well the server keeps up. 20 ticks per second is full speed.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct TickRate {
    pub tps: Option<f32>,
    /// Milliseconds of work per tick; more than 50 means lag.
    pub mspt: Option<f32>,
    pub at: i64,
}

/// What a server is doing now.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    pub server: String,
    pub phase: ServerPhase,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub ready_at: Option<i64>,
    /// Milliseconds the last start took.
    pub startup_ms: Option<u32>,
    pub uptime_ms: Option<i64>,
    pub players: Vec<OnlinePlayer>,
    pub max_players: Option<u32>,
    pub ticks: Option<TickRate>,
    /// Percent of one processor core.
    pub cpu: Option<f32>,
    /// Bytes of memory in use by the process.
    pub memory: Option<u64>,
    /// Address for players in the same network.
    pub lan_address: Option<String>,
    /// Address for everyone, while a tunnel is open.
    pub public_address: Option<String>,
    pub failure: Option<Failure>,
    /// When it will be started again after a crash.
    pub restart_at: Option<i64>,
    /// Found running from an earlier session of the launcher.
    pub reattached: bool,
}

/// A server with its state, for lists.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ServerView {
    #[serde(flatten)]
    pub server: Server,
    pub status: HostStatus,
}

/// Memory and options of the next start, with the reasons.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JvmPlan {
    pub memory_mb: u32,
    pub args: Vec<String>,
    pub why: Text,
    pub warnings: Vec<Text>,
}
