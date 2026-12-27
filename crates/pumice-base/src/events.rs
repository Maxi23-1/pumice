//! In-process event bus. The desktop app forwards it to the webview, the CLI prints it as
//! NDJSON, and plugins receive the part their permissions allow.

use crate::tasks::TaskInfo;
use crate::text::Text;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LogLine {
    /// Milliseconds since the epoch, from the moment the line was read.
    pub t: i64,
    pub level: LogLevel,
    /// Logger or thread name when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    pub msg: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GamePhase {
    /// Files, Java and tokens are being prepared.
    Preparing,
    /// The JVM is up, the game window is not usable yet.
    Starting,
    /// The main menu or a world was reached.
    Running,
    Exited,
    Crashed,
}

/// State of one run of the game. A run is identified by `session`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub session: String,
    pub instance: String,
    pub phase: GamePhase,
    pub pid: Option<u32>,
    pub started_at: i64,
    /// When the JVM process was spawned.
    pub spawned_at: Option<i64>,
    /// When the game first became usable.
    pub ready_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub exit_code: Option<i32>,
    /// Account id used for the run.
    pub account: Option<String>,
    /// Quick-play target, when the run was started into a world or a server.
    pub target: Option<QuickPlay>,
    /// Relative path of the crash report, once one is found.
    pub crash_report: Option<String>,
    /// True when the user asked for the process to be stopped.
    #[serde(default)]
    pub killed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum QuickPlay {
    World { folder: String },
    Server { address: String },
    Realm { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    /// A task changed state or progressed. Throttled to 10 updates per second per task.
    Task {
        task: TaskInfo,
    },
    /// Instances were added, removed or edited. Empty list means "reload everything".
    InstancesChanged {
        ids: Vec<String>,
    },
    /// Mods, packs, shaders or data packs of an instance changed.
    ContentChanged {
        instance: String,
    },
    WorldsChanged {
        instance: String,
    },
    ServersChanged {
        instance: Option<String>,
    },
    ScreenshotsChanged,
    AccountsChanged,
    SettingsChanged,
    ThemesChanged,
    PluginsChanged,
    HostingChanged {
        server: String,
    },
    Game {
        state: GameState,
    },
    /// Batched log lines of a running game.
    GameLog {
        session: String,
        instance: String,
        lines: Arc<Vec<LogLine>>,
    },
    /// One-second samples of a running game.
    GameMetrics {
        session: String,
        instance: String,
        cpu: f32,
        rss: u64,
        heap_used: Option<u64>,
        heap_max: Option<u64>,
    },
    Notice {
        level: LogLevel,
        title: Text,
        body: Option<Text>,
        action: Option<NoticeAction>,
    },
    /// Anything that does not deserve its own variant.
    Custom {
        topic: String,
        payload: Value,
    },
}

/// A button on a notification that calls an API method.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NoticeAction {
    pub label: Text,
    pub method: String,
    pub params: Value,
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<Event>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self { tx: broadcast::channel(1024).0 }
    }
}

impl EventBus {
    pub fn emit(&self, event: Event) {
        // No receivers is normal in the CLI.
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }
}
