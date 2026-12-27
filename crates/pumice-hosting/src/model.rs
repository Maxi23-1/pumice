//! What a server is, on disk and in answers.

use pumice_base::content::ContentEntry;
use pumice_base::events::NoticeAction;
use pumice_base::instance::{JavaChoice, LoaderKind};
use pumice_base::prelude::*;
use pumice_content::modfile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Software {
    Paper,
    Purpur,
    Folia,
    Spigot,
    Fabric,
    Quilt,
    Neoforge,
    Forge,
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
    Nothing,
}

impl Software {
    /// In the order they are offered.
    pub const ALL: [Self; 9] =
        [Self::Paper, Self::Purpur, Self::Fabric, Self::Neoforge, Self::Forge, Self::Quilt, Self::Vanilla, Self::Folia, Self::Spigot];

    pub fn name(self) -> &'static str {
        match self {
            Self::Paper => "Paper",
            Self::Purpur => "Purpur",
            Self::Folia => "Folia",
            Self::Spigot => "Spigot",
            Self::Fabric => "Fabric",
            Self::Quilt => "Quilt",
            Self::Neoforge => "NeoForge",
            Self::Forge => "Forge",
            Self::Vanilla => "Minecraft",
        }
    }

    pub fn extends(self) -> Extends {
        match self {
            Self::Paper | Self::Purpur | Self::Folia | Self::Spigot => Extends::Plugins,
            Self::Fabric | Self::Quilt | Self::Neoforge | Self::Forge => Extends::Mods,
            Self::Vanilla => Extends::Nothing,
        }
    }

    pub fn loader(self) -> Option<LoaderKind> {
        Some(match self {
            Self::Fabric => LoaderKind::Fabric,
            Self::Quilt => LoaderKind::Quilt,
            Self::Neoforge => LoaderKind::Neoforge,
            Self::Forge => LoaderKind::Forge,
            _ => return None,
        })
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
    pub fn content_loaders(self, mc: &str) -> Vec<String> {
        let v: &[&str] = match self {
            Self::Purpur => &["purpur", "paper", "spigot", "bukkit"],
            Self::Paper => &["paper", "spigot", "bukkit"],
            Self::Spigot => &["spigot", "bukkit"],
            // Plugins that were not made for its threads break the server, so nothing else is offered.
            Self::Folia => &["folia"],
            Self::Fabric => &["fabric"],
            Self::Quilt => &["quilt", "fabric"],
            Self::Forge => &["forge"],
            Self::Neoforge if mc == "1.20.1" => &["neoforge", "forge"],
            Self::Neoforge => &["neoforge"],
            Self::Vanilla => &[],
        };
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Whether a jar whose metadata is for `loader` (as `modfile` names it) runs here.
    pub fn reads(self, loader: &str) -> bool {
        match self.extends() {
            Extends::Plugins => match loader {
                "bukkit" => true,
                "paper" => self != Self::Spigot,
                _ => false,
            },
            Extends::Mods => self.loader().is_some_and(|l| modfile::accepts(l.as_str()).contains(&loader)),
            Extends::Nothing => false,
        }
    }

    pub fn content_folder(self) -> Option<&'static str> {
        match self.extends() {
            Extends::Plugins => Some("plugins"),
            Extends::Mods => Some("mods"),
            Extends::Nothing => None,
        }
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
