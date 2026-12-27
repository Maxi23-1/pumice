//! playit.gg, a tunnel service for games.
//!
//! Its terms (§3.4) forbid to bundle or resell the service, so nothing of it comes with Pumice.
//! After the user agrees, the official agent is downloaded from its GitHub release and tied to the
//! user's own account. Tunnels are made on playit's website: the agent has no documented way.
//! Written against agent 2.1.1, IPC version 3.

use super::{Active, TunnelAction, TunnelPhase};
use crate::job;
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub const VERSION: &str = "2.1.1";
const RELEASE: &str = "https://github.com/playit-cloud/playit-agent/releases/download/v2.1.1";
const API: &str = "https://api.playit.gg";
const SECRET: &str = "playit.agent";
const CLAIM_LIMIT: Duration = Duration::from_secs(15 * 60);

/// File, size and SHA-256, copied from the digests that GitHub publishes with the release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Agent {
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub fn agent(os: &str, arch: &str) -> Option<Agent> {
    let a = |file, size, sha256| Some(Agent { file, size, sha256 });
    match (os, arch) {
        // There is no build for Windows on ARM, which runs this one by translation.
        ("windows", "x86_64" | "aarch64") => {
            a("playitd-windows-x86_64-signed.exe", 7_911_008, "7b39d362b045b929e93c52a389172bfc0f323c4e0578255854391a9478d0b636")
        }
        ("windows", "x86") => {
            a("playitd-windows-x86-signed.exe", 6_021_728, "958bd822893f122de645c238a2e0fffa9917ab276f2df18e443b6ea4d28b206c")
        }
        // On Linux the file called `playit` is the daemon.
        ("linux", "x86_64") => a("playit-linux-amd64", 9_012_384, "b7ec3d5894257881b47b0955f67c5e23961338c934e5fdbbabfe44ad9330eb09"),
        ("linux", "aarch64") => a("playit-linux-aarch64", 9_486_352, "99e3ad83e8c84976be530cd16f08edf952319cb4f3a3e84d2a2117e689c6373f"),
        ("macos", _) => a("playit-macos-universal.tar.gz", 11_337_649, "14191c18c754abd67c5ab3cfa25215f8a1c0d847c9e6cfdb6ff65cc97d557e01"),
        _ => None,
    }
}

pub fn supported() -> bool {
    agent(std::env::consts::OS, std::env::consts::ARCH).is_some()
}

fn home(ctx: &App) -> PathBuf {
    ctx.paths.root().join("tools/playit")
}

pub fn download_of(a: &Agent, base: &str, dir: &Path) -> Download {
    Download::new(format!("{base}/{}", a.file), dir.join(a.file)).size(a.size).hash(Hash::Sha256(a.sha256.into())).executable(true)
}

/// The agent on disk, checked against the known digest every time before it runs.
async fn ensure(ctx: &Ctx, task: &TaskCtx) -> Result<PathBuf> {
    let a = agent(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| Error::unsupported("playit.gg has no agent for this computer"))?;
    let dir = home(ctx).join(VERSION);
    let d = download_of(&a, RELEASE, &dir);
    task.stage(text!("tunnels.stage.download", "Downloading the playit agent {version} from its GitHub release", version = VERSION));
    ctx.net.fetch_all_with(vec![d.clone()], task, true).await?;
    if !a.file.ends_with(".tar.gz") {
        return Ok(d.dest);
    }
    fsx::blocking(move || {
        let out = dir.join("unpacked");
        fsx::remove_all(&out)?;
        pumice_game::java::download::untar_gz(&d.dest, &out)?;
        let found =
            walkdir::WalkDir::new(&out).into_iter().flatten().find(|e| e.file_name() == "playitd").map(walkdir::DirEntry::into_path);
        found.ok_or_else(|| Error::external("The download from playit does not hold its agent"))
    })
    .await
}

// ---------------------------------------------------------------- account

/// Answers of the web API: `{"status": "success", "data": ...}`.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Success(Value),
    Fail(String),
}

pub fn read_answer(text: &str) -> Result<Answer> {
    let v: Value = serde_json::from_str(text).map_err(|_| Error::external("playit.gg sent an answer that cannot be read"))?;
    let words = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_string).chars().take(200).collect::<String>();
    match v["status"].as_str() {
        Some("success") => Ok(Answer::Success(v["data"].clone())),
        Some("fail") => Ok(Answer::Fail(words(&v["data"]))),
        _ => Err(Error::external(format!("playit.gg reported a problem: {}", words(&v["data"])))),
    }
}

async fn call(ctx: &Ctx, path: &str, body: Value, key: Option<&str>) -> Result<Answer> {
    let mut r = ctx.net.client().post(format!("{API}{path}")).json(&body).timeout(Duration::from_secs(20));
    if let Some(k) = key {
        r = r.header("Authorization", format!("Agent-Key {k}"));
    }
    // Problems come with an error status and still explain themselves in the body.
    let r = r.send().await?;
    if r.status().as_u16() == 429 {
        return Ok(Answer::Fail("TooManyRequests".into()));
    }
    read_answer(&r.text().await?)
}

/// What the form on their page asks for, so that nobody has to fill it in.
fn new_tunnel(port: u16) -> Value {
    json!({
        "name": "Minecraft (Pumice)",
        "tunnel_type": "minecraft-java",
        "port_type": "tcp",
        "port_count": 1,
        "origin": { "type": "default", "data": { "local_ip": "127.0.0.1", "local_port": port } },
        "enabled": true,
        "alloc": null,
        "firewall_id": null,
        "proxy_protocol": null,
    })
}

/// Make the tunnel for a port. Without luck the user is shown how to do it on the page.
async fn create_tunnel(ctx: &Ctx, key: &str, port: u16) {
    match call(ctx, "/tunnels/create", new_tunnel(port), Some(key)).await {
        Ok(Answer::Success(_)) => {}
        Ok(Answer::Fail(why)) => tracing::info!("playit.gg did not make a tunnel: {why}"),
        Err(e) => tracing::info!("playit.gg did not make a tunnel: {e}"),
    }
}

/// Let the user tie an agent to their account in the browser, and receive its key.
async fn claim(ctx: &Ctx, active: &Active, task: &TaskCtx) -> Result<String> {
    // Five random bytes, as the official program uses.
    let code = hex::encode(&uuid::Uuid::new_v4().as_bytes()[..5]);
    active.set(ctx, |i| {
        i.phase = TunnelPhase::WaitingForUser;
        i.action = Some(TunnelAction {
            label: text!("tunnels.playit.claim", "Approve Pumice on playit.gg"),
            url: format!("https://playit.gg/claim/{code}"),
        });
    });
    task.stage(text!("tunnels.stage.claim", "Waiting for you to approve it on playit.gg"));
    let setup = json!({ "code": code, "agent_type": "self-managed", "version": format!("pumice {}", pumice_base::VERSION) });
    let wait = async {
        loop {
            match call(ctx, "/claim/setup", setup.clone(), None).await {
                Ok(Answer::Success(v)) if v == "UserAccepted" => break,
                Ok(Answer::Success(v)) if v == "UserRejected" => return Err(Error::denied("You did not approve Pumice on playit.gg")),
                Ok(Answer::Fail(why)) if why.contains("CodeExpired") => return Err(Error::denied("The link expired").hint("Try again.")),
                Err(e) if e.code != ErrorCode::Network => return Err(e),
                _ => {}
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        loop {
            match call(ctx, "/claim/exchange", json!({ "code": code }), None).await? {
                Answer::Success(v) => {
                    return v["secret_key"].as_str().map(str::to_string).ok_or_else(|| Error::external("playit.gg did not send a key"));
                }
                Answer::Fail(_) => tokio::time::sleep(Duration::from_secs(2)).await,
            }
        }
    };
    let key = tokio::time::timeout(CLAIM_LIMIT, wait)
        .await
        .map_err(|_| Error::denied("Nobody approved the link in time").hint("Try again."))??;
    pumice_accounts::secrets::put(ctx, SECRET, key.clone().into()).await?;
    active.set(ctx, |i| {
        i.phase = TunnelPhase::Connecting;
        i.action = None;
    });
    Ok(key)
}

/// Forget the account and remove the agent.
pub async fn forget(ctx: &Ctx) -> Result<()> {
    pumice_accounts::secrets::delete(ctx, SECRET).await?;
    let dir = home(ctx);
    fsx::blocking(move || fsx::remove_all(&dir)).await
}

// ---------------------------------------------------------------- the agent

#[derive(Debug, Clone, PartialEq)]
pub struct AgentTunnel {
    pub address: String,
    pub port: Option<u16>,
    /// Why it does not work, when it does not.
    pub disabled: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Starting,
    Running {
        tunnels: Vec<AgentTunnel>,
        login: Option<String>,
    },
    /// The key is not valid, for example because the agent was removed on the website.
    BadKey,
    OverLimit(String),
    Failed(String),
    Traffic {
        received: u64,
        sent: u64,
        open: u32,
    },
}

/// Read one line of the agent. A subscription answers with the whole state, then sends changes.
pub fn read_message(line: &str) -> Vec<Update> {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return vec![] };
    let data = &v["data"];
    match v["message_kind"].as_str() {
        Some("response") => {
            let r = &data["response"];
            match r["type"].as_str() {
                Some("subscribe") => {
                    let s = &r["data"]["snapshot"];
                    [lifecycle(&s["lifecycle"]), stats(&s["stats"])].into_iter().flatten().collect()
                }
                Some("error") => vec![Update::Failed(message(&r["data"]))],
                _ => vec![],
            }
        }
        Some("event") => {
            let e = &data["event"];
            match e["type"].as_str() {
                Some("lifecycle") => lifecycle(&e["data"]).into_iter().collect(),
                Some("stats") => stats(&e["data"]).into_iter().collect(),
                _ => vec![],
            }
        }
        _ => vec![],
    }
}

fn message(v: &Value) -> String {
    v["message"].as_str().unwrap_or("unknown problem").chars().take(300).collect()
}

fn lifecycle(v: &Value) -> Option<Update> {
    let d = &v["data"];
    Some(match v["state"].as_str()? {
        "running" => Update::Running {
            tunnels: d["tunnels"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|t| AgentTunnel {
                    address: t["display_address"].as_str().unwrap_or_default().to_string(),
                    port: t["destination"].as_str().and_then(|a| a.rsplit(':').next()?.parse().ok()),
                    disabled: t["is_disabled"]
                        .as_bool()
                        .unwrap_or(false)
                        .then(|| t["disabled_reason"].as_str().unwrap_or("disabled").to_string()),
                })
                .collect(),
            login: d["login_link"].as_str().filter(|l| l.starts_with("https://playit.gg/")).map(str::to_string),
        },
        "waiting_for_secret" | "has_invalid_secret" => Update::BadKey,
        "disabled_over_limit" => Update::OverLimit(message(d)),
        "error" => Update::Failed(message(d)),
        _ => Update::Starting,
    })
}

fn stats(v: &Value) -> Option<Update> {
    Some(Update::Traffic {
        received: v["bytes_in"].as_u64()?,
        sent: v["bytes_out"].as_u64()?,
        open: v["active_tcp"].as_u64().unwrap_or(0) as u32,
    })
}

/// The key goes through a file, because program arguments can be read by every other program.
async fn write_key(file: &Path, key: &str) -> Result<()> {
    let (file, key) = (file.to_path_buf(), key.to_string());
    fsx::blocking(move || {
        if let Some(p) = file.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        use std::io::Write;
        o.open(&file)?.write_all(key.as_bytes())?;
        Ok(())
    })
    .await
}

pub async fn run(ctx: &Ctx, active: &Arc<Active>, task: &TaskCtx) -> Result<()> {
    let program = ensure(ctx, task).await?;
    // A key can stop working once; the second time something else is wrong.
    for attempt in 0..2 {
        let key = match pumice_accounts::secrets::get(ctx, SECRET).await? {
            Some(k) => k.into_inner(),
            None => claim(ctx, active, task).await?,
        };
        if session(ctx, active, &program, &key, task).await? {
            return Ok(());
        }
        if attempt == 0 {
            pumice_accounts::secrets::delete(ctx, SECRET).await?;
        }
    }
    Err(Error::auth("playit.gg does not accept the key of this computer").hint("Try again later."))
}

/// Run the agent until the tunnel is closed. `false` when the key is not valid.
async fn session(ctx: &Ctx, active: &Arc<Active>, program: &Path, key: &str, task: &TaskCtx) -> Result<bool> {
    let dir = ctx.paths.tmp().join(format!("playit-{}", uuid::Uuid::new_v4()));
    let file = dir.join("key");
    write_key(&file, key).await?;
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(["--ipc", "stdio", "--secret-path"]).arg(&file).arg("--log-path").arg(dir.join("agent.log")).current_dir(&dir);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    job::prepare(&mut cmd);
    job::die_with_parent(&mut cmd);
    let result = async {
        let mut child = cmd.spawn().ctx("Starting the playit agent")?;
        let _job = job::contain(&child);
        let mut input = child.stdin.take().ctx("The playit agent has no input")?;
        let mut lines = BufReader::new(child.stdout.take().ctx("The playit agent has no output")?).lines();
        input.write_all(b"{\"ipc_version\":3,\"request_id\":1,\"request\":{\"type\":\"subscribe\"}}\n").await?;
        task.stage(text!("tunnels.stage.connecting", "Connecting"));
        let mut asked = false;
        let outcome = loop {
            let Some(line) = lines.next_line().await? else {
                break Err(Error::external("The playit agent stopped unexpectedly")
                    .hint("Try again. An antivirus program can also be the reason."));
            };
            for u in read_message(&line) {
                match u {
                    Update::BadKey => return Ok(false),
                    Update::OverLimit(why) => return Err(Error::external(format!("Your playit.gg account has reached its limit: {why}"))),
                    Update::Failed(why) => return Err(Error::external(format!("The playit agent reported a problem: {why}"))),
                    Update::Starting => {}
                    Update::Running { tunnels, login } => {
                        // The agent holds the key in memory now.
                        let _ = tokio::fs::remove_file(&file).await;
                        if !asked && !tunnels.iter().any(|t| t.port == Some(active.port)) {
                            asked = true;
                            create_tunnel(ctx, key, active.port).await;
                        }
                        show(ctx, active, task, &tunnels, login);
                    }
                    Update::Traffic { received, sent, open } => active.traffic(ctx, received, sent, u64::from(open)),
                }
            }
        };
        // Closing its input stops the agent.
        drop(input);
        outcome
    }
    .await;
    let _ = fsx::blocking(move || fsx::remove_all(&dir)).await;
    result
}

fn show(ctx: &Ctx, active: &Active, task: &TaskCtx, tunnels: &[AgentTunnel], login: Option<String>) {
    let port = active.port;
    let mine = tunnels.iter().find(|t| t.port == Some(port));
    active.set(ctx, |i| match mine {
        Some(AgentTunnel { address, disabled: None, .. }) => {
            i.phase = TunnelPhase::Online;
            i.address = Some(address.clone());
            i.action = None;
            i.note = None;
        }
        other => {
            i.phase = TunnelPhase::WaitingForUser;
            i.address = None;
            i.action = Some(TunnelAction {
                label: text!("tunnels.playit.manage", "Open playit.gg"),
                url: login.unwrap_or_else(|| "https://playit.gg/account/tunnels".into()),
            });
            i.note = Some(match other.and_then(|t| t.disabled.as_deref()) {
                Some(why) => text!("tunnels.playit.disabled", "playit.gg switched this tunnel off: {reason}", reason = why),
                None => text!(
                    "tunnels.playit.create",
                    "Add a tunnel on playit.gg: type \"Minecraft Java\", local port {port}. It appears here by itself.",
                    port = port
                ),
            });
        }
    });
    if mine.is_none() {
        task.stage(text!("tunnels.stage.create", "Waiting for a tunnel on playit.gg for port {port}", port = port));
    }
}
