//! Plugin methods, and the manager that starts runtimes when something needs them.

use crate::check::Issue;
use crate::guard;
use crate::host::{Host, PluginLog, read_settings, translate};
use crate::index::{self, Kind, PluginEntry};
use crate::manifest::{Contributes, Grants, Manifest, PermissionItem, SettingDef, version_cmp};
use crate::package;
use crate::panel::{self, PanelNode};
use crate::runtime::{self, Exit, Handle, Limits};
use crate::store::{self, Candidate, Record, SignatureInfo, SignatureState};
use parking_lot::{Mutex, RwLock};
use pumice_base::assets::{Asset, AssetRequest, mime_of};
use pumice_base::events::{LogLevel, LogLine};
use pumice_base::prelude::*;
use serde_json::Map;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Failures in one session before a plugin is switched off.
const STRIKES: u32 = 3;
/// `onStartup` plugins wait for the window to be up.
const STARTUP_DELAY: Duration = Duration::from_secs(2);

/// Plugin id and its activation events.
type Activations = Arc<Vec<(String, Vec<String>)>>;

#[derive(Default)]
pub struct Plugins {
    running: Mutex<HashMap<String, Arc<Handle>>>,
    /// Held while a runtime starts, so that two requests do not start two.
    gate: tokio::sync::Mutex<()>,
    logs: Mutex<HashMap<String, Arc<PluginLog>>>,
    strikes: Mutex<HashMap<String, u32>>,
    /// Plugins to start per activation event. Rebuilt after every change.
    activations: RwLock<Option<Activations>>,
    /// Counts changes, so that a list computed from an old state is not kept.
    generation: AtomicU64,
    limits: RwLock<Option<Limits>>,
    off: AtomicBool,
}

impl Plugins {
    pub fn set_limits(&self, l: Limits) {
        *self.limits.write() = Some(l);
    }

    pub(crate) fn is_off(&self) -> bool {
        self.off.load(Ordering::Relaxed)
    }

    pub(crate) fn forget_activations(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        *self.activations.write() = None;
    }

    fn log(&self, id: &str) -> Arc<PluginLog> {
        self.logs.lock().entry(id.to_string()).or_default().clone()
    }

    fn get(&self, id: &str) -> Option<Arc<Handle>> {
        self.running.lock().get(id).filter(|h| !h.is_dead()).cloned()
    }

    fn stop(&self, id: &str) {
        if let Some(h) = self.running.lock().remove(id) {
            h.stop();
        }
    }

    fn activations(&self, ctx: &Ctx) -> Activations {
        if let Some(a) = &*self.activations.read() {
            return a.clone();
        }
        let generation = self.generation.load(Ordering::Acquire);
        let a: Activations =
            Arc::new(store::active(ctx).into_iter().filter(|(m, _)| !m.activation.is_empty()).map(|(m, _)| (m.id, m.activation)).collect());
        let mut kept = self.activations.write();
        if self.generation.load(Ordering::Acquire) == generation {
            *kept = Some(a.clone());
        }
        a
    }

    fn activated_by(&self, ctx: &Ctx, event: &str) -> Vec<String> {
        self.activations(ctx).iter().filter(|(_, a)| a.iter().any(|x| x == event)).map(|(id, _)| id.clone()).collect()
    }
}

/// Turn every plugin off for this session without changing what is enabled.
pub fn safe_mode(ctx: &Ctx) {
    let p = ctx.ext::<Plugins>();
    p.off.store(true, Ordering::Relaxed);
    for (_, h) in p.running.lock().drain() {
        h.stop();
    }
}

/// The runtime of a plugin, started if needed.
async fn ensure(ctx: &Ctx, id: &str) -> Result<Arc<Handle>> {
    let p = ctx.ext::<Plugins>();
    if let Some(h) = p.get(id) {
        return Ok(h);
    }
    let _gate = p.gate.lock().await;
    if let Some(h) = p.get(id) {
        return Ok(h);
    }
    if p.is_off() {
        return Err(Error::conflict("Plugins are off in safe mode"));
    }
    let log = p.log(id);
    let limits = p.limits.read().unwrap_or_default();
    let (c, i, l) = (ctx.clone(), id.to_string(), log.clone());
    let prepared = fsx::blocking(move || prepare(&c, &i, l)).await;
    let result = match prepared {
        Ok((host, code, boot)) => {
            let (c, i, rt) = (ctx.clone(), id.to_string(), tokio::runtime::Handle::current());
            runtime::start(host, code, boot, limits, move |exit| {
                rt.spawn(async move { ended(&c, &i, exit) });
            })
            .await
        }
        Err(e) => return Err(e),
    };
    match result {
        Ok(h) => {
            let h = Arc::new(h);
            p.running.lock().insert(id.to_string(), h.clone());
            Ok(h)
        }
        Err(e) => {
            log.add(LogLevel::Error, e.message.clone());
            strike(ctx, id, &e.message);
            Err(e)
        }
    }
}

/// Everything a runtime needs, read from disk.
fn prepare(ctx: &Ctx, id: &str, log: Arc<PluginLog>) -> Result<(Arc<Host>, String, Value)> {
    let r = store::record(ctx, id)?;
    if !r.enabled {
        return Err(Error::conflict(format!("The plugin \"{id}\" is disabled")));
    }
    if let Some(why) = &r.withdrawn {
        return Err(Error::denied(format!("The plugin \"{id}\" was withdrawn: {why}")));
    }
    let (m, dir) = store::installed(ctx, id, &r)?;
    if !r.missing(&m).is_empty() {
        return Err(Error::denied(format!("\"{}\" asks for new permissions", m.name)).hint("Review them in the plugin settings."));
    }
    store::check_intact(&r, &dir)?;
    let main = m.main.as_deref().ok_or_else(|| Error::invalid(format!("\"{}\" has nothing to run", m.name)))?;
    let code = std::fs::read_to_string(fsx::safe_join(&dir, main)?).with_ctx(|| format!("Reading {main}"))?;
    let data = store::data_dir(ctx, id);
    let c = &m.contributes;
    let language = Some(ctx.settings.get().language.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| "en".into());
    let boot = json!({
        "plugin": { "id": m.id, "name": m.name, "version": m.version },
        "launcher": { "version": pumice_base::VERSION, "apiVersion": crate::manifest::API_VERSION, "os": std::env::consts::OS },
        "locale": language,
        "texts": texts(&m, &dir, &language),
        "settings": read_settings(&data, &c.settings),
        "command": c.commands.iter().map(|x| &x.id).collect::<Vec<_>>(),
        "panel": c.panels.iter().map(|x| &x.id).collect::<Vec<_>>(),
        "source": c.content_sources.iter().chain(&c.server_sources).map(|x| &x.id).collect::<Vec<_>>(),
    });
    let grants = Grants::new(&m.permissions, &r.approved);
    let host = Host::new(ctx.clone(), m.id, m.name, grants, dir, data, log);
    Ok((host, code, boot))
}

/// Texts for `pumice.t`: English first, then the language, then the regional variant.
fn texts(m: &Manifest, dir: &Path, language: &str) -> Map<String, Value> {
    let base = language.split('-').next().unwrap_or_default();
    let mut out = Map::new();
    for tag in ["en", base, language] {
        if let Some(f) = m.contributes.locales.get(tag)
            && let Ok(t) = fsx::read_json::<Map<String, Value>>(&dir.join(f))
        {
            out.extend(t.into_iter().filter(|(_, v)| v.is_string()));
        }
    }
    out
}

fn ended(ctx: &Ctx, id: &str, exit: Exit) {
    let p = ctx.ext::<Plugins>();
    {
        let mut running = p.running.lock();
        if running.get(id).is_some_and(|h| h.is_dead()) {
            running.remove(id);
        }
    }
    if let Exit::Fatal(why) = exit {
        p.log(id).add(LogLevel::Error, format!("The plugin was stopped: {why}"));
        strike(ctx, id, &why);
    }
}

fn strike(ctx: &Ctx, id: &str, why: &str) {
    let p = ctx.ext::<Plugins>();
    let count = {
        let mut s = p.strikes.lock();
        let n = s.entry(id.to_string()).or_default();
        *n += 1;
        *n
    };
    let off = count >= STRIKES;
    let saved = store::change(ctx, |s| {
        if let Some(r) = s.get_mut(id) {
            r.last_error = Some(why.to_string());
            r.enabled &= !off;
        }
        Ok(())
    });
    if let Err(e) = saved {
        tracing::warn!(plugin = id, "could not save the state of the plugin: {e}");
    }
    if off {
        ctx.events.emit(Event::Notice {
            level: LogLevel::Warn,
            title: text!("plugin.notice.disabled", "The plugin {id} was turned off because it keeps failing", id = id),
            body: Some(Text::raw(why)),
            action: None,
        });
    }
}

/// Forward launcher events and start plugins that wait for them.
pub fn listen(ctx: &Ctx) {
    let c = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(STARTUP_DELAY).await;
        let (c2, p) = (c.clone(), c.ext::<Plugins>());
        let ids = fsx::blocking(move || Ok(p.activated_by(&c2, "onStartup"))).await.unwrap_or_default();
        for id in ids {
            // The failure is in the plugin's log and in its state.
            let _ = ensure(&c, &id).await;
        }
    });
    let mut rx = ctx.events.subscribe();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        use tokio::sync::broadcast::error::RecvError;
        loop {
            match rx.recv().await {
                Ok(e) => forward(&ctx, &e).await,
                // Missed progress updates do not matter; the next event is current again.
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

async fn forward(ctx: &Ctx, e: &Event) {
    let p = ctx.ext::<Plugins>();
    let mut wake: Vec<String> = vec![];
    if matches!(e, Event::InstancesChanged { .. } | Event::ContentChanged { .. } | Event::Game { .. }) {
        if p.activations.read().is_none() {
            // Reads manifests; every later event finds the answer in memory.
            let (c, p) = (ctx.clone(), p.clone());
            let _ = fsx::blocking(move || Ok(p.activations(&c))).await;
        }
        wake = p.activated_by(ctx, "onInstance");
        if let Event::Game { state } = e {
            wake.extend(p.activated_by(ctx, "onGame"));
            if state.phase == pumice_base::events::GamePhase::Crashed {
                wake.extend(p.activated_by(ctx, "onCrash"));
            }
        }
        wake.sort();
        wake.dedup();
        wake.retain(|id| p.get(id).is_none());
    }
    let live: Vec<Arc<Handle>> = p.running.lock().values().cloned().collect();
    if wake.is_empty() && live.is_empty() {
        return;
    }
    let events: Vec<(&'static str, Arc<str>)> = translate(e).into_iter().map(|(n, v)| (n, v.to_string().into())).collect();
    for h in live {
        for (name, payload) in &events {
            h.event(name, payload.clone());
        }
    }
    for id in wake {
        let (ctx, events) = (ctx.clone(), events.clone());
        tokio::spawn(async move {
            if let Ok(h) = ensure(&ctx, &id).await {
                for (name, payload) in events {
                    h.event(name, payload);
                }
            }
        });
    }
}

/// Ask a content or server source of a plugin, for other crates.
pub async fn source_call(ctx: &Ctx, id: &str, source: &str, op: &str, params: Value) -> Result<Value> {
    ensure(ctx, id).await?.invoke(json!({ "kind": "source", "id": source, "op": op, "params": params })).await
}

/// One list of crash rules per active plugin that brings any, keyed by plugin id.
pub fn crash_rules(ctx: &Ctx) -> Vec<(String, Value)> {
    store::active(ctx)
        .into_iter()
        .map(|(m, dir)| (rules(ctx, &m, &dir), m.id))
        .filter(|(r, _)| !r.is_empty())
        .map(|(r, id)| (id, Value::Array(r)))
        .collect()
}

/// A rule file holds a list, or an object with a list called `rules`.
fn rules(ctx: &Ctx, m: &Manifest, dir: &Path) -> Vec<Value> {
    let mut out = vec![];
    for f in &m.contributes.crash_rules {
        match fsx::read_json::<Value>(&dir.join(f)) {
            Ok(Value::Array(a)) => out.extend(a),
            Ok(Value::Object(mut o)) => match o.remove("rules") {
                Some(Value::Array(a)) => out.extend(a),
                _ => tracing::warn!(plugin = %m.id, "{f} has no list of rules"),
            },
            Ok(_) => tracing::warn!(plugin = %m.id, "{f} has no list of rules"),
            Err(e) => tracing::warn!(plugin = %m.id, "{e}"),
        }
    }
    let grants = Grants::new(&m.permissions, &store::record(ctx, &m.id).map(|r| r.approved).unwrap_or_default());
    for r in &mut out {
        if let Some(fixes) = r.get_mut("fixes").and_then(Value::as_array_mut) {
            fixes.retain_mut(|f| fix_allowed(ctx, &m.id, &grants, f));
        }
    }
    out
}

/// The buttons of a crash rule run with the rights of the user. A plugin may only offer what it
/// could do itself, and never without a click.
fn fix_allowed(ctx: &Ctx, plugin: &str, grants: &Grants, fix: &mut Value) -> bool {
    let Some(o) = fix.as_object_mut() else { return false };
    o.insert("auto".into(), json!(false));
    o.insert("safe".into(), json!(false));
    let action = &o.get("action").cloned().unwrap_or_default();
    match action["type"].as_str() {
        Some("manual") => true,
        Some("link") => action["url"].as_str().is_some_and(|u| u.starts_with("https://")),
        Some("call") => {
            let method = action["method"].as_str().unwrap_or_default();
            if method == "plugins.runCommand" {
                return action["params"]["id"] == plugin;
            }
            let scope = ctx.ext::<crate::Dispatcher>().get().ok().and_then(|api| api.get(method).map(|m| m.scope));
            scope.is_some_and(|s| !s.plugin_forbidden() && grants.scopes.contains(&s))
                && guard::check(method, &action["params"], &grants.net).is_ok()
        }
        _ => false,
    }
}

pub async fn serve(ctx: Ctx, req: AssetRequest) -> Result<Asset> {
    let id = req.seg(0)?.to_string();
    let file = req.rest(1);
    // Anything the webview could run as a document stays out.
    if !matches!(mime_of(&file), "image/png" | "image/jpeg" | "image/webp" | "image/gif") {
        return Err(Error::denied("Only images of plugins are served here"));
    }
    fsx::blocking(move || {
        let r = store::record(&ctx, &id)?;
        let bytes = std::fs::read(fsx::safe_join(&store::dir_of(&ctx, &id, &r), &file)?)?;
        Ok(Asset { mime: mime_of(&file), bytes, immutable: false })
    })
    .await
}

// ---- types ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PluginStatus {
    Disabled,
    /// Enabled and waiting for something to do.
    Idle,
    Running,
    /// Asks for permissions that were not approved. Does not run.
    NeedsApproval,
    /// Withdrawn by the project. Does not run.
    Withdrawn,
    /// Its files cannot be read.
    Broken,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub homepage: String,
    /// Asset path, for `assetUrl()`.
    pub icon: Option<String>,
    pub enabled: bool,
    pub status: PluginStatus,
    /// Folder of a plugin under development.
    pub dev: Option<PathBuf>,
    pub signature: SignatureInfo,
    /// Permission ids waiting for a decision.
    pub missing: Vec<String>,
    pub has_settings: bool,
    pub last_error: Option<String>,
    pub installed_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginInspection {
    /// Pass this to `plugins.install`. Empty for a folder, which goes to `plugins.devLink`.
    pub sha256: String,
    pub manifest: Manifest,
    /// Most dangerous first.
    pub permissions: Vec<PermissionItem>,
    pub signature: SignatureInfo,
    pub warnings: Vec<Issue>,
    /// Version installed now.
    pub installed: Option<String>,
    /// Permissions the installed version did not have.
    pub new_permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginGrantItem")]
pub struct GrantItem {
    #[serde(flatten)]
    pub item: PermissionItem,
    pub granted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PluginPermissions {
    pub permissions: Vec<GrantItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PluginLogs {
    pub lines: Vec<LogLine>,
    /// Bytes used by the script engine, when it is running.
    pub memory: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PluginSettings {
    pub fields: Vec<SettingDef>,
    pub values: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PluginResult {
    /// Whatever the plugin returned.
    pub result: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PanelView {
    pub tree: PanelNode,
}

/// What an active plugin adds to the launcher.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginContribution {
    pub plugin: String,
    pub name: String,
    pub icon: Option<String>,
    pub contributes: Contributes,
    /// Contents of the rule files.
    pub crash_rules: Vec<Value>,
    /// Language tag to texts.
    pub locales: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginUpdate {
    pub id: String,
    pub name: String,
    pub current: String,
    pub latest: String,
    /// The update stays off until these are approved.
    pub new_permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PluginUpdates {
    pub updates: Vec<PluginUpdate>,
    /// Installed plugins that the project withdrew. They were stopped.
    pub withdrawn: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
struct PluginId {
    id: String,
}

/// Exactly one of `path`, `url` and `id`.
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginInspectParams")]
struct InspectParams {
    /// A `.pumiceplugin` file, or a folder with `plugin.json`.
    path: Option<PathBuf>,
    /// An https address of a `.pumiceplugin` file.
    url: Option<String>,
    /// Id in the community index.
    id: Option<String>,
    /// Version from the index. Defaults to the newest.
    version: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginInstallParams")]
struct InstallParams {
    /// Hash returned by `plugins.inspect`.
    sha256: String,
    /// Ids of the permissions the user agreed to. With `refuse`, exactly what the plugin asks for.
    approve: BTreeSet<String>,
    /// Ids the user was shown and said no to. The plugin never runs with them.
    #[serde(default)]
    refuse: BTreeSet<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginDevLinkParams")]
struct DevLinkParams {
    /// Folder with `plugin.json`. Files are read from there each time the plugin starts.
    path: PathBuf,
    /// Ids of all permissions, exactly as the plugin asks for them.
    approve: BTreeSet<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginApproveParams")]
struct ApproveParams {
    id: String,
    /// Ids of missing permissions the user agreed to. May also bring back revoked ones.
    approve: BTreeSet<String>,
    /// Missing ones the user said no to. Together with `approve` they must cover all missing ones.
    #[serde(default)]
    refuse: BTreeSet<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PluginUninstallParams")]
struct UninstallParams {
    id: String,
    /// Keep what the plugin saved, for a later installation.
    #[serde(default)]
    keep_data: bool,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginPermissionsParams")]
struct PermissionsParams {
    id: String,
    /// Permission ids to take back.
    #[serde(default)]
    revoke: BTreeSet<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginSettingsParams")]
struct SettingsParams {
    id: String,
    /// Values to change. `null` goes back to the default. Leave it out to only read.
    #[serde(default)]
    set: Map<String, Value>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginCommandParams")]
struct CommandParams {
    id: String,
    /// Id of a command under `contributes.commands`.
    command: String,
    /// Handed to the command as is.
    #[serde(default)]
    args: Value,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginPanelParams")]
struct PanelParams {
    id: String,
    panel: String,
    /// Instance the panel is shown for, in an instance tab.
    instance: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginPanelEventParams")]
struct PanelEventParams {
    id: String,
    panel: String,
    instance: Option<String>,
    /// The `action` of the element that was used.
    action: String,
    /// New value of an input, or the `value` of a button or list item.
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginSourceParams")]
struct SourceParams {
    id: String,
    /// Id under `contentSources` or `serverSources`.
    source: String,
    /// Function of the source, such as `search`.
    op: String,
    #[serde(default)]
    params: Value,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PluginRefreshParams")]
struct RefreshParams {
    /// Ask the server again even when the saved copy is recent.
    #[serde(default)]
    refresh: bool,
}

// ---- operations -------------------------------------------------------------------------------

fn info(ctx: &Ctx, id: &str, r: &Record) -> PluginInfo {
    let mut out = PluginInfo {
        id: id.to_string(),
        name: id.to_string(),
        version: String::new(),
        author: String::new(),
        description: String::new(),
        homepage: String::new(),
        icon: None,
        enabled: r.enabled,
        status: PluginStatus::Broken,
        dev: r.dev.clone(),
        signature: r.signature.clone(),
        missing: vec![],
        has_settings: false,
        last_error: r.last_error.clone(),
        installed_at: r.installed_at,
        updated_at: r.updated_at,
    };
    match store::installed(ctx, id, r) {
        Err(e) => out.last_error = Some(e.message),
        Ok((m, _)) => {
            out.missing = r.missing(&m);
            out.status = if r.withdrawn.is_some() {
                out.last_error.clone_from(&r.withdrawn);
                PluginStatus::Withdrawn
            } else if !out.missing.is_empty() {
                PluginStatus::NeedsApproval
            } else if !r.enabled {
                PluginStatus::Disabled
            } else if ctx.ext::<Plugins>().get(id).is_some() {
                PluginStatus::Running
            } else {
                PluginStatus::Idle
            };
            out.icon = icon(&m);
            out.has_settings = !m.contributes.settings.is_empty();
            out.name = m.name;
            out.version = m.version;
            out.author = m.author;
            out.description = m.description;
            out.homepage = m.homepage;
        }
    }
    out
}

fn icon(m: &Manifest) -> Option<String> {
    (!m.icon.is_empty()).then(|| format!("/plugin/{}/{}", m.id, m.icon))
}

fn info_of(ctx: &Ctx, id: &str) -> Result<PluginInfo> {
    Ok(info(ctx, id, &store::record(ctx, id)?))
}

/// Package bytes and their signature, from one of the three places a plugin can come from.
async fn obtain(ctx: &Ctx, p: InspectParams) -> Result<(Vec<u8>, SignatureInfo)> {
    match (p.path, p.url, p.id) {
        (Some(path), None, None) => {
            fsx::blocking(move || {
                let bytes = package::read_limited(&path, store::MAX_ZIP)?;
                let c = store::open(bytes.clone(), SignatureInfo::default())?;
                let sig = store::local_signature(&path, &bytes, &c.manifest)?;
                Ok((bytes, sig))
            })
            .await
        }
        (None, Some(url), None) => Ok((package::download(ctx, &url, store::MAX_ZIP).await?, SignatureInfo::default())),
        (None, None, Some(id)) => from_index(ctx, &id, p.version.as_deref()).await,
        _ => Err(Error::invalid("Give exactly one of path, url and id")),
    }
}

async fn from_index(ctx: &Ctx, id: &str, version: Option<&str>) -> Result<(Vec<u8>, SignatureInfo)> {
    let idx = index::load::<PluginEntry>(ctx, Kind::Plugins, false).await?;
    idx.status.usable()?;
    let e = idx.items.iter().find(|e| e.id == id).with_ctx(|| format!("The community index has no plugin called \"{id}\""))?;
    let v = index::pick(&e.versions, version)?;
    idx.check_revoked(id, v)?;
    let bytes = index::fetch_package(ctx, v, e.author_key.as_deref(), store::MAX_ZIP).await?;
    let state = match (idx.status, &e.author_key) {
        (index::IndexStatus::Verified, _) => SignatureState::Verified,
        (_, Some(_)) => SignatureState::Author,
        _ => SignatureState::Unsigned,
    };
    let (id, want) = (id.to_string(), v.clone());
    let sig = SignatureInfo { state, key: e.author_key.clone() };
    fsx::blocking(move || {
        let c = store::open(bytes.clone(), sig)?;
        let asked: BTreeSet<String> = want.permissions.iter().cloned().collect();
        if c.manifest.id != id || c.manifest.version != want.version || c.manifest.permissions.ids() != asked {
            return Err(Error::corrupt("The downloaded plugin is not the one the community index describes"));
        }
        Ok((bytes, c.signature))
    })
    .await
}

fn inspection(ctx: &Ctx, sha256: String, m: Manifest, warnings: Vec<Issue>, signature: SignatureInfo) -> PluginInspection {
    let old = store::record(ctx, &m.id).ok();
    PluginInspection {
        sha256,
        permissions: m.permissions.items(),
        signature,
        warnings,
        installed: old.as_ref().and_then(|r| store::installed(ctx, &m.id, r).ok()).map(|(m, _)| m.version),
        new_permissions: old.map(|r| r.missing(&m)).unwrap_or_default(),
        manifest: m,
    }
}

/// The user must have seen exactly what the plugin asks for, no more and no less.
/// The user must have seen everything the plugin asks for, and answered each with yes or no.
fn check_approval(m: &Manifest, yes: &BTreeSet<String>, no: &BTreeSet<String>) -> Result<()> {
    let asked = m.permissions.ids();
    let approve = &(yes | no);
    if *approve == asked && yes.is_disjoint(no) {
        return Ok(());
    }
    Err(Error::denied("The approved permissions are not the ones the plugin asks for").details(
        json!({ "missing": asked.difference(approve).collect::<Vec<_>>(), "unknown": approve.difference(&asked).collect::<Vec<_>>() }),
    ))
}

fn install(ctx: &Ctx, c: Candidate, approved: BTreeSet<String>, refuse: BTreeSet<String>, enabled: bool) -> Result<String> {
    let id = c.manifest.id.clone();
    let old = store::record(ctx, &id).ok();
    if let Some(old) = &old {
        store::check_author(old, &c.signature)?;
    }
    let p = ctx.ext::<Plugins>();
    p.stop(&id);
    let hash = store::put_files(ctx, &c)?;
    p.strikes.lock().remove(&id);
    let asked = c.manifest.permissions.ids();
    let before = old.iter().flat_map(|o| o.refused.iter().cloned());
    let refused = refuse.into_iter().chain(before).filter(|x| asked.contains(x) && !approved.contains(x)).collect();
    store::change(ctx, |s| {
        s.insert(
            id.clone(),
            Record {
                enabled,
                hash,
                dev: None,
                approved,
                refused,
                signature: c.signature,
                installed_at: old.map_or_else(now_ms, |o| o.installed_at),
                updated_at: now_ms(),
                last_error: None,
                withdrawn: None,
            },
        );
        Ok(())
    })?;
    Ok(id)
}

/// Start a plugin right after it became active, when it wants to run from the beginning.
fn wake(ctx: &Ctx, id: &str) {
    let (ctx, id) = (ctx.clone(), id.to_string());
    tokio::spawn(async move {
        let (c, p) = (ctx.clone(), ctx.ext::<Plugins>());
        let ids = fsx::blocking(move || Ok(p.activated_by(&c, "onStartup"))).await.unwrap_or_default();
        if ids.contains(&id) {
            let _ = ensure(&ctx, &id).await;
        }
    });
}

async fn check_updates(ctx: Ctx, refresh: bool) -> Result<PluginUpdates> {
    let idx = index::load::<PluginEntry>(&ctx, Kind::Plugins, refresh).await?;
    fsx::blocking(move || {
        let mut out = PluginUpdates { updates: vec![], withdrawn: vec![] };
        let records: Vec<(String, Record)> = store::state(&ctx, |s| s.iter().map(|(i, r)| (i.clone(), r.clone())).collect())?;
        for (id, r) in records.into_iter().filter(|(_, r)| r.dev.is_none()) {
            let Ok((m, _)) = store::installed(&ctx, &id, &r) else { continue };
            // Withdrawing is honoured even from an expired index: it can only take away.
            if let Some(why) = idx.revocation(&id, &m.version) {
                if r.withdrawn.is_none() {
                    ctx.ext::<Plugins>().stop(&id);
                    store::change(&ctx, |s| {
                        if let Some(r) = s.get_mut(&id) {
                            r.withdrawn = Some(why.reason.clone());
                        }
                        Ok(())
                    })?;
                }
                out.withdrawn.push(id.clone());
            }
            let newest = idx.items.iter().find(|e| e.id == id).and_then(|e| {
                let usable: Vec<_> = e.versions.iter().filter(|v| idx.revocation(&id, &v.version).is_none()).cloned().collect();
                index::pick(&usable, None).ok().cloned()
            });
            if let Some(v) = newest.filter(|v| version_cmp(&v.version, &m.version).is_gt()) {
                let new_permissions =
                    v.permissions.iter().filter(|p| !r.approved.contains(*p) && !r.refused.contains(*p)).cloned().collect();
                out.updates.push(PluginUpdate { id, name: m.name, current: m.version, latest: v.version, new_permissions });
            }
        }
        Ok(out)
    })
    .await
}

async fn view(ctx: &Ctx, id: &str, panel: &str, op: &str, params: Value) -> Result<PanelView> {
    let v = ensure(ctx, id).await?.invoke(json!({ "kind": "panel", "id": panel, "op": op, "params": params })).await?;
    Ok(PanelView { tree: panel::read(id, v)? })
}

fn set_settings(ctx: &Ctx, p: SettingsParams) -> Result<PluginSettings> {
    let (m, _) = store::installed(ctx, &p.id, &store::record(ctx, &p.id)?)?;
    let fields = m.contributes.settings;
    let data = store::data_dir(ctx, &p.id);
    let mut values = read_settings(&data, &fields);
    if !p.set.is_empty() {
        for (k, v) in p.set {
            let d = fields.iter().find(|d| d.key == k).with_ctx(|| format!("The plugin has no setting called \"{k}\""))?;
            let v = if v.is_null() { d.default.clone() } else { v };
            d.check(&v).map_err(Error::invalid)?;
            values.insert(k, v);
        }
        fsx::write_json(&data.join("settings.json"), &values)?;
        if let Some(h) = ctx.ext::<Plugins>().get(&p.id) {
            h.settings_changed(Value::Object(values.clone()).to_string().into());
        }
    }
    Ok(PluginSettings { fields, values })
}

pub fn register(r: &mut Registry) {
    let s = Scope::PluginsManage;
    r.add("plugins.list", s, "List installed plugins.", |ctx, _: NoParams| async move {
        fsx::blocking(move || {
            let all: Vec<(String, Record)> = store::state(&ctx, |s| s.iter().map(|(i, r)| (i.clone(), r.clone())).collect())?;
            Ok(all.iter().map(|(id, r)| info(&ctx, id, r)).collect::<Vec<PluginInfo>>())
        })
        .await
    });
    r.add(
        "plugins.inspect",
        s,
        "Read a plugin from a file, an address or the community index without installing it.",
        |ctx, p: InspectParams| async move {
            if let Some(dir) = p.path.as_ref().filter(|d| d.is_dir()).cloned() {
                return fsx::blocking(move || {
                    let (m, check) = store::read_manifest(&dir)?;
                    Ok(inspection(&ctx, String::new(), m, check.warnings, SignatureInfo::default()))
                })
                .await;
            }
            let (bytes, sig) = obtain(&ctx, p).await?;
            fsx::blocking(move || {
                let sha = store::stage(&ctx, &bytes, &sig)?;
                let c = store::open(bytes, sig)?;
                Ok(inspection(&ctx, sha, c.manifest, c.check.warnings, c.signature))
            })
            .await
        },
    );
    r.add(
        "plugins.install",
        s,
        "Install an inspected plugin with the permissions the user approved, and enable it.",
        |ctx, p: InstallParams| async move {
            let c = ctx.clone();
            let info = fsx::blocking(move || {
                let cand = store::unstage(&c, &p.sha256)?;
                check_approval(&cand.manifest, &p.approve, &p.refuse)?;
                let id = install(&c, cand, p.approve, p.refuse, true)?;
                info_of(&c, &id)
            })
            .await?;
            wake(&ctx, &info.id);
            Ok(info)
        },
    );
    r.add(
        "plugins.devLink",
        s,
        "Run a plugin from a folder, for development. Changed files are used after plugins.reload.",
        |ctx, p: DevLinkParams| async move {
            let c = ctx.clone();
            let info = fsx::blocking(move || {
                let path = std::path::absolute(&p.path)?;
                let (m, _) = store::read_manifest(&path)?;
                check_approval(&m, &p.approve, &BTreeSet::new())?;
                if store::record(&c, &m.id).is_ok_and(|r| r.dev.is_none()) {
                    return Err(Error::conflict(format!("\"{}\" is already installed from a package", m.name)).hint("Uninstall it first."));
                }
                let plugins = c.ext::<Plugins>();
                plugins.stop(&m.id);
                plugins.strikes.lock().remove(&m.id);
                store::change(&c, |s| {
                    let t = now_ms();
                    s.insert(
                        m.id.clone(),
                        Record {
                            enabled: true,
                            dev: Some(path),
                            approved: p.approve,
                            installed_at: t,
                            updated_at: t,
                            ..Default::default()
                        },
                    );
                    Ok(())
                })?;
                info_of(&c, &m.id)
            })
            .await?;
            wake(&ctx, &info.id);
            Ok(info)
        },
    );
    r.add("plugins.reload", s, "Stop a plugin so that it starts again from its files.", |ctx, p: PluginId| async move {
        ctx.ext::<Plugins>().stop(&p.id);
        ctx.ext::<Plugins>().forget_activations();
        let (c, id) = (ctx.clone(), p.id.clone());
        let info = fsx::blocking(move || info_of(&c, &id)).await?;
        wake(&ctx, &p.id);
        Ok(info)
    });
    r.add("plugins.enable", s, "Enable a plugin.", |ctx, p: PluginId| async move {
        let (c, id) = (ctx.clone(), p.id.clone());
        let info = fsx::blocking(move || {
            store::record(&c, &id)?;
            c.ext::<Plugins>().strikes.lock().remove(&id);
            store::change(&c, |s| {
                if let Some(r) = s.get_mut(&id) {
                    r.enabled = true;
                    r.last_error = None;
                }
                Ok(())
            })?;
            info_of(&c, &id)
        })
        .await?;
        wake(&ctx, &p.id);
        Ok(info)
    });
    r.add("plugins.disable", s, "Disable a plugin and stop it.", |ctx, p: PluginId| async move {
        fsx::blocking(move || {
            store::record(&ctx, &p.id)?;
            store::change(&ctx, |s| {
                if let Some(r) = s.get_mut(&p.id) {
                    r.enabled = false;
                }
                Ok(())
            })?;
            ctx.ext::<Plugins>().stop(&p.id);
            info_of(&ctx, &p.id)
        })
        .await
    });
    r.add("plugins.uninstall", s, "Remove a plugin and, unless told otherwise, what it saved.", |ctx, p: UninstallParams| async move {
        fsx::blocking(move || {
            let rec = store::record(&ctx, &p.id)?;
            let plugins = ctx.ext::<Plugins>();
            plugins.stop(&p.id);
            store::remove(&ctx, &p.id, &rec, p.keep_data)?;
            plugins.logs.lock().remove(&p.id);
            Ok(Ok_::Yes)
        })
        .await
    })
    .destructive();
    r.add("plugins.permissions", s, "Read the permissions of a plugin, and take some back.", |ctx, p: PermissionsParams| async move {
        fsx::blocking(move || {
            let mut rec = store::record(&ctx, &p.id)?;
            if !p.revoke.is_empty() {
                store::change(&ctx, |s| {
                    if let Some(r) = s.get_mut(&p.id) {
                        for x in p.revoke {
                            if r.approved.remove(&x) {
                                r.refused.insert(x);
                            }
                        }
                        rec = r.clone();
                    }
                    Ok(())
                })?;
                // It starts again with fewer rights when it is needed.
                ctx.ext::<Plugins>().stop(&p.id);
            }
            let (m, _) = store::installed(&ctx, &p.id, &rec)?;
            let permissions =
                m.permissions.items().into_iter().map(|item| GrantItem { granted: rec.approved.contains(&item.id), item }).collect();
            Ok(PluginPermissions { permissions })
        })
        .await
    });
    r.add(
        "plugins.approve",
        s,
        "Approve permissions that an update asks for, or give back revoked ones.",
        |ctx, p: ApproveParams| async move {
            let (c, id) = (ctx.clone(), p.id.clone());
            let info = fsx::blocking(move || {
                let rec = store::record(&c, &p.id)?;
                let (m, _) = store::installed(&c, &p.id, &rec)?;
                let missing: BTreeSet<String> = rec.missing(&m).into_iter().collect();
                let known = |x: &String| missing.contains(x) || rec.refused.contains(x);
                let answered: BTreeSet<String> = &p.approve | &p.refuse;
                if !missing.is_subset(&answered) || !answered.iter().all(known) || !p.approve.is_disjoint(&p.refuse) {
                    return Err(Error::denied("The approved permissions are not the ones the plugin asks for")
                        .details(json!({ "missing": missing })));
                }
                c.ext::<Plugins>().stop(&p.id);
                store::change(&c, |s| {
                    if let Some(r) = s.get_mut(&p.id) {
                        r.refused.retain(|x| !p.approve.contains(x));
                        r.approved.extend(p.approve);
                        r.refused.extend(p.refuse);
                    }
                    Ok(())
                })?;
                info_of(&c, &p.id)
            })
            .await?;
            wake(&ctx, &id);
            Ok(info)
        },
    );
    r.add(
        "plugins.logs",
        s,
        "Read the log of a plugin since the launcher started, refused requests included.",
        |ctx, p: PluginId| async move {
            let plugins = ctx.ext::<Plugins>();
            let lines = plugins.logs.lock().get(&p.id).map(|l| l.lines()).unwrap_or_default();
            let memory = match plugins.get(&p.id) {
                Some(h) => h.memory().await,
                None => None,
            };
            Ok(PluginLogs { lines, memory })
        },
    );
    r.add("plugins.settings", s, "Read the settings a plugin declares, and change some.", |ctx, p: SettingsParams| async move {
        fsx::blocking(move || set_settings(&ctx, p)).await
    });
    r.add("plugins.runCommand", s, "Run a command of a plugin.", |ctx, p: CommandParams| async move {
        let result = ensure(&ctx, &p.id).await?.invoke(json!({ "kind": "command", "id": p.command, "params": p.args })).await?;
        Ok(PluginResult { result })
    });
    r.add("plugins.panel", s, "Ask a plugin to describe one of its panels.", |ctx, p: PanelParams| async move {
        view(&ctx, &p.id, &p.panel, "render", json!({ "context": { "instance": p.instance } })).await
    });
    r.add(
        "plugins.panelEvent",
        s,
        "Tell a plugin that an element of its panel was used, and get the new panel.",
        |ctx, p: PanelEventParams| async move {
            let params = json!({ "context": { "instance": p.instance }, "event": { "action": p.action, "value": p.value } });
            view(&ctx, &p.id, &p.panel, "event", params).await
        },
    );
    r.add("plugins.source", s, "Ask a content or server source of a plugin.", |ctx, p: SourceParams| async move {
        Ok(PluginResult { result: source_call(&ctx, &p.id, &p.source, &p.op, p.params).await? })
    });
    r.add(
        "plugins.contributions",
        s,
        "Commands, panels, sources, crash rules and texts of all active plugins.",
        |ctx, _: NoParams| async move {
            fsx::blocking(move || {
                Ok(store::active(&ctx)
                    .into_iter()
                    .map(|(m, dir)| PluginContribution {
                        crash_rules: rules(&ctx, &m, &dir),
                        locales: m
                            .contributes
                            .locales
                            .iter()
                            .filter_map(|(lang, f)| Some((lang.clone(), fsx::read_json(&dir.join(f)).ok()?)))
                            .collect(),
                        icon: icon(&m),
                        plugin: m.id,
                        name: m.name,
                        contributes: m.contributes,
                    })
                    .collect::<Vec<PluginContribution>>())
            })
            .await
        },
    );
    r.add("plugins.index", s, "Read the community plugin index.", |ctx, p: RefreshParams| async move {
        index::load::<PluginEntry>(&ctx, Kind::Plugins, p.refresh).await
    });
    r.add("plugins.checkUpdates", s, "Look for new versions, and stop plugins that were withdrawn.", |ctx, p: RefreshParams| async move {
        check_updates(ctx, p.refresh).await
    });
    r.add(
        "plugins.update",
        s,
        "Update a plugin from the community index. It stays off when it asks for new permissions.",
        |ctx, p: PluginId| async move {
            let rec = store::record(&ctx, &p.id)?;
            if rec.dev.is_some() {
                return Err(Error::conflict("Linked plugins are updated by changing their folder"));
            }
            let (bytes, sig) = from_index(&ctx, &p.id, None).await?;
            let c = ctx.clone();
            let info = fsx::blocking(move || {
                let cand = store::open(bytes, sig)?;
                if let Ok((m, _)) = store::installed(&c, &p.id, &rec)
                    && !version_cmp(&cand.manifest.version, &m.version).is_gt()
                {
                    return Err(Error::conflict(format!("\"{}\" is up to date", m.name)));
                }
                let asked = cand.manifest.permissions.ids();
                let approved = rec.approved.intersection(&asked).cloned().collect();
                let id = install(&c, cand, approved, BTreeSet::new(), rec.enabled)?;
                info_of(&c, &id)
            })
            .await?;
            wake(&ctx, &info.id);
            Ok(info)
        },
    );
}
