//! Builds of the game: which exist, installing them, and which one an instance plays.

use super::tool::{self, Tool};
use super::{Owner, lists, mods, root};
use crate::install;
use crate::java::{self, Need};
use pumice_base::instance::{GameKind, InstallState};
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncBufReadExt;

/// The interface line this code was written for. Within it, newer builds only add things.
const API_LINE: &str = "0.1.";
const NOTES: &str = "https://api.github.com/repos/horizon-rust/horizon/releases/tags";

/// What is known about an installed build. Its own answer to `--launch-api`, mostly.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Record {
    /// The Minecraft version it plays. Nobody else can choose it.
    pub minecraft: String,
    pub java_major: u32,
    pub launch_api: String,
    pub installed_at: i64,
    /// Options the game accepts. Any other one makes it refuse to start.
    pub options: Vec<String>,
    pub prepare_options: Vec<String>,
}

/// One build, as shown to a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonBuild {
    /// Give this to `horizon.choose` and `game.create`.
    pub id: String,
    /// Short name that the project itself uses, for example `0342a42`.
    pub number: String,
    /// Day it came out, as `2026-12-25`.
    pub date: String,
    /// The Minecraft version it plays. Unknown for some old ones.
    pub minecraft: Option<String>,
    pub installed: bool,
    /// It can still be downloaded. The project deletes builds after about a week.
    pub available: bool,
    /// The newest one.
    pub latest: bool,
    /// Bytes to download.
    pub download_size: Option<u64>,
    /// Instances that play it.
    pub used_by: Vec<String>,
}

/// What an instance plays. Stored in its `ext.horizon`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Choice {
    /// Chosen by a person. Without it, the instance follows the newest build.
    pub pin: Option<String>,
    /// The one it plays now.
    pub build: Option<String>,
    /// The one before, kept so that going back needs no download.
    pub previous: Option<String>,
    /// The game together with the mods that were compiled for it.
    pub made: Option<Made>,
    /// Mods that could not be compiled for `build`.
    pub left_out: BTreeMap<String, LeftOut>,
    /// A newer build that was not taken, because these mods do not work with it yet.
    pub held: Option<Held>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Made {
    /// Folder among the builds.
    pub folder: String,
    /// Checksum of each mod in it, by id.
    pub mods: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LeftOut {
    pub sha256: String,
    /// The tool's word for the reason. Empty when nothing at all could be built.
    pub code: String,
    /// What it said, or the other mod that it is about.
    pub why: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Held {
    pub build: String,
    /// Checksums of the mods at that time. With other mods it is tried again.
    pub mods: BTreeMap<String, String>,
    /// Ids of the ones that do not work with it.
    pub because: Vec<String>,
}

pub(super) fn choice(inst: &Instance) -> Choice {
    inst.ext.get("horizon").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

pub(super) fn set_choice(ctx: &Ctx, id: &str, f: impl FnOnce(&mut Choice)) -> Result<Choice> {
    let mut now = Choice::default();
    ctx.instances.update(id, |i| {
        now = choice(i);
        f(&mut now);
        i.ext.insert("horizon".into(), json!(now));
    })?;
    Ok(now)
}

pub(super) fn builds_dir(ctx: &Ctx) -> PathBuf {
    tool::home(ctx).join("versions")
}

pub(super) fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn records_file(ctx: &Ctx) -> PathBuf {
    root(ctx).join("builds.json")
}

fn records(ctx: &Ctx) -> BTreeMap<String, Record> {
    fsx::read_json_opt(&records_file(ctx)).ok().flatten().unwrap_or_default()
}

/// A build that is completely there.
pub(super) fn record(ctx: &Ctx, id: &str) -> Option<Record> {
    let dir = builds_dir(ctx).join(id);
    (is_build_id(id) && dir.join(".installed").is_file() && dir.join(exe("horizon-client")).is_file())
        .then(|| records(ctx).remove(id))
        .flatten()
}

/// `nightly-2026-12-25-0342a42`. Ids come from outside and become folder names.
fn is_build_id(id: &str) -> bool {
    parts(id).is_some()
}

/// Date and number of a build.
fn parts(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix("nightly-")?;
    let (date, number) = (rest.get(..10)?, rest.get(11..)?);
    let digits = date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    let hex = (4..=40).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_hexdigit());
    (digits && hex && rest.as_bytes()[10] == b'-').then_some((date, number))
}

fn archive(r: &lists::Tag) -> Option<&lists::File> {
    let name = super::asset(crate::platform::Platform::current())?;
    r.files.iter().find(|f| f.name == name)
}

/// Every build that exists or is installed, newest first.
pub(super) fn describe(ctx: &Ctx, r: Option<&lists::Releases>) -> Vec<HorizonBuild> {
    let installed = records(ctx);
    let mut used: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for i in ctx.instances.list().iter().filter(|i| i.game == GameKind::Horizon) {
        if let Some(b) = choice(i).build {
            used.entry(b).or_default().push(i.name.clone());
        }
    }
    let make = |id: &str, listed: Option<&lists::Tag>| {
        let (date, number) = parts(id)?;
        let have = installed.get(id).filter(|_| record(ctx, id).is_some());
        let file = listed.and_then(archive);
        Some(HorizonBuild {
            id: id.into(),
            number: number.into(),
            date: date.into(),
            minecraft: listed.and_then(|t| t.minecraft.clone()).or_else(|| have.map(|r| r.minecraft.clone())),
            installed: have.is_some(),
            available: file.is_some(),
            latest: false,
            download_size: file.map(|f| f.size),
            used_by: used.get(id).cloned().unwrap_or_default(),
        })
    };
    let listed: Vec<_> = r.into_iter().flat_map(|r| &r.tags).filter(|t| is_build_id(&t.tag)).collect();
    let mut out: Vec<_> = listed.iter().filter_map(|t| make(&t.tag, Some(t))).collect();
    out.extend(installed.keys().filter(|id| !listed.iter().any(|t| t.tag == **id)).filter_map(|id| make(id, None)));
    out.retain(|b| b.installed || b.available);
    // The list is in order within a day.
    out.sort_by(|a, b| b.date.cmp(&a.date));
    if let Some(first) = out.iter_mut().find(|b| b.available) {
        first.latest = true;
    } else if let Some(first) = out.first_mut() {
        first.latest = true;
    }
    out
}

/// The newest build for this computer.
pub(super) async fn newest(ctx: &Ctx, force: bool) -> Result<HorizonBuild> {
    let r = match lists::releases(ctx, force).await {
        Ok(r) => Some(r),
        Err(e) if records(ctx).is_empty() => return Err(e),
        Err(_) => None,
    };
    describe(ctx, r.as_ref())
        .into_iter()
        .find(|b| b.latest)
        .ok_or_else(|| Error::unsupported("Rust Edition has no version for this computer").key("error.horizon.unsupported"))
}

/// The build with this id, or a clear reason why it cannot be had.
pub(super) async fn find(ctx: &Ctx, id: &str) -> Result<HorizonBuild> {
    let r = lists::releases(ctx, false).await;
    let found = describe(ctx, r.as_ref().ok()).into_iter().find(|b| b.id == id);
    match (found, r) {
        (Some(b), _) => Ok(b),
        (None, Err(e)) => Err(e),
        (None, Ok(_)) => {
            Err(Error::not_found("This version of Rust Edition is no longer offered").hint("Choose another one from the list."))
        }
    }
}

#[derive(Deserialize)]
struct ClientApi {
    launch_api: String,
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
    cmd.arg("--launch-api").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    calm(&mut cmd, program);
    let child = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::external(format!("{name} does not start on this computer: {e}")))?;
    let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .map_err(|_| Error::external(format!("{name} did not answer")))??;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or_default().to_string();
        return Err(Error::unsupported(format!("{name} does not work on this computer: {why}")));
    }
    serde_json::from_slice(&out.stdout).ctx("Reading what Rust Edition supports")
}

/// What every program of a build needs, besides its arguments.
fn calm(cmd: &mut std::process::Command, program: &Path) {
    cmd.current_dir(program.parent().unwrap_or(Path::new(".")));
    crate::proc::hide_window(cmd);
    pumice_base::child::clean_env(cmd);
    tool::quiet(cmd);
}

/// Size of what the tool has unpacked so far of a build that is not finished.
fn unfinished(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.path().join(".installed").exists())
        .map(|e| if e.path().is_dir() { fsx::dir_size(&e.path()) } else { e.metadata().map_or(0, |m| m.len()) })
        .sum()
}

/// Download, verify and unpack a build, and convert the player's game files for it.
pub(super) async fn install(ctx: &Ctx, id: &str, task: &TaskCtx) -> Result<Record> {
    if record(ctx, id).is_none() {
        let build = find(ctx, id).await?;
        let tool = tool::open(ctx, true, &task.phase(0.0, 0.1)).await?;
        task.stage(text!("horizon.stage.download", "Downloading Rust Edition"));
        let part = task.phase(0.1, 0.4);
        let size = build.download_size.unwrap_or(110_000_000);
        part.total(size, pumice_base::tasks::Unit::Bytes);
        // The tool tells nobody how far it is, but its files grow.
        let watch = async {
            let mut done = 0;
            loop {
                tokio::time::sleep(Duration::from_millis(400)).await;
                let dir = builds_dir(ctx);
                let now = fsx::blocking(move || Ok(unfinished(&dir))).await.unwrap_or(0).min(size);
                part.advance(now.saturating_sub(done));
                done = done.max(now);
            }
        };
        let home = tool::home(ctx);
        let args = ["install", id];
        tokio::select! {
            r = tool.run(&home, &args, task, |_| {}) => r?,
            () = watch => unreachable!("it watches until the other one ends"),
        };
        part.finish_phase();
        drop(tool);
        let dir = builds_dir(ctx).join(id);
        let (client_exe, prepare_exe) = (dir.join(exe("horizon-client")), dir.join(exe("horizon-prepare")));
        let (client, prepare) = futures_util::try_join!(ask::<ClientApi>(&client_exe), ask::<PrepareApi>(&prepare_exe))?;
        if !client.launch_api.starts_with(API_LINE) || !prepare.launch_api.starts_with(API_LINE) {
            return Err(
                Error::unsupported("This version of Rust Edition is newer than what Pumice knows how to start").hint("Update Pumice.")
            );
        }
        let names = |v: Vec<ApiOption>| v.into_iter().map(|o| o.name).collect();
        let r = Record {
            minecraft: prepare.minecraft,
            java_major: prepare.java_major,
            launch_api: client.launch_api,
            installed_at: now_ms(),
            options: names(client.options),
            prepare_options: names(prepare.options),
        };
        let mut all = records(ctx);
        all.insert(id.into(), r);
        fsx::write_json(&records_file(ctx), &all)?;
    }
    let r = record(ctx, id).ok_or_else(|| Error::corrupt("The download of Rust Edition is not complete").hint("Try again."))?;
    if !is_prepared(ctx, id, &r).await? {
        prepare(ctx, id, &r, &task.phase(0.4, 1.0)).await?;
    }
    Ok(r)
}

/// The converted game files. They are not in the folder of the build: the game refuses game files inside
/// the tool's folders that the tool did not put there itself.
pub(super) fn prepared_dir(ctx: &Ctx, id: &str, r: &Record) -> PathBuf {
    root(ctx).join("files").join(id).join(&r.minecraft)
}

/// Lead the tool to the converted files. It builds mods only for a build that has them in its own place.
pub(super) fn link_prepared(ctx: &Ctx, id: &str) -> Result<()> {
    let r = record(ctx, id).ctx("This version of Rust Edition is not installed")?;
    let target = prepared_dir(ctx, id, &r);
    let link = builds_dir(ctx).join(id).join(".local").join("horizon-client").join(&r.minecraft);
    if link.symlink_metadata().is_ok() {
        return Ok(());
    }
    std::fs::create_dir_all(link.parent().unwrap_or(&link))?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link)?;
    // Symbolic links need special rights on Windows, junctions do not, and the standard library cannot make them.
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/d", "/c", "mklink", "/J"]).arg(&link).arg(&target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::proc::hide_window(&mut cmd);
        if !cmd.status()?.success() {
            return Err(
                Error::external("The files of Rust Edition could not be linked").hint("Pumice's folder has to be on a disk with NTFS.")
            );
        }
    }
    Ok(())
}

/// Fast check that the converted files belong to this build.
pub(super) async fn is_prepared(ctx: &Ctx, id: &str, r: &Record) -> Result<bool> {
    let dir = prepared_dir(ctx, id, r);
    if !dir.is_dir() {
        return Ok(false);
    }
    let program = builds_dir(ctx).join(id).join(exe("horizon-prepare"));
    let mut cmd = std::process::Command::new(&program);
    cmd.arg("--check").arg("--output").arg(dir);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    calm(&mut cmd, &program);
    Ok(tokio::process::Command::from(cmd).status().await?.success())
}

/// Convert the player's game files for a build. Takes some minutes the first time.
async fn prepare(ctx: &Ctx, id: &str, b: &Record, task: &TaskCtx) -> Result<()> {
    let plan = install::vanilla_files(ctx, &b.minecraft, &root(ctx).join("work"), &task.phase(0.0, 0.5)).await?;
    let version = crate::meta::version_json(ctx, &b.minecraft).await?;
    let server = version.downloads.as_ref().and_then(|d| d.get("server")).ctx("This Minecraft version has no server file")?;
    let server_jar = root(ctx).join(format!("server-{}.jar", b.minecraft));
    let d = Download::new(&server.url, &server_jar).size(server.size).hash(server.sha1.clone().map(Hash::Sha1));
    task.stage(text!("horizon.stage.server", "Downloading the last game files that Rust Edition needs"));
    ctx.net.fetch_all(vec![d], &task.phase(0.5, 0.6)).await?;
    let runtime = java::ensure_for(ctx, Need::new(b.java_major), &task.phase(0.6, 0.65)).await?;
    let java_home = runtime.path.parent().and_then(Path::parent).ctx("Finding the Java folder")?.to_path_buf();
    let client_jar = ctx.paths.meta().join(&plan.client_jar().ctx("Finding the game")?.path);

    let program = builds_dir(ctx).join(id).join(exe("horizon-prepare"));
    let mut cmd = std::process::Command::new(&program);
    cmd.arg("--prepare");
    let pairs = [
        ("--version-json", crate::meta::version_file(ctx, &b.minecraft)?),
        ("--client-jar", client_jar),
        ("--libraries-dir", ctx.paths.libraries()),
        ("--assets-dir", ctx.paths.assets()),
        ("--server-jar", server_jar),
        ("--java-home", java_home),
        ("--output", prepared_dir(ctx, id, b)),
    ];
    for (name, value) in pairs {
        if !b.prepare_options.iter().any(|o| o == name) {
            return Err(
                Error::unsupported("This version of Rust Edition is newer than what Pumice knows how to start").hint("Update Pumice.")
            );
        }
        cmd.arg(name).arg(value);
    }
    cmd.args(["--complete", "--progress", "json"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    calm(&mut cmd, &program);
    task.stage(text!("horizon.stage.prepare", "Getting your game files ready for Rust Edition"));
    follow_prepare(cmd, &task.phase(0.65, 1.0)).await?;
    // Work files, several hundred megabytes that nothing reads again.
    let _ = fsx::remove_all(&builds_dir(ctx).join(id).join(".local"));
    Ok(())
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
    Err(Error::external(format!("The game files could not be made ready for Rust Edition: {}", failure.unwrap_or(last))))
}

/// How [`bring`] treats the build of an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Move {
    /// Stay on the build it plays, if there is one.
    Stay,
    /// Take the newest one, when the instance follows it and its mods work there.
    Follow,
    /// A person asked for it: take it, and switch off what does not work.
    Insist,
}

/// Bring an instance in line with its choice: the build, the game files and the compiled mods.
pub(super) async fn bring(ctx: &Ctx, inst: &Instance, how: Move, task: &TaskCtx) -> Result<Choice> {
    let now = choice(inst);
    let have = now.build.clone().filter(|b| record(ctx, b).is_some());
    let target = match (&now.pin, &have) {
        (Some(p), _) => p.clone(),
        (None, Some(b)) if how == Move::Stay => b.clone(),
        (None, _) => newest(ctx, false).await?.id,
    };
    let dir = ctx.paths.game_dir(&inst.id);
    std::fs::create_dir_all(&dir)?;
    let native = mods::native_enabled(&dir)?;
    let same = have.as_ref() == Some(&target);
    if !same && how == Move::Follow && now.held.as_ref().is_some_and(|h| h.build == target && h.mods == native) {
        return Ok(now);
    }
    let r = install(ctx, &target, &task.phase(0.0, if native.is_empty() { 1.0 } else { 0.6 })).await?;
    let current = same && mods::up_to_date(ctx, &now, &native);
    let (made, left_out) = if native.is_empty() {
        (now.made.clone().filter(|_| same), BTreeMap::new())
    } else if current {
        (now.made.clone(), now.left_out.clone())
    } else {
        mods::compile(ctx, &dir, &target, &native, how == Move::Insist, &task.phase(0.6, 1.0)).await?
    };
    // Mods that work today and would not work afterwards are worth more than a new build.
    let lost: Vec<String> = left_out.keys().filter(|id| !now.left_out.contains_key(*id)).cloned().collect();
    if !same && how == Move::Follow && have.is_some() && !lost.is_empty() {
        tracing::info!(instance = %inst.id, "staying on the older build, {lost:?} do not work with {target}");
        let held = Held { build: target, mods: native, because: lost };
        return set_choice(ctx, &inst.id, |c| c.held = Some(held));
    }
    let next = set_choice(ctx, &inst.id, |c| {
        if !same {
            c.previous = have.clone().or(c.previous.take());
        }
        c.build = Some(target);
        c.made = made;
        c.left_out = left_out;
        c.held = None;
    })?;
    ctx.instances.update(&inst.id, |i| {
        i.mc_version = r.minecraft.clone();
        i.loader = None;
    })?;
    if next != now {
        tidy(ctx, task).await;
    }
    Ok(next)
}

/// Remove builds that no instance plays, chose or may go back to. Failing only costs disk space.
async fn tidy(ctx: &Ctx, task: &TaskCtx) {
    let mut keep: HashSet<String> = HashSet::new();
    for i in ctx.instances.list().iter().filter(|i| i.game == GameKind::Horizon) {
        let c = choice(i);
        keep.extend([c.pin, c.build, c.previous, c.made.map(|m| m.folder)].into_iter().flatten());
    }
    let entries: Vec<String> = std::fs::read_dir(builds_dir(ctx))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join(".installed").is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let (mut old, kept): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| !keep.contains(e));
    let Some(anchor) = kept.iter().find(|k| is_build_id(k)).filter(|_| !old.is_empty()) else { return };
    // The ones with mods share files of the plain ones, so they go first.
    old.sort_by_key(|e| is_build_id(e));
    let work = async {
        let tool = tool::open(ctx, false, task).await?;
        let home = tool::home(ctx);
        // The tool does not remove what its own instance points at.
        select(&tool, &home, anchor, task).await?;
        for id in &old {
            if let Err(e) = tool.run(&home, &["remove", id], task, |_| {}).await {
                tracing::info!("{id} stays for now: {e}");
            }
        }
        Ok::<(), Error>(())
    };
    if let Err(e) = work.await {
        tracing::info!("old builds stay for now: {e}");
    }
    let mut all = records(ctx);
    all.retain(|id, _| builds_dir(ctx).join(id).join(".installed").is_file());
    let _ = fsx::write_json(&records_file(ctx), &all);
    for e in std::fs::read_dir(root(ctx).join("files")).into_iter().flatten().flatten() {
        if !all.contains_key(e.file_name().to_string_lossy().as_ref()) {
            let _ = fsx::remove_all(&e.path());
        }
    }
    // What Pumice 0.1 kept, in another shape.
    for name in ["builds", "prepared", "installed.json"] {
        let _ = fsx::remove_all(&root(ctx).join(name));
    }
}

/// Tell the tool which build the instance plays. Everything it checks depends on that.
pub(super) async fn select(tool: &Tool<'_>, game_dir: &Path, build: &str, task: &TaskCtx) -> Result<()> {
    tool.run(game_dir, &["instance", "version", "horizon", build], task, |_| {}).await.map(|_| ())
}

/// Bring an instance to a playable state, from any state.
pub async fn install_instance(ctx: &Ctx, inst: &Instance, task: &TaskCtx) -> Result<()> {
    super::supported()?;
    ready(ctx, inst, super::owner_of(ctx, inst).await?, Move::Stay, task).await.map(|_| ())
}

pub(super) async fn ready(ctx: &Ctx, inst: &Instance, _: Owner, how: Move, task: &TaskCtx) -> Result<Choice> {
    let before = inst.state;
    ctx.instances.update(&inst.id, |i| i.state = InstallState::Installing)?;
    let r = bring(ctx, inst, how, task).await;
    ctx.instances.update(&inst.id, |i| {
        i.state = match &r {
            Ok(_) => InstallState::Ready,
            // The build it had is still there.
            Err(_) if before == InstallState::Ready => InstallState::Ready,
            Err(_) => InstallState::Broken,
        };
    })?;
    if r.is_ok() {
        ctx.events.emit(Event::ContentChanged { instance: inst.id.clone() });
    }
    r
}

/// What came with a build, in few words.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonNews {
    pub added: u32,
    pub fixed: u32,
    /// Some of the new things, in the project's own words.
    pub highlights: Vec<String>,
}

/// Best effort: the notes are on GitHub, which knows the newest build only as `nightly`.
pub(super) async fn news(ctx: &Ctx, id: &str) -> Option<HorizonNews> {
    let (date, number) = parts(id)?;
    for tag in [format!("nightly-{date}"), "nightly".into()] {
        let ttl = Duration::from_secs(6 * 3600);
        let Ok(v) = ctx.net.get_json_cached::<Value>(&format!("{NOTES}/{tag}"), ttl).await else { continue };
        if v["name"].as_str().is_some_and(|n| n.contains(number)) {
            return Some(read_notes(v["body"].as_str().unwrap_or_default()));
        }
    }
    None
}

fn read_notes(body: &str) -> HorizonNews {
    let mut n = HorizonNews::default();
    let mut part = "";
    for l in body.lines() {
        if let Some(h) = l.strip_prefix("### ") {
            part = h.trim();
        } else if let Some(item) = l.strip_prefix("- ") {
            match part {
                "New" => {
                    n.added += 1;
                    // Numbers of tickets mean nothing to a player.
                    let plain = item.split(" (#").next().unwrap_or(item).trim();
                    // Neither do the parts that only authors of mods meet.
                    let inside = ["native", "wasm", "sdk", "api", "hmod", "crate", "config set", "launcher"];
                    let low = plain.to_lowercase();
                    if n.highlights.len() < 3 && !plain.is_empty() && !inside.iter().any(|w| low.contains(w)) {
                        n.highlights.push(plain.into());
                    }
                }
                "Fixed" => n.fixed += 1,
                _ => {}
            }
        } else if !l.trim().is_empty() && !l.starts_with(' ') {
            // Other text ends the list. More bullets may follow that are no changes.
            part = "";
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_of_builds() {
        assert_eq!(parts("nightly-2026-12-25-0342a42"), Some(("2026-12-25", "0342a42")));
        for bad in [
            "nightly",
            "nightly-2026-12-25",
            "nightly-2026-12-25-../../x",
            "native-0342a42-ab",
            "nightly-2026-1é-25-0342a42",
            "nightly-2026-12-25_0342a42",
        ] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }

    #[test]
    fn notes_in_few_words() {
        let n = read_notes(
            "Hi\n\n### New\n- Let native and wasm mods depend on each other\n- A mob can hit (#1, fixes #2)\n- Two\n- Three\n- Four\n\n### Fixed\n- x (#3)\n\nThanks to\n- nobody",
        );
        assert_eq!((n.added, n.fixed), (5, 1));
        assert_eq!(n.highlights, ["A mob can hit", "Two", "Three"]);
    }

    #[test]
    fn the_list_marks_the_newest_that_fits_this_computer() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let Some(name) = crate::horizon::asset(crate::platform::Platform::current()) else { return };
        let tag = |t: &str, file: &str| lists::Tag {
            tag: t.into(),
            sums: String::new(),
            files: vec![lists::File { name: file.into(), sha256: "ab".repeat(32), size: 9 }],
            minecraft: Some("26.4.1".into()),
        };
        let r = lists::Releases {
            bases: vec![],
            tags: vec![
                tag("launcher@0.2.140", name),
                tag("nightly-2026-12-23-aaaaaaa", name),
                tag("nightly-2026-12-25-bbbbbbb", "sdk.json"),
                tag("nightly-2026-12-24-ccccccc", name),
            ],
        };
        let l = describe(&ctx, Some(&r));
        assert_eq!(l.iter().map(|b| (b.number.as_str(), b.latest)).collect::<Vec<_>>(), [("ccccccc", true), ("aaaaaaa", false)]);
        assert!(describe(&ctx, None).is_empty());
    }

    #[test]
    fn the_choice_lives_in_the_instance() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let mut i = Instance::new("h".into(), "H".into(), "26.4.1".into(), None);
        i.game = GameKind::Horizon;
        ctx.instances.create(i).unwrap();
        assert_eq!(choice(&ctx.instances.get("h").unwrap()), Choice::default());
        set_choice(&ctx, "h", |c| c.pin = Some("nightly-2026-12-25-0342a42".into())).unwrap();
        assert_eq!(choice(&ctx.instances.get("h").unwrap()).pin.as_deref(), Some("nightly-2026-12-25-0342a42"));
    }
}
