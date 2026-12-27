//! Horizon, the unofficial community rewrite of the game in Rust. Experimental.
//!
//! The project documents a Launch API for launchers like this one; everything here follows it.
//! Its conditions: only for people signed in with an account that owns Minecraft: Java Edition,
//! and the game's own files are prepared from the player's copy. Kept in one file, so that it can
//! be removed without touching anything else.

use crate::install;
use crate::java::{self, Need};
use crate::launch::session::Session;
use crate::launch::{Extra, LaunchRequest};
use crate::platform::{Arch, Os, Platform};
use pumice_accounts::LaunchAccount;
use pumice_base::events::QuickPlay;
use pumice_base::instance::InstallState;
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncBufReadExt;

const RELEASE: &str = "https://github.com/horizon-rust/horizon/releases/download/nightly";
const SOURCE: &str = "https://github.com/horizon-rust/horizon";
/// The interface line this code was written for. Within it, newer builds only add things.
const API_LINE: &str = "0.1.";
/// `release-keys.txt` of the project, 2026-12-06. A build signed by neither is refused.
const KEYS: [&str; 2] = ["MU4oiIQcCxkZvbwSjjXs7SySCuM6ywRQ3nGaJYZG0gw=", "m++JJAsVOqwwVfOArWR4yvwctB7mxJbeapvFs2ZcUfw="];

/// An installed build. The folder name is the start of the archive's checksum.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Build {
    pub id: String,
    /// Version Horizon gives itself.
    pub version: String,
    /// The Minecraft version it plays. Nobody else can choose it.
    pub minecraft: String,
    pub java_major: u32,
    pub launch_api: String,
    pub installed_at: i64,
    /// Options the game accepts. Any other one makes it refuse to start.
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub prepare_options: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Installed {
    current: Option<Build>,
    /// The project deletes builds after a week. Keeping the last one is the only way back.
    previous: Option<Build>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonStatus {
    /// There is a build for this computer.
    pub supported: bool,
    pub reason: Option<Text>,
    pub installed: Option<Build>,
    /// The game files were converted for the installed build.
    pub prepared: bool,
    /// Checksum id of the newest build. `null` when it was not asked for or is unknown.
    pub latest: Option<String>,
    pub update_available: bool,
    pub source: String,
    pub notice: Text,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonStatusParams {
    /// Also ask GitHub for the newest build.
    #[serde(default)]
    pub check: bool,
}

fn root(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("horizon")
}

fn installed(ctx: &Ctx) -> Installed {
    fsx::read_json_opt(&root(ctx).join("installed.json")).ok().flatten().unwrap_or_default()
}

fn current(ctx: &Ctx) -> Option<Build> {
    installed(ctx).current.filter(|b| program(ctx, b, "horizon-client").is_file())
}

fn program(ctx: &Ctx, b: &Build, name: &str) -> PathBuf {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    root(ctx).join("builds").join(&b.id).join(exe)
}

fn prepared_dir(ctx: &Ctx) -> PathBuf {
    root(ctx).join("prepared")
}

fn asset(p: &Platform) -> Option<&'static str> {
    Some(match (p.os, p.arch) {
        (Os::Windows, Arch::X64) => "horizon-windows-x64.zip",
        (Os::Windows, Arch::Arm64) => "horizon-windows-arm64.zip",
        (Os::Macos, Arch::Arm64) => "horizon-macos-arm64.zip",
        (Os::Macos, Arch::X64) => "horizon-macos-x64.zip",
        (Os::Linux, Arch::X64) if p.musl => "horizon-linux-musl-x86_64.tar.gz",
        (Os::Linux, Arch::X64) => "horizon-linux-x86_64.tar.gz",
        _ => return None,
    })
}

fn supported() -> Result<&'static str> {
    let p = Platform::current();
    asset(p).ok_or_else(|| Error::unsupported(format!("Horizon has no build for this computer ({})", p.id())))
}

/// Check the signature of the checksum list, then find the checksum of one archive in it.
fn checksum(sums: &str, signatures: &str, keys: &[&str], file: &str) -> Result<String> {
    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
    use base64::{Engine, engine::general_purpose::STANDARD};
    // The first line keeps an old signed list from being passed off as this release.
    let message = [b"horizon release nightly\n".as_slice(), sums.as_bytes()].concat();
    let genuine = signatures.lines().filter_map(|l| STANDARD.decode(l.trim()).ok()).any(|sig| {
        keys.iter().filter_map(|k| STANDARD.decode(k).ok()).any(|k| UnparsedPublicKey::new(&ED25519, k).verify(&message, &sig).is_ok())
    });
    if !genuine {
        return Err(Error::corrupt("The signature of the Horizon build is not valid, so it was not installed")
            .hint("Try again later. If it stays like this, Pumice may need an update."));
    }
    sums.lines()
        .find_map(|l| {
            let (hash, name) = l.split_once(char::is_whitespace)?;
            (name.trim().trim_start_matches('*') == file && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| hash.to_ascii_lowercase())
        })
        .ok_or_else(|| Error::unsupported("The newest Horizon build has no version for this computer").hint("Try again tomorrow."))
}

async fn latest(ctx: &Ctx, file: &str) -> Result<String> {
    let (sums, signatures) = futures_util::try_join!(async { ctx.net.get_text(&format!("{RELEASE}/SHA256SUMS")).await }, async {
        ctx.net.get_text(&format!("{RELEASE}/SHA256SUMS.sig")).await
    },)
    .ctx("Looking for the newest Horizon build")?;
    checksum(&sums, &signatures, &KEYS, file)
}

#[derive(Deserialize)]
struct ClientApi {
    launch_api: String,
    horizon: String,
    options: Vec<ApiOption>,
}
#[derive(Deserialize)]
struct PrepareApi {
    launch_api: String,
    minecraft: String,
    java_major: u32,
    options: Vec<ApiOption>,
}
#[derive(Deserialize)]
struct ApiOption {
    name: String,
}

async fn ask<T: serde::de::DeserializeOwned>(program: &Path) -> Result<T> {
    let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut cmd = std::process::Command::new(program);
    cmd.arg("--launch-api")
        .current_dir(program.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    let child = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::external(format!("{name} does not start on this computer: {e}")))?;
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| Error::external(format!("{name} did not answer")))??;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or_default().to_string();
        return Err(Error::unsupported(format!("{name} does not work on this computer: {why}")));
    }
    serde_json::from_slice(&out.stdout).ctx("Reading what Horizon supports")
}

/// Download, verify and unpack the newest build. Returns it, without making it the current one.
async fn fetch_build(ctx: &Ctx, task: &TaskCtx) -> Result<Build> {
    let file = supported()?;
    task.stage(text!("horizon.stage.check", "Looking for the newest Horizon build"));
    let hash = latest(ctx, file).await?;
    let id = hash[..16].to_string();
    if let Some(b) = current(ctx).filter(|b| b.id == id) {
        return Ok(b);
    }
    task.stage(text!("horizon.stage.download", "Downloading Horizon"));
    let archive = ctx.paths.cache().join("horizon").join(format!("{id}-{file}"));
    let d = Download::new(format!("{RELEASE}/{file}"), &archive).hash(Hash::Sha256(hash));
    ctx.net.fetch_all(vec![d], &task.phase(0.0, 0.2)).await.map_err(|e| match e.code {
        // The list and the archive are replaced one after the other, several times a day.
        ErrorCode::Corrupt => e.hint("A newer build may be appearing right now. Try again in some minutes."),
        _ => e,
    })?;
    task.stage(text!("horizon.stage.unpack", "Unpacking Horizon"));
    let builds = root(ctx).join("builds");
    let (staging, target) = (builds.join(format!(".staging-{id}")), builds.join(&id));
    let (a, t) = (archive.clone(), target.clone());
    fsx::blocking(move || {
        fsx::remove_all(&staging)?;
        std::fs::create_dir_all(&staging)?;
        if a.extension().is_some_and(|e| e == "zip") {
            zipx::extract_all(&mut zipx::open(&a)?, &staging)?;
        } else {
            java::download::untar_gz(&a, &staging)?;
        }
        let client = if cfg!(windows) { "horizon-client.exe" } else { "horizon-client" };
        let home = walkdir(&staging, 3).into_iter().find(|d| d.join(client).is_file()).ctx("The Horizon archive contains no game")?;
        #[cfg(unix)]
        for name in ["horizon-client", "horizon-prepare"] {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(home.join(name), std::fs::Permissions::from_mode(0o755));
        }
        fsx::remove_all(&t)?;
        fsx::rename_retry(&home, &t)?;
        fsx::remove_all(&staging)?;
        let _ = std::fs::remove_file(&a);
        Ok(())
    })
    .await?;
    let exe = |n: &str| target.join(if cfg!(windows) { format!("{n}.exe") } else { n.to_string() });
    let (client_exe, prepare_exe) = (exe("horizon-client"), exe("horizon-prepare"));
    let (client, prepare) = futures_util::try_join!(ask::<ClientApi>(&client_exe), ask::<PrepareApi>(&prepare_exe))?;
    if !client.launch_api.starts_with(API_LINE) || !prepare.launch_api.starts_with(API_LINE) {
        return Err(Error::unsupported(format!("This Horizon build uses a newer interface ({}) than Pumice knows", client.launch_api))
            .hint("Update Pumice."));
    }
    let names = |v: Vec<ApiOption>| v.into_iter().map(|o| o.name).collect();
    Ok(Build {
        id,
        version: client.horizon,
        minecraft: prepare.minecraft,
        java_major: prepare.java_major,
        launch_api: client.launch_api,
        installed_at: now_ms(),
        options: names(client.options),
        prepare_options: names(prepare.options),
    })
}

/// Folders up to a depth, the start included.
fn walkdir(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = vec![dir.to_path_buf()];
    if depth > 0 {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
            out.extend(walkdir(&e.path(), depth - 1));
        }
    }
    out
}

/// Convert the player's game files for a build. Takes some minutes the first time.
async fn prepare(ctx: &Ctx, b: &Build, task: &TaskCtx) -> Result<()> {
    let plan = install::vanilla_files(ctx, &b.minecraft, &root(ctx).join("work"), &task.phase(0.0, 0.5)).await?;
    let version = crate::meta::version_json(ctx, &b.minecraft).await?;
    let server = version.downloads.as_ref().and_then(|d| d.get("server")).ctx("This Minecraft version has no server file")?;
    let server_jar = root(ctx).join(format!("server-{}.jar", b.minecraft));
    let d = Download::new(&server.url, &server_jar).size(server.size).hash(server.sha1.clone().map(Hash::Sha1));
    task.stage(text!("horizon.stage.server", "Downloading the server file that Horizon needs"));
    ctx.net.fetch_all(vec![d], &task.phase(0.5, 0.6)).await?;
    let runtime = java::ensure_for(ctx, Need::new(b.java_major), &task.phase(0.6, 0.65)).await?;
    let java_home = runtime.path.parent().and_then(Path::parent).ctx("Finding the Java folder")?.to_path_buf();
    let client_jar = ctx.paths.meta().join(&plan.client_jar().ctx("Finding the game")?.path);

    let mut cmd = std::process::Command::new(program(ctx, b, "horizon-prepare"));
    cmd.arg("--prepare");
    let pairs = [
        ("--version-json", crate::meta::version_file(ctx, &b.minecraft)?),
        ("--client-jar", client_jar),
        ("--libraries-dir", ctx.paths.libraries()),
        ("--assets-dir", ctx.paths.assets()),
        ("--server-jar", server_jar),
        ("--java-home", java_home),
        ("--output", prepared_dir(ctx)),
    ];
    for (name, value) in pairs {
        if !b.prepare_options.iter().any(|o| o == name) {
            return Err(Error::unsupported(format!("This Horizon build does not support {name}")).hint("Update Pumice."));
        }
        cmd.arg(name).arg(value);
    }
    cmd.args(["--complete", "--progress", "json"]).current_dir(root(ctx).join("builds").join(&b.id));
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    task.stage(text!("horizon.stage.prepare", "Preparing the game files for Horizon"));
    follow_prepare(cmd, &task.phase(0.65, 1.0)).await
}

async fn follow_prepare(cmd: std::process::Command, task: &TaskCtx) -> Result<()> {
    let mut child = tokio::process::Command::from(cmd).kill_on_drop(true).spawn().ctx("Starting the preparation")?;
    let stderr = child.stderr.take();
    let errors = tokio::spawn(async move {
        let mut last = String::new();
        if let Some(e) = stderr {
            let mut lines = tokio::io::BufReader::new(e).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if !l.trim().is_empty() {
                    last = l;
                }
            }
        }
        last
    });
    let mut lines = tokio::io::BufReader::new(child.stdout.take().ctx("Reading the preparation")?).lines();
    task.total(1000, pumice_base::tasks::Unit::None);
    let mut done = 0;
    let mut failure = None;
    loop {
        let line = tokio::select! {
            l = lines.next_line() => l?,
            _ = task.cancelled() => {
                let _ = child.kill().await;
                return Err(Error::cancelled());
            }
        };
        let Some(line) = line else { break };
        // Unknown lines and keys are allowed by the interface.
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(f) = v["fraction"].as_f64() {
            let now = (f.clamp(0.0, 1.0) * 1000.0) as u64;
            task.advance(now.saturating_sub(done));
            done = done.max(now);
        }
        if let Some(m) = v["message"].as_str() {
            tracing::debug!("horizon-prepare: {m}");
        }
        if let Some(e) = v["error"].as_str() {
            failure = Some(e.to_string());
        }
    }
    let status = child.wait().await?;
    if status.success() && failure.is_none() {
        return Ok(());
    }
    let last = errors.await.unwrap_or_default();
    Err(Error::external(format!("Horizon could not prepare the game files: {}", failure.unwrap_or(last))))
}

/// Fast check that the converted files belong to this build.
async fn is_prepared(ctx: &Ctx, b: &Build) -> Result<bool> {
    let dir = prepared_dir(ctx);
    if !dir.is_dir() {
        return Ok(false);
    }
    let mut cmd = std::process::Command::new(program(ctx, b, "horizon-prepare"));
    cmd.arg("--check").arg("--output").arg(dir).current_dir(root(ctx).join("builds").join(&b.id));
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    Ok(tokio::process::Command::from(cmd).status().await?.success())
}

/// The owner check that Horizon asks launchers to make before every step.
fn owner(a: &LaunchAccount) -> Result<()> {
    if a.user_type == "msa" {
        return Ok(());
    }
    Err(Error::auth("Horizon can only be used with a Microsoft account that owns Minecraft: Java Edition")
        .hint("Sign in with Microsoft and choose that account."))
}

/// Install or update, prepare, and switch to the new build only after both worked.
async fn set_up(ctx: &Ctx, update: bool, task: &TaskCtx) -> Result<Build> {
    let b = match current(ctx).filter(|_| !update) {
        Some(b) => b,
        None => fetch_build(ctx, &task.phase(0.0, 0.3)).await?,
    };
    if !is_prepared(ctx, &b).await? {
        prepare(ctx, &b, &task.phase(0.3, 1.0)).await?;
    }
    let (c, new) = (ctx.clone(), b.clone());
    fsx::blocking(move || {
        let old = installed(&c);
        if old.current.as_ref().is_some_and(|o| o.id == new.id) {
            return Ok(());
        }
        let next = Installed { current: Some(new), previous: old.current };
        fsx::write_json(&root(&c).join("installed.json"), &next)?;
        let keep: Vec<String> = [&next.current, &next.previous].into_iter().flatten().map(|b| b.id.clone()).collect();
        for e in std::fs::read_dir(root(&c).join("builds")).into_iter().flatten().flatten() {
            if !keep.contains(&e.file_name().to_string_lossy().into_owned()) {
                let _ = fsx::remove_all(&e.path());
            }
        }
        Ok(())
    })
    .await?;
    Ok(b)
}

/// Bring a Horizon instance to the installed build.
pub async fn install_instance(ctx: &Ctx, inst: &Instance, task: &TaskCtx) -> Result<()> {
    supported()?;
    owner(&pumice_accounts::for_launch(ctx, inst.overrides.account.as_deref()).await?)?;
    ctx.instances.update(&inst.id, |i| i.state = InstallState::Installing)?;
    let r = set_up(ctx, false, task).await;
    ctx.instances.update(&inst.id, |i| match &r {
        Ok(b) => {
            i.mc_version = b.minecraft.clone();
            i.loader = None;
            i.state = InstallState::Ready;
        }
        Err(_) => i.state = InstallState::Broken,
    })?;
    r.map(|_| ())
}

/// The version for a new instance. Before the first install only the newest release is a good
/// guess; the install corrects it.
pub async fn minecraft_version(ctx: &Ctx) -> Result<String> {
    supported()?;
    match current(ctx) {
        Some(b) => Ok(b.minecraft),
        None => Ok(crate::meta::manifest(ctx).await?.latest.release.clone()),
    }
}

/// Start the game. Called by `launch::launch`, which owns the session.
pub async fn start(ctx: &Ctx, inst: &Arc<Instance>, req: &LaunchRequest, account: Option<LaunchAccount>, s: &Arc<Session>) -> Result<()> {
    supported()?;
    let wanted = req.account.clone().or(inst.overrides.account.clone());
    let account = match account {
        Some(a) => a,
        None => pumice_accounts::for_launch(ctx, wanted.as_deref()).await?,
    };
    owner(&account)?;
    let ready = match current(ctx) {
        Some(b) => is_prepared(ctx, &b).await?.then_some(b),
        None => None,
    };
    let b = match ready {
        Some(b) => b,
        None => {
            let spec = TaskSpec::new("instance.install", text!("task.game.create", "Install {name}", name = inst.name)).subject(&inst.id);
            let i = inst.clone();
            let task = ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { install_instance(&ctx, &i, &t).await });
            ctx.tasks.wait_ok(&task.id).await?;
            current(ctx).ctx("The installation did not finish")?
        }
    };
    s.set_account(ctx, &account);
    let (args, session) = command(ctx, inst, &b, req, &account);
    if req.dry_run {
        return Ok(());
    }
    let game_dir = ctx.paths.game_dir(&inst.id);
    std::fs::create_dir_all(&game_dir)?;
    let mut cmd = std::process::Command::new(program(ctx, &b, "horizon-client"));
    cmd.args(args).current_dir(&game_dir);
    let priority = inst.overrides.high_priority.unwrap_or(ctx.settings.get().game.high_priority);
    crate::launch::run(ctx, s, cmd, Extra { input: Some(session), priority, ..Extra::default() }).await
}

/// Arguments, and the session that goes to standard input. Only options the build knows are passed.
fn command(ctx: &Ctx, inst: &Instance, b: &Build, req: &LaunchRequest, a: &LaunchAccount) -> (Vec<String>, Vec<u8>) {
    let show = |p: PathBuf| p.to_string_lossy().into_owned();
    let g = &ctx.settings.get().game;
    let o = &inst.overrides;
    let game_dir = show(ctx.paths.game_dir(&inst.id));
    let mut out: Vec<String> = vec![];
    let mut add = |name: &str, value: Option<String>| {
        if b.options.iter().any(|o| o == name) {
            out.push(name.into());
            out.extend(value);
        }
    };
    add("--resources", Some(show(prepared_dir(ctx))));
    add("--game-dir", Some(game_dir.clone()));
    add("--home", Some(game_dir));
    if o.fullscreen.unwrap_or(g.fullscreen) {
        add("--fullscreen", None);
    } else {
        add("--width", Some(o.width.unwrap_or(g.width).to_string()));
        add("--height", Some(o.height.unwrap_or(g.height).to_string()));
    }
    match &req.target {
        Some(QuickPlay::World { folder }) => add("--quickPlaySingleplayer", Some(folder.clone())),
        Some(QuickPlay::Server { address }) => add("--quickPlayMultiplayer", Some(address.clone())),
        _ => {}
    }
    add("--session-stdin", None);
    let mut session = json!({ "name": a.name, "uuid": a.uuid, "access_token": a.access_token, "user_type": "msa" });
    if !a.xuid.is_empty() {
        session["xuid"] = json!(a.xuid);
    }
    (out, session.to_string().into_bytes())
}

async fn status(ctx: &Ctx, check: bool) -> Result<HorizonStatus> {
    let file = supported();
    let build = current(ctx);
    let prepared = match &build {
        Some(b) => is_prepared(ctx, b).await.unwrap_or(false),
        None => false,
    };
    let newest = match (&file, check) {
        (Ok(f), true) => Some(latest(ctx, f).await?[..16].to_string()),
        _ => None,
    };
    Ok(HorizonStatus {
        supported: file.is_ok(),
        reason: file.err().map(|_| text!("horizon.unsupported", "Horizon has no build for this computer.")),
        update_available: newest.is_some() && build.as_ref().is_some_and(|b| Some(&b.id) != newest.as_ref()),
        installed: build,
        prepared,
        latest: newest,
        source: SOURCE.into(),
        notice: text!(
            "horizon.notice",
            "Horizon is an unofficial community project, not made by Mojang or Microsoft. It is experimental: Java mods do not work, and it can change or disappear at any time."
        ),
    })
}

fn setup_task(ctx: &Ctx, update: bool) -> TaskInfo {
    let title = if update { text!("task.horizon.update", "Update Horizon") } else { text!("task.horizon.install", "Install Horizon") };
    ctx.tasks.spawn(ctx, TaskSpec::new("horizon.install", title), move |ctx, t| async move {
        supported()?;
        owner(&pumice_accounts::for_launch(&ctx, None).await?)?;
        set_up(&ctx, update, &t).await
    })
}

pub fn register(r: &mut Registry) {
    r.add(
        "horizon.status",
        Scope::Basic,
        "Whether Horizon works on this computer, what is installed and what is new.",
        |ctx, p: HorizonStatusParams| async move { status(&ctx, p.check).await },
    );
    r.add(
        "horizon.install",
        Scope::InstancesWrite,
        "Download Horizon, check its signature and prepare the game files for it.",
        |ctx, _: NoParams| async move { Ok(setup_task(&ctx, false)) },
    );
    r.add(
        "horizon.update",
        Scope::InstancesWrite,
        "Install the newest Horizon build. The previous one is kept.",
        |ctx, _: NoParams| async move { Ok(setup_task(&ctx, true)) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_and_checksums() {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
        use base64::{Engine, engine::general_purpose::STANDARD};
        let pair = Ed25519KeyPair::generate().unwrap();
        let key = STANDARD.encode(pair.public_key().as_ref());
        let sums = format!("{}  horizon-windows-x64.zip\n{}  other.zip\n", "ab".repeat(32), "cd".repeat(32));
        let sign = |head: &str| STANDARD.encode(pair.sign(format!("{head}{sums}").as_bytes()).as_ref());
        let good = format!("bm90IGEgc2lnbmF0dXJl\n{}\n", sign("horizon release nightly\n"));
        assert_eq!(checksum(&sums, &good, &["AAAA", &key], "horizon-windows-x64.zip").unwrap(), "ab".repeat(32));
        assert!(checksum(&sums, &good, &[&key], "missing.zip").is_err());
        assert_eq!(checksum(&sums, &good, &KEYS, "other.zip").unwrap_err().code, ErrorCode::Corrupt, "someone else's key");
        assert!(checksum(&sums, &sign("horizon release nightly-20260101\n"), &[&key], "other.zip").is_err(), "another release");
        assert!(checksum(&sums.replace("ab", "ba"), &good, &[&key], "horizon-windows-x64.zip").is_err());
    }

    /// The real build: signature, download, its own description, and the converted game files. Set
    /// `PUMICE_HOME` to a scratch folder. Skips the account check, so only for owners of the game.
    #[tokio::test]
    #[ignore = "downloads several hundred megabytes"]
    async fn live_download_and_prepare() {
        assert!(std::env::var_os("PUMICE_HOME").is_some(), "set PUMICE_HOME");
        let ctx = App::new(pumice_base::paths::Paths::resolve(None)).unwrap();
        let task = TaskCtx::silent();
        let b = fetch_build(&ctx, &task).await.unwrap();
        for name in ["--resources", "--game-dir", "--session-stdin"] {
            assert!(b.options.iter().any(|o| o == name), "{name} is gone: {b:?}");
        }
        prepare(&ctx, &b, &task).await.unwrap();
        assert!(is_prepared(&ctx, &b).await.unwrap(), "{b:?}");
        fsx::write_json(&root(&ctx).join("live-build.json"), &b).unwrap();
    }

    #[test]
    fn the_token_goes_to_stdin_and_unknown_options_are_left_out() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        let inst = Instance::new("h".into(), "H".into(), "26.4.1".into(), None);
        let b = Build {
            id: "x".into(),
            version: "1".into(),
            minecraft: "26.4.1".into(),
            java_major: 25,
            launch_api: "0.1.1".into(),
            installed_at: 0,
            options: ["--resources", "--game-dir", "--width", "--height", "--session-stdin", "--quickPlaySingleplayer"]
                .map(String::from)
                .into(),
            prepare_options: vec![],
        };
        let mut a = LaunchAccount {
            id: "1".into(),
            name: "Alex".into(),
            uuid: "069a79f4".into(),
            access_token: "SECRET".into(),
            user_type: "msa".into(),
            xuid: "2535".into(),
            client_id: "c".into(),
            offline: false,
        };
        let req = LaunchRequest { instance: "h".into(), target: Some(QuickPlay::World { folder: "W".into() }), ..Default::default() };
        let (args, session) = command(&ctx, &inst, &b, &req, &a);
        assert!(!args.iter().any(|a| a.contains("SECRET") || a == "--home"));
        assert_eq!(args.last().unwrap(), "--session-stdin");
        let v: Value = serde_json::from_slice(&session).unwrap();
        assert_eq!((v["access_token"].as_str(), v["xuid"].as_str()), (Some("SECRET"), Some("2535")));
        assert!(owner(&a).is_ok());
        a.user_type = "legacy".into();
        assert_eq!(owner(&a).unwrap_err().code, ErrorCode::AuthRequired);
    }
}
