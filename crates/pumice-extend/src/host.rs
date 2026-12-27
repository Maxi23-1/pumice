//! What a running plugin can reach. Each [`Host`] belongs to one plugin: it knows who is asking and
//! what the user granted, and checks both on every single request. The plugin never says who it is.

use crate::Dispatcher;
use crate::manifest::{FsAccess, FsRoot, Grants, NetPattern, SettingDef, split_fs};
use base64::Engine as _;
use parking_lot::{Mutex, RwLock};
use pumice_base::events::{GamePhase, LogLevel, LogLine, NoticeAction};
use pumice_base::net::is_private_ip;
use pumice_base::prelude::*;
use pumice_base::reqwest::{self, Method, header};
use serde_json::Map;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const LOG_LINES: usize = 500;
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_ANSWER: usize = 16 * 1024 * 1024;
const MAX_STORAGE: usize = 4 * 1024 * 1024;
const MAX_DATA: u64 = 64 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
/// Requests per second, and how many can be saved up.
const RATE: f64 = 100.0;
const BURST: f64 = 400.0;

/// Events a plugin can listen to, with the permission each one needs.
const EVENTS: &[(&str, Scope)] = &[
    ("task", Scope::Basic),
    ("themes", Scope::Basic),
    // The settings of the plugin itself.
    ("settings", Scope::Basic),
    ("instances", Scope::InstancesRead),
    ("content", Scope::InstancesRead),
    ("game", Scope::InstancesRead),
    ("crash", Scope::InstancesRead),
    ("gameLog", Scope::GameLogs),
    ("gameMetrics", Scope::GameLogs),
    ("worlds", Scope::WorldsRead),
    ("servers", Scope::ServersRead),
    ("screenshots", Scope::ScreenshotsRead),
    ("accounts", Scope::AccountsRead),
    ("launcherSettings", Scope::SettingsRead),
    ("hosting", Scope::Hosting),
];

/// Plugin names and payloads for a launcher event. Events that are missing here, such as
/// notifications and custom topics, may carry anything and are not forwarded.
pub fn translate(e: &Event) -> Vec<(&'static str, Value)> {
    match e {
        Event::Task { task } => vec![("task", json!(task))],
        Event::ThemesChanged => vec![("themes", Value::Null)],
        Event::InstancesChanged { ids } => vec![("instances", json!({ "ids": ids }))],
        Event::ContentChanged { instance } => vec![("content", json!({ "instance": instance }))],
        Event::Game { state } => {
            let mut v = json!(state);
            // Account ids belong to another permission.
            v["account"] = Value::Null;
            let mut out = vec![("game", v.clone())];
            if state.phase == GamePhase::Crashed {
                out.push(("crash", v));
            }
            out
        }
        Event::GameLog { session, instance, lines } => {
            vec![("gameLog", json!({ "session": session, "instance": instance, "lines": lines }))]
        }
        Event::GameMetrics { .. } => {
            let mut v = json!(e);
            if let Some(o) = v.as_object_mut() {
                o.remove("type");
            }
            vec![("gameMetrics", v)]
        }
        Event::WorldsChanged { instance } => vec![("worlds", json!({ "instance": instance }))],
        Event::ServersChanged { instance } => vec![("servers", json!({ "instance": instance }))],
        Event::ScreenshotsChanged => vec![("screenshots", Value::Null)],
        Event::AccountsChanged => vec![("accounts", Value::Null)],
        Event::SettingsChanged => vec![("launcherSettings", Value::Null)],
        Event::HostingChanged { server } => vec![("hosting", json!({ "server": server }))],
        Event::PluginsChanged | Event::Notice { .. } | Event::Custom { .. } => vec![],
    }
}

/// The log outlives the runtime, so that a crash can still be read about.
#[derive(Default)]
pub struct PluginLog(Mutex<VecDeque<LogLine>>);

impl PluginLog {
    pub fn add(&self, level: LogLevel, msg: impl Into<String>) {
        let msg: String = msg.into().chars().take(4000).collect();
        let mut q = self.0.lock();
        if q.len() >= LOG_LINES {
            q.pop_front();
        }
        q.push_back(LogLine { t: now_ms(), level, src: None, msg });
    }

    pub fn lines(&self) -> Vec<LogLine> {
        self.0.lock().iter().cloned().collect()
    }
}

pub struct Host {
    pub id: String,
    pub name: String,
    ctx: Ctx,
    grants: RwLock<Grants>,
    package: PathBuf,
    data: PathBuf,
    log: Arc<PluginLog>,
    closed: AtomicBool,
    in_flight: AtomicUsize,
    listening: RwLock<HashSet<&'static str>>,
    bucket: Mutex<(f64, Instant)>,
    storage: Arc<Mutex<Option<Map<String, Value>>>>,
    /// Last snapshot asked for, per instance.
    snapshots: Mutex<HashMap<String, Instant>>,
}

pub struct InFlight(Arc<Host>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Deserialize)]
struct FsArgs {
    path: String,
    instance: Option<String>,
    data: Option<String>,
    #[serde(default)]
    base64: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchArgs {
    url: String,
    method: Option<String>,
    #[serde(default)]
    headers: HashMap<String, String>,
    body: Option<String>,
    /// The request body is base64.
    #[serde(default)]
    body_base64: bool,
    /// Return the answer as base64.
    #[serde(default)]
    base64: bool,
    timeout_ms: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    name: String,
    is_dir: bool,
    size: u64,
    modified: Option<i64>,
}

fn file_info(name: String, m: &std::fs::Metadata) -> FileInfo {
    let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
    FileInfo { name, is_dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, modified }
}

impl Host {
    pub fn new(ctx: Ctx, id: String, name: String, grants: Grants, package: PathBuf, data: PathBuf, log: Arc<PluginLog>) -> Arc<Self> {
        Arc::new(Self {
            id,
            name,
            ctx,
            grants: RwLock::new(grants),
            package,
            data,
            log,
            closed: AtomicBool::new(false),
            in_flight: AtomicUsize::new(0),
            listening: RwLock::default(),
            bucket: Mutex::new((BURST, Instant::now())),
            storage: Arc::default(),
            snapshots: Mutex::default(),
        })
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    pub fn log(&self, level: LogLevel, msg: impl Into<String>) {
        self.log.add(level, msg);
    }

    pub fn listens(&self, event: &str) -> bool {
        self.listening.read().contains(event) && self.allows_event(event)
    }

    pub fn has_listeners(&self) -> bool {
        self.listening.read().iter().any(|e| *e != "settings")
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    pub fn enter(self: &Arc<Self>) -> InFlight {
        self.in_flight.fetch_add(1, Ordering::AcqRel);
        InFlight(self.clone())
    }

    fn allows_event(&self, event: &str) -> bool {
        EVENTS.iter().any(|(n, s)| *n == event && self.grants.read().scopes.contains(s))
    }

    pub fn subscribe(&self, event: &str) -> Result<()> {
        let (name, scope) = EVENTS.iter().find(|(n, _)| *n == event).with_ctx(|| format!("There is no event called \"{event}\""))?;
        self.need(*scope, &format!("listen to \"{event}\""))?;
        self.listening.write().insert(name);
        Ok(())
    }

    pub fn refresh(&self, panel: &str) {
        self.ctx.events.emit(Event::Custom { topic: "plugin.panel".into(), payload: json!({ "plugin": self.id, "panel": panel }) });
    }

    /// A refusal, also written to the plugin's log so the user can see what was attempted.
    fn refuse(&self, what: impl Into<String>) -> Error {
        let what = what.into();
        self.log.add(LogLevel::Warn, format!("Refused: {what}"));
        Error::denied(what)
    }

    fn need(&self, scope: Scope, what: &str) -> Result<()> {
        if !scope.plugin_forbidden() && self.grants.read().scopes.contains(&scope) {
            return Ok(());
        }
        Err(self.refuse(format!("The plugin needs the permission \"{}\" to {what}", scope.as_str())))
    }

    fn throttle(&self) -> Result<()> {
        let mut b = self.bucket.lock();
        let now = Instant::now();
        b.0 = (b.0 + now.duration_since(b.1).as_secs_f64() * RATE).min(BURST);
        b.1 = now;
        if b.0 < 1.0 {
            return Err(Error::conflict(format!("The plugin made more than {RATE} requests per second")));
        }
        b.0 -= 1.0;
        Ok(())
    }

    /// Single entry point of asynchronous requests. Returns JSON text.
    pub async fn request(self: &Arc<Self>, op: &str, args: String) -> Result<String> {
        if self.closed.load(Ordering::Acquire) {
            return Err(Error::cancelled());
        }
        self.throttle()?;
        fn args_of<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
            serde_json::from_str(s).map_err(|e| Error::invalid(format!("Invalid arguments: {e}")))
        }
        let out = match op {
            "call" => {
                #[derive(Deserialize)]
                struct A {
                    method: String,
                    params: Value,
                }
                let a: A = args_of(&args)?;
                return self.call(&a.method, a.params).await;
            }
            "fetch" => self.fetch(args_of(&args)?).await?,
            "fs.read" | "fs.write" | "fs.list" | "fs.stat" | "fs.remove" => {
                let a: FsArgs = args_of(&args)?;
                let this = self.clone();
                let op = op.to_string();
                if matches!(op.as_str(), "fs.write" | "fs.remove") {
                    self.snapshot(&a).await?;
                }
                fsx::blocking(move || this.files(&op, a)).await?
            }
            "storage.get" | "storage.set" | "storage.keys" => {
                #[derive(Deserialize)]
                struct A {
                    #[serde(default)]
                    key: String,
                    #[serde(default)]
                    value: Value,
                }
                let a: A = args_of(&args)?;
                let (store, file, op) = (self.storage.clone(), self.data.join("storage.json"), op.to_string());
                fsx::blocking(move || storage(&store, &file, &op, a.key, a.value)).await?
            }
            "notify" => {
                #[derive(Deserialize)]
                struct A {
                    title: String,
                    #[serde(default)]
                    body: String,
                    /// Command of this plugin to run from the notification.
                    command: Option<String>,
                    #[serde(default)]
                    label: String,
                }
                let a: A = args_of(&args)?;
                if !self.grants.read().notifications {
                    return Err(self.refuse("The plugin needs the permission \"notifications\""));
                }
                let short = |s: String, n: usize| s.chars().take(n).collect::<String>();
                self.ctx.events.emit(Event::Notice {
                    level: LogLevel::Info,
                    // The name is always there, so a plugin cannot pose as the launcher.
                    title: text!("plugin.notice.title", "{plugin}: {title}", plugin = self.name, title = short(a.title, 120)),
                    body: (!a.body.is_empty()).then(|| Text::raw(short(a.body, 400))),
                    // Buttons call methods with the rights of the user, so they can only lead back
                    // to a command of the same plugin.
                    action: a.command.map(|c| NoticeAction {
                        label: if a.label.is_empty() { text!("plugin.notice.open", "Open") } else { Text::raw(short(a.label, 40)) },
                        method: "plugins.runCommand".into(),
                        params: json!({ "id": self.id, "command": c }),
                    }),
                });
                Value::Null
            }
            "clipboard" => {
                #[derive(Deserialize)]
                struct A {
                    text: String,
                }
                let a: A = args_of(&args)?;
                if !self.grants.read().clipboard {
                    return Err(self.refuse("The plugin needs the permission \"clipboard\""));
                }
                if a.text.len() > 256 * 1024 {
                    return Err(Error::invalid("The text is too long for the clipboard"));
                }
                self.ctx
                    .events
                    .emit(Event::Custom { topic: "plugin.clipboard".into(), payload: json!({ "plugin": self.id, "text": a.text }) });
                Value::Null
            }
            _ => return Err(Error::not_found(format!("There is no operation called \"{op}\""))),
        };
        Ok(out.to_string())
    }

    // ---- launcher methods ---------------------------------------------------------------------

    async fn call(&self, method: &str, params: Value) -> Result<String> {
        let api = self.ctx.ext::<Dispatcher>().get()?;
        let scope = api.get(method).map(|m| m.scope).with_ctx(|| format!("There is no method called \"{method}\""))?;
        self.need(scope, &format!("call {method}"))?;
        if let Err(why) = guard_params(method, &params, &self.grants.read().net) {
            return Err(self.refuse(format!("{method}: {why}")));
        }
        let out = api.call_raw(&self.ctx, method, params).await?;
        if out.len() > MAX_ANSWER {
            return Err(Error::external(format!("The answer of {method} is too large for a plugin")));
        }
        Ok(out)
    }

    // ---- network ------------------------------------------------------------------------------

    fn allowed_url(&self, u: &url::Url) -> Result<()> {
        let ok = u.username().is_empty() && u.password().is_none() && self.grants.read().net.iter().any(|p: &NetPattern| p.matches(u));
        if ok {
            return Ok(());
        }
        // Only the origin: a query may hold something private.
        Err(self.refuse(format!("The plugin has no permission to reach {}", u.origin().ascii_serialization())))
    }

    async fn fetch(&self, a: FetchArgs) -> Result<Value> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let mut url = url::Url::parse(&a.url)?;
        let mut method = match a.method.as_deref().map(str::to_ascii_uppercase).as_deref() {
            None | Some("GET") => Method::GET,
            Some("POST") => Method::POST,
            Some("PUT") => Method::PUT,
            Some("PATCH") => Method::PATCH,
            Some("DELETE") => Method::DELETE,
            Some("HEAD") => Method::HEAD,
            Some(m) => return Err(Error::invalid(format!("The method {m} is not supported"))),
        };
        let mut body = match a.body {
            Some(b) if a.body_base64 => Some(b64.decode(b).map_err(|_| Error::invalid("The body is not valid base64"))?),
            Some(b) => Some(b.into_bytes()),
            None => None,
        };
        if body.as_ref().is_some_and(|b| b.len() > MAX_BODY) {
            return Err(Error::invalid("The body is too large"));
        }
        let mut headers = header::HeaderMap::new();
        for (k, v) in &a.headers {
            let name = header::HeaderName::from_bytes(k.as_bytes()).map_err(|_| Error::invalid(format!("Invalid header {k}")))?;
            let blocked = matches!(
                name.as_str(),
                "host" | "content-length" | "connection" | "transfer-encoding" | "upgrade" | "te" | "trailer" | "expect"
            ) || name.as_str().starts_with("proxy-");
            if blocked {
                return Err(Error::invalid(format!("The header {k} cannot be set")));
            }
            headers
                .insert(name, header::HeaderValue::from_str(v).map_err(|_| Error::invalid(format!("Invalid value for the header {k}")))?);
        }
        let timeout = Duration::from_millis(a.timeout_ms.unwrap_or(20_000).clamp(100, 60_000));
        let work = async {
            for _ in 0..=MAX_REDIRECTS {
                self.allowed_url(&url)?;
                let mut req = client()?.request(method.clone(), url.clone()).headers(headers.clone());
                if let Some(b) = &body {
                    req = req.body(b.clone());
                }
                let mut r = req.send().await?;
                let to = r.headers().get(header::LOCATION).and_then(|l| l.to_str().ok()).map(str::to_owned);
                if let (301 | 302 | 303 | 307 | 308, Some(to)) = (r.status().as_u16(), to) {
                    let next = url.join(&to)?;
                    if next.origin() != url.origin() {
                        for h in [header::AUTHORIZATION, header::COOKIE] {
                            headers.remove(h);
                        }
                    }
                    if r.status().as_u16() == 303 || (matches!(r.status().as_u16(), 301 | 302) && method == Method::POST) {
                        method = Method::GET;
                        body = None;
                        headers.remove(header::CONTENT_TYPE);
                    }
                    url = next;
                    continue;
                }
                let mut data = vec![];
                while let Some(c) = r.chunk().await? {
                    if data.len() + c.len() > MAX_BODY {
                        return Err(Error::external("The answer is too large for a plugin"));
                    }
                    data.extend_from_slice(&c);
                }
                let head: Map<String, Value> = r
                    .headers()
                    .iter()
                    .filter(|(k, _)| **k != header::SET_COOKIE)
                    .filter_map(|(k, v)| Some((k.as_str().to_string(), json!(v.to_str().ok()?))))
                    .collect();
                let text = if a.base64 { b64.encode(&data) } else { String::from_utf8_lossy(&data).into_owned() };
                return Ok(json!({ "status": r.status().as_u16(), "url": url.as_str(), "headers": head, "body": text }));
            }
            Err(Error::external("The server redirected too many times"))
        };
        tokio::time::timeout(timeout, work).await.map_err(|_| Error::network("The server took too long to answer"))?
    }

    // ---- files --------------------------------------------------------------------------------

    /// Turn `$ROOT/...` into a real path after checking the grant. Symbolic links must not lead out
    /// of the granted folder.
    fn resolve(&self, a: &FsArgs, access: FsAccess) -> Result<PathBuf> {
        let (root, rel) = split_fs(&a.path).map_err(|e| self.refuse(format!("{}: {e}", a.path)))?;
        let (base, granted) = match root {
            FsRoot::PluginData => {
                let dir = self.data.join("files");
                std::fs::create_dir_all(&dir)?;
                (dir, String::new())
            }
            FsRoot::Package if access == FsAccess::Read => (self.package.clone(), String::new()),
            FsRoot::Package => return Err(self.refuse("Plugins cannot change their own package")),
            FsRoot::Instance => {
                let inside =
                    |folder: &str| folder.is_empty() || rel == folder || rel.strip_prefix(folder).is_some_and(|r| r.starts_with('/'));
                let grant = self.grants.read().instance_fs.iter().find(|(f, g)| *g >= access && inside(f)).map(|(f, _)| f.clone());
                let Some(grant) = grant else {
                    let verb = if access == FsAccess::Write { "change" } else { "read" };
                    return Err(self.refuse(format!("The plugin has no permission to {verb} {}", a.path)));
                };
                let id = a.instance.as_deref().ok_or_else(|| Error::invalid("Say which instance: { instance: \"<id>\" }"))?;
                (self.ctx.paths.game_dir(&self.ctx.instances.get(id)?.id), grant)
            }
        };
        let target = if rel.is_empty() { base.clone() } else { base.join(&rel) };
        let fence = if granted.is_empty() { base } else { base.join(granted) };
        if !real(&target)?.starts_with(real(&fence)?) {
            return Err(self.refuse(format!("{} leads outside the folder the plugin may use", a.path)));
        }
        Ok(target)
    }

    fn files(&self, op: &str, a: FsArgs) -> Result<Value> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let write = matches!(op, "fs.write" | "fs.remove");
        let path = self.resolve(&a, if write { FsAccess::Write } else { FsAccess::Read })?;
        let what = || a.path.clone();
        Ok(match op {
            "fs.read" => {
                let m = std::fs::metadata(&path).with_ctx(what)?;
                if m.len() > MAX_FILE {
                    return Err(Error::invalid(format!("{} is too large for a plugin", a.path)));
                }
                let bytes = std::fs::read(&path).with_ctx(what)?;
                json!(if a.base64 { b64.encode(bytes) } else { String::from_utf8_lossy(&bytes).into_owned() })
            }
            "fs.write" => {
                let data = a.data.as_deref().unwrap_or_default();
                let bytes = if a.base64 {
                    b64.decode(data).map_err(|_| Error::invalid("The data is not valid base64"))?
                } else {
                    data.as_bytes().to_vec()
                };
                if bytes.len() as u64 > MAX_FILE {
                    return Err(Error::invalid("The file is too large for a plugin"));
                }
                let own = self.data.join("files");
                if path.starts_with(&own) && fsx::dir_size(&own) + bytes.len() as u64 > MAX_DATA {
                    return Err(Error::conflict(format!("The plugin already keeps {} MB of files", MAX_DATA / 1024 / 1024)));
                }
                if path.is_dir() {
                    return Err(Error::invalid(format!("{} is a folder", a.path)));
                }
                fsx::write_atomic(&path, &bytes)?;
                Value::Null
            }
            "fs.list" => {
                let mut v: Vec<FileInfo> = std::fs::read_dir(&path)
                    .with_ctx(what)?
                    .flatten()
                    .take(10_000)
                    .filter_map(|e| Some(file_info(e.file_name().to_string_lossy().into_owned(), &e.metadata().ok()?)))
                    .collect();
                v.sort_by(|a, b| a.name.cmp(&b.name));
                json!(v)
            }
            "fs.stat" => match std::fs::metadata(&path) {
                Ok(m) => json!(file_info(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &m)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
                Err(e) => return Err(Error::from(e).context(&a.path)),
            },
            _ => {
                let (root, rel) = split_fs(&a.path).map_err(Error::invalid)?;
                if rel.is_empty() {
                    return Err(self.refuse("Plugins cannot remove a whole folder root"));
                }
                if root == FsRoot::Instance {
                    fsx::trash_or_remove(&path)?
                } else {
                    fsx::remove_all(&path)?
                }
                Value::Null
            }
        })
    }

    /// Let the timeline take a snapshot before a plugin touches an instance, at most every ten
    /// minutes: a plugin that writes many small files would otherwise cause one for each.
    async fn snapshot(&self, a: &FsArgs) -> Result<()> {
        let Some(id) = a.instance.as_deref().filter(|_| a.path.starts_with("$INSTANCE")) else { return Ok(()) };
        self.resolve(a, FsAccess::Write)?;
        {
            let mut s = self.snapshots.lock();
            if s.get(id).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
                return Ok(());
            }
            s.insert(id.to_string(), Instant::now());
        }
        pumice_base::hooks::before_change(
            &self.ctx,
            id,
            text!("timeline.reason.plugin", "Before the plugin {name} changed files", name = self.name),
        )
        .await;
        Ok(())
    }
}

/// Stored values of declared settings, with defaults for the rest.
pub fn read_settings(data: &Path, defs: &[SettingDef]) -> Map<String, Value> {
    let saved: Map<String, Value> = fsx::read_json_opt(&data.join("settings.json")).ok().flatten().unwrap_or_default();
    defs.iter()
        .map(|d| {
            let v = saved.get(&d.key).filter(|v| d.check(v).is_ok()).unwrap_or(&d.default);
            (d.key.clone(), v.clone())
        })
        .collect()
}

fn storage(store: &Mutex<Option<Map<String, Value>>>, file: &Path, op: &str, key: String, value: Value) -> Result<Value> {
    let mut guard = store.lock();
    if guard.is_none() {
        *guard = Some(fsx::read_json_opt(file)?.unwrap_or_default());
    }
    let Some(map) = guard.as_mut() else { return Ok(Value::Null) };
    match op {
        "storage.get" => Ok(map.get(&key).cloned().unwrap_or(Value::Null)),
        "storage.keys" => Ok(json!(map.keys().collect::<Vec<_>>())),
        _ => {
            if key.is_empty() || key.len() > 200 {
                return Err(Error::invalid("A storage key has 1 to 200 characters"));
            }
            let old = if value.is_null() { map.remove(&key) } else { map.insert(key.clone(), value) };
            let bytes = serde_json::to_vec(map)?;
            let saved = if bytes.len() > MAX_STORAGE {
                Err(Error::conflict(format!("The plugin already stores {} MB", MAX_STORAGE / 1024 / 1024)))
            } else {
                fsx::write_atomic(file, &bytes)
            };
            if let Err(e) = saved {
                // Memory must keep matching the disk.
                match old {
                    Some(v) => map.insert(key, v),
                    None => map.remove(&key),
                };
                return Err(e);
            }
            Ok(Value::Null)
        }
    }
}

/// Resolve links in the part of a path that exists.
fn real(path: &Path) -> Result<PathBuf> {
    let mut rest = vec![];
    let mut p = path;
    // `symlink_metadata` also sees links that point nowhere; resolving those fails, as it should.
    while std::fs::symlink_metadata(p).is_err() {
        rest.push(p.file_name().ctx("Unsafe path")?.to_os_string());
        p = p.parent().ctx("Unsafe path")?;
    }
    let mut out = std::fs::canonicalize(p)?;
    out.extend(rest.into_iter().rev());
    Ok(out)
}

/// Parameters that equal running code or reading any file, whatever method takes them. A plugin
/// with `instances:write` may rename an instance, not make it run a command.
const FORBIDDEN_KEYS: &[&str] = &[
    "jvmargs",
    "javaargs",
    "gameargs",
    "serverargs",
    "extraargs",
    "prelaunch",
    "postexit",
    "wrapper",
    "env",
    "dirs",
    "modules",
    "javapath",
    "executable",
];

/// Fields with free text, where a leading slash is a chat command and not a path.
const TEXT_KEYS: &[&str] = &[
    "command",
    "line",
    "text",
    "message",
    "motd",
    "notes",
    "query",
    "search",
    "css",
    "description",
    "name",
    "title",
    "lore",
    "value",
    "input",
];

/// Check the parameters of a call made by a plugin, or on its behalf.
///
/// Many methods take a path or an address and are meant for the user. Without this, a plugin could
/// read files through them, or send data anywhere by asking the launcher to "download" something.
pub(crate) fn guard_params(method: &str, v: &Value, net: &[NetPattern]) -> std::result::Result<(), String> {
    // These always work on files of the computer, so even a relative path is out of bounds.
    let local = matches!(method, "themes.export" | "themes.addFile")
        || (method == "themes.import" && !v["source"].as_str().is_some_and(|s| s.starts_with("https://")));
    if local {
        return Err("plugins may not name files outside an instance".into());
    }
    guard_value("", v, net)
}

fn guard_value(key: &str, v: &Value, net: &[NetPattern]) -> std::result::Result<(), String> {
    match v {
        Value::Object(o) => o.iter().try_for_each(|(k, v)| {
            let low = k.replace('_', "").to_ascii_lowercase();
            let harmless = v.is_null() || v.as_array().is_some_and(Vec::is_empty) || v.as_object().is_some_and(Map::is_empty) || v == "";
            if FORBIDDEN_KEYS.contains(&low.as_str()) && !harmless {
                return Err(format!("plugins may not set \"{k}\""));
            }
            guard_value(&low, v, net)
        }),
        Value::Array(a) => a.iter().try_for_each(|v| guard_value(key, v, net)),
        Value::String(s) => {
            // Parsers of paths and addresses skip these too.
            let s = s.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
            let free_text = TEXT_KEYS.contains(&key);
            let starts = |p: &str| s.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p));
            if !free_text && (starts("http:") || starts("https:")) {
                let ok = url::Url::parse(s).is_ok_and(|u| net.iter().any(|p| p.matches(&u)));
                return if ok { Ok(()) } else { Err("addresses need a \"net\" permission that covers them".into()) };
            }
            let b = s.as_bytes();
            let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\');
            let absolute = drive || s.starts_with("\\\\") || s.starts_with("//") || starts("file:") || (s.starts_with('/') && !free_text);
            let climbs = !free_text && s.split(['/', '\\']).any(|p| p == "..");
            if absolute || climbs { Err("plugins may not name files outside an instance".into()) } else { Ok(()) }
        }
        _ => Ok(()),
    }
}

/// Resolves names to public addresses only, so that a public name cannot point at the router or at
/// a service of this computer. IP addresses in the URL never get here: they need their own grant.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let ok = keep_allowed(&host, found);
            if ok.is_empty() {
                return Err("the name leads to an address of the local network".into());
            }
            Ok(Box::new(ok.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn keep_allowed(host: &str, found: impl Iterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    // `localhost` only gets this far when the user granted it by name.
    let local = host.eq_ignore_ascii_case("localhost");
    found
        .filter(|a| match a.ip() {
            ip if local => ip.is_loopback(),
            IpAddr::V6(v6) => !is_private_ip(v6.to_canonical()) && !is_private_ip(IpAddr::V6(v6)),
            ip => !is_private_ip(ip),
        })
        .collect()
}

/// Shared by all plugins. Has no cookies and follows no redirects by itself.
fn client() -> Result<&'static reqwest::Client> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let c = reqwest::Client::builder()
        .user_agent(pumice_base::USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(30))
        .dns_resolver(Arc::new(PublicOnly))
        .build()?;
    Ok(CLIENT.get_or_init(|| c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_lead_home() {
        let a = |ips: &[&str]| ips.iter().map(|i| SocketAddr::new(i.parse().unwrap(), 0)).collect::<Vec<_>>().into_iter();
        assert!(keep_allowed("evil.test", a(&["127.0.0.1", "10.0.0.1", "::1", "::ffff:192.168.0.1"])).is_empty());
        assert_eq!(keep_allowed("ok.test", a(&["1.1.1.1", "192.168.0.1"])).len(), 1);
        assert_eq!(keep_allowed("localhost", a(&["127.0.0.1", "10.0.0.1"])).len(), 1);
    }

    #[test]
    fn dangerous_parameters_are_refused() {
        let net = [NetPattern::parse("https://a.test/*").unwrap()];
        for bad in [
            json!({"id": "a", "overrides": {"jvmArgs": ["-javaagent:x"]}}),
            json!({"overrides": {"jvm_args": ["x"]}}),
            json!({"patch": {"game": {"preLaunch": "calc.exe"}}}),
            json!({"patch": {"game": {"wrapper": "x"}}}),
            json!({"patch": {"dirs": {"java": ["x"]}}}),
            json!({"java": {"mode": "path", "path": "C:\\evil\\java.exe"}}),
            json!({"path": "/etc/passwd"}),
            json!({"paths": ["ok.txt", "/etc/passwd"]}),
            json!({"path": "..\\..\\secret"}),
            json!({"source": "\\\\server\\share"}),
            json!({"source": "FILE:///etc/passwd"}),
            json!({"text": "C:/Users/me/key"}),
            json!({"source": "https://evil.test/?stolen"}),
            json!({"look": {"icon": "HTTPS:evil.test/?stolen"}}),
            json!({"icon": " \thttps://evil.test/"}),
        ] {
            assert!(guard_params("x.y", &bad, &net).is_err(), "{bad}");
        }
        for ok in [
            json!({"id": "a", "name": "New name", "overrides": {"jvmArgs": null, "env": {}, "preLaunch": ""}}),
            json!({"command": "/say hi"}),
            json!({"path": "mods/a.jar", "url": "https://a.test/x"}),
            json!({"notes": "/spawn is the lobby"}),
            json!({"notes": "https://wiki.test/page"}),
        ] {
            assert!(guard_params("x.y", &ok, &net).is_ok(), "{ok}");
        }
        assert!(guard_params("themes.export", &json!({"id": "a", "path": "x.json"}), &net).is_err());
        assert!(guard_params("themes.import", &json!({"source": "x.json"}), &net).is_err());
    }
}
