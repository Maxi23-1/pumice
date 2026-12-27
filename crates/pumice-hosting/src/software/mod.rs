//! Server software: which versions and builds exist, and how each one gets into a folder.

pub mod upstream;

use crate::model::{Extends, Software};
use pumice_base::instance::Loader;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use pumice_game::java::JavaRuntime;
use pumice_game::meta::{self, VersionKind};
use pumice_game::{java, loaders};
use std::time::Duration;

const FILL: &str = "https://fill.papermc.io/v3/projects";
const SPIGOT: &str = "https://hub.spigotmc.org";
const TTL: Duration = Duration::from_secs(3600);
/// Mojang offers server files from this version on.
const FIRST_VANILLA: &str = "1.2.5";
const FIRST_SPIGOT: &str = "1.8";
const JAR: &str = "server.jar";

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SoftwareInfo {
    pub id: Software,
    pub name: String,
    /// What it is for, in one line.
    pub about: Text,
    pub extends: Extends,
    pub website: String,
    /// The one to suggest to somebody who does not know the differences.
    pub recommended: bool,
    /// Something to know before choosing it.
    pub note: Option<Text>,
}

pub fn all() -> Vec<SoftwareInfo> {
    Software::ALL
        .into_iter()
        .map(|id| {
            let (about, website) = about(id);
            SoftwareInfo {
                id,
                name: id.name().into(),
                about,
                extends: id.extends(),
                website: website.into(),
                recommended: id == Software::Paper,
                note: note(id),
            }
        })
        .collect()
}

fn about(id: Software) -> (Text, &'static str) {
    match id {
        Software::Paper => {
            (text!("hosting.software.paper", "Fast, and takes plugins. Friends join with the normal game."), "https://papermc.io")
        }
        Software::Purpur => (
            text!("hosting.software.purpur", "Paper with hundreds of extra settings for the rules of the game. Takes plugins."),
            "https://purpurmc.org",
        ),
        Software::Leaf => {
            (text!("hosting.software.leaf", "Paper tuned further for speed, close to the original rules."), "https://www.leafmc.one")
        }
        Software::Pufferfish => {
            (text!("hosting.software.pufferfish", "A faster Paper for busy servers. New versions come late."), "https://pufferfish.host")
        }
        Software::Divinemc => (
            text!("hosting.software.divinemc", "Purpur with more of the work spread over the processor cores."),
            "https://bxteam.org/projects/divinemc",
        ),
        Software::Leaves => (
            text!("hosting.software.leaves", "Paper that keeps the redstone and farm tricks which Paper repairs. For technical players."),
            "https://leavesmc.org",
        ),
        Software::Folia => (
            text!("hosting.software.folia", "Paper split over many processor cores, for very large servers. Takes few plugins."),
            "https://papermc.io/software/folia",
        ),
        Software::Canvas => {
            (text!("hosting.software.canvas", "Folia with more speed and fixes, for very large servers."), "https://canvasmc.io")
        }
        Software::Spigot => {
            (text!("hosting.software.spigot", "The older plugin server that Paper is based on."), "https://www.spigotmc.org")
        }
        Software::SpongeVanilla => (
            text!("hosting.software.spongeVanilla", "The original game with Sponge plugins, a family of their own."),
            "https://spongepowered.org",
        ),
        Software::Fabric => (
            text!("hosting.software.fabric", "Runs Fabric mods. Friends need the same mods, except those that only change the server."),
            "https://fabricmc.net",
        ),
        Software::Quilt => {
            (text!("hosting.software.quilt", "Runs Quilt and most Fabric mods. Friends need the same mods."), "https://quiltmc.org")
        }
        Software::Neoforge => (
            text!("hosting.software.neoforge", "Runs NeoForge mods, for large mod packs. Friends need the same mods."),
            "https://neoforged.net",
        ),
        Software::Forge => (
            text!("hosting.software.forge", "Runs Forge mods, the classic choice for older mod packs. Friends need the same mods."),
            "https://files.minecraftforge.net",
        ),
        Software::ArclightNeoforge => (
            text!("hosting.software.arclightNeoforge", "NeoForge mods together with Spigot plugins."),
            "https://github.com/IzzelAliz/Arclight",
        ),
        Software::ArclightForge => {
            (text!("hosting.software.arclightForge", "Forge mods together with Spigot plugins."), "https://github.com/IzzelAliz/Arclight")
        }
        Software::ArclightFabric => {
            (text!("hosting.software.arclightFabric", "Fabric mods together with Spigot plugins."), "https://github.com/IzzelAliz/Arclight")
        }
        Software::Mohist => (
            text!("hosting.software.mohist", "Forge mods together with Spigot plugins, also for old versions such as 1.12.2."),
            "https://mohistmc.com/software/mohist",
        ),
        Software::Youer => {
            (text!("hosting.software.youer", "NeoForge mods together with Paper plugins."), "https://mohistmc.com/software/youer")
        }
        Software::SpongeNeo => {
            (text!("hosting.software.spongeNeo", "NeoForge mods together with Sponge plugins."), "https://spongepowered.org")
        }
        Software::SpongeForge => {
            (text!("hosting.software.spongeForge", "Forge mods together with Sponge plugins."), "https://spongepowered.org")
        }
        Software::Vanilla => (
            text!("hosting.software.vanilla", "The original server from Mojang, without plugins or mods."),
            "https://www.minecraft.net/download/server",
        ),
    }
}

fn note(id: Software) -> Option<Text> {
    Some(match id {
        Software::Folia | Software::Canvas => {
            text!("hosting.software.foliaNote", "It only helps with dozens of players spread over the map. For friends, Paper is faster.")
        }
        Software::Spigot => text!(
            "hosting.software.spigotNote",
            "Spigot may not be handed out as a finished file, so its official BuildTools make it on your computer. That takes about ten minutes and 2 GB. Paper runs the same plugins without the wait."
        ),
        Software::Forge => {
            text!(
                "loader.forge.support",
                "Forge is paid for by the ads on its download page. If you use it, consider supporting its authors."
            )
        }
        Software::SpongeVanilla => {
            text!("hosting.software.spongeNote", "Plugins for Paper or Spigot do not work here, only those made for Sponge.")
        }
        _ if id.extends() == Extends::Both => text!(
            "hosting.software.hybridNote",
            "Mods and plugins were not made for each other: some do not work together, and their authors do not help with it. Make backups."
        ),
        _ => return None,
    })
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerVersion {
    /// Minecraft version.
    pub id: String,
    pub released_at: Option<i64>,
    /// A snapshot or a pre-release of the game.
    pub snapshot: bool,
    /// The newest version with a finished build.
    pub recommended: bool,
    pub java: Option<u32>,
}

#[derive(Deserialize)]
struct FillVersion {
    version: FillVersionInfo,
}

#[derive(Deserialize)]
struct FillVersionInfo {
    #[serde(default)]
    java: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BuildChannel {
    Stable,
    Beta,
    /// Only for trying out.
    Alpha,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerBuild {
    /// Build number, or version of the loader. Pass it as `build`.
    pub id: String,
    pub released_at: Option<i64>,
    pub channel: BuildChannel,
    /// The newest finished one, or the newest at all while there is no finished one.
    pub recommended: bool,
    /// Version of Forge or NeoForge inside, for software that brings its own.
    pub loader: Option<String>,
}

/// Versions end up in addresses and in the arguments of BuildTools.
fn checked(mc: &str) -> Result<&str> {
    let ok = !mc.is_empty()
        && mc.len() < 40
        && !mc.contains("..")
        && mc.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '));
    if ok { Ok(mc) } else { Err(Error::invalid(format!("\"{mc}\" is not a Minecraft version"))) }
}

fn is_release(id: &str) -> bool {
    id.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub async fn versions(ctx: &Ctx, s: Software) -> Result<Vec<ServerVersion>> {
    let manifest = meta::manifest(ctx).await?;
    let from = |first: &str| {
        let end = manifest.versions.iter().position(|v| v.id == first).map_or(manifest.versions.len(), |i| i + 1);
        manifest.versions[..end].iter().filter(|v| matches!(v.version_kind(), VersionKind::Release | VersionKind::Snapshot))
    };
    let (ids, recommended): (Vec<String>, Option<String>) = match s {
        Software::Vanilla => (from(FIRST_VANILLA).map(|v| v.id.clone()).collect(), Some(manifest.latest.release.clone())),
        Software::Spigot => {
            let ids: Vec<String> = from(FIRST_SPIGOT).filter(|v| v.version_kind() == VersionKind::Release).map(|v| v.id.clone()).collect();
            let first = ids.first().cloned();
            (ids, first)
        }
        Software::Fabric | Software::Quilt | Software::Neoforge | Software::Forge => {
            let kind = s.loader().ctx("This software has no loader")?;
            let mut ids = vec![];
            let mut found = None;
            // The lists behind this are cached, so only the first round asks the network.
            for v in from("1.5.2").filter(|v| v.version_kind() == VersionKind::Release) {
                let (list, _) = loaders::list(ctx, kind, &v.id).await?;
                if list.is_empty() {
                    continue;
                }
                if found.is_none() && list.iter().any(|l| l.stable) {
                    found = Some(v.id.clone());
                }
                ids.push(v.id.clone());
            }
            (ids, found)
        }
        _ => {
            let mut ids = upstream::versions(ctx, s).await?;
            ids.dedup();
            ids.sort_by_cached_key(|id| manifest.versions.iter().position(|v| v.id == *id).unwrap_or(usize::MAX));
            let best = best_version(ctx, s, &ids).await;
            (ids, best)
        }
    };
    Ok(ids
        .into_iter()
        .map(|id| {
            let known = manifest.find(&id);
            ServerVersion {
                released_at: known.map(|v| v.released_ms()),
                snapshot: known.map_or(!is_release(&id), |v| v.version_kind() != VersionKind::Release),
                recommended: recommended.as_deref() == Some(id.as_str()),
                java: known.map(|v| v.java_major()),
                id,
            }
        })
        .collect())
}

/// The newest game version often has only test builds for some weeks.
async fn best_version(ctx: &Ctx, s: Software, ids: &[String]) -> Option<String> {
    let finished: Vec<&String> = ids.iter().filter(|v| is_release(v)).take(8).collect();
    let builds = futures_util::future::join_all(finished.iter().map(|id| upstream::artifacts(ctx, s, id))).await;
    let mut with_stable = finished.iter().zip(builds).filter_map(|(id, b)| {
        let b = b.ok()?.into_iter().find(|a| a.build.channel == BuildChannel::Stable)?;
        Some(((*id).clone(), b.build.released_at.unwrap_or(0)))
    });
    // MohistMC works on a few versions and leaves newer ones behind.
    if matches!(s, Software::Mohist | Software::Youer) {
        return with_stable.max_by_key(|(_, at)| *at).map(|(id, _)| id);
    }
    with_stable.next().or_else(|| Some((finished.first()?.to_string(), 0))).map(|(id, _)| id)
}

/// Builds of a kind of server for one version of the game, newest first.
pub async fn builds(ctx: &Ctx, s: Software, mc: &str) -> Result<Vec<ServerBuild>> {
    checked(mc)?;
    // Mojang and BuildTools make exactly one for each version.
    if matches!(s, Software::Vanilla | Software::Spigot) {
        return Ok(vec![]);
    }
    if let (Some(kind), Extends::Mods) = (s.loader(), s.extends()) {
        let (list, recommended) = loaders::list(ctx, kind, mc).await?;
        return Ok(list
            .into_iter()
            .map(|l| ServerBuild {
                recommended: recommended.as_ref() == Some(&l.version),
                channel: if l.stable || (kind == pumice_base::instance::LoaderKind::Forge && !l.version.contains("beta")) {
                    BuildChannel::Stable
                } else {
                    BuildChannel::Beta
                },
                id: l.version,
                released_at: None,
                loader: None,
            })
            .collect());
    }
    Ok(upstream::artifacts(ctx, s, mc).await?.into_iter().map(|a| a.build).collect())
}

/// What an installation leaves behind for the record.
#[derive(Debug, Clone, Default)]
pub struct Installed {
    pub mc_version: String,
    pub build: Option<String>,
    pub experimental: bool,
    pub java_major: u32,
    pub launch_args: Vec<String>,
    pub flags: Vec<String>,
}

fn jar_args() -> Vec<String> {
    vec!["-jar".into(), JAR.into(), "nogui".into()]
}

/// Install or change the software of a server. `build` is a build number or loader version.
pub async fn install(ctx: &Ctx, dir: &Path, s: Software, mc: &str, build: Option<&str>, task: &TaskCtx) -> Result<Installed> {
    checked(mc)?;
    if let Some(b) = build {
        checked(b)?;
    }
    tokio::fs::create_dir_all(dir).await?;
    let mc = match meta::manifest(ctx).await {
        Ok(m) => m.resolve(mc).map(|v| v.id.clone()).unwrap_or_else(|_| mc.to_string()),
        Err(_) => mc.to_string(),
    };
    let mut done = match s {
        Software::Spigot => spigot(ctx, dir, &mc, task).await?,
        Software::Vanilla | Software::Fabric | Software::Quilt | Software::Neoforge | Software::Forge => {
            let mut loader = None;
            let mut experimental = false;
            if let Some(kind) = s.loader() {
                // Fixed here so that the record says which version it is.
                let version = loaders::resolve(ctx, kind, &mc, build.unwrap_or_default()).await?;
                experimental = version.contains("beta") || version.contains("alpha");
                loader = Some(Loader { kind, version });
            }
            let launch_args = pumice_game::install::install_server(ctx, dir, &mc, loader.as_ref(), task).await?;
            let mut flags = vec![];
            if matches!(s, Software::Vanilla | Software::Fabric | Software::Quilt) {
                flags = log4j_fix(ctx, dir, &mc, task).await?;
            }
            Installed { build: loader.map(|l| l.version), experimental, launch_args: [flags, launch_args].concat(), ..Default::default() }
        }
        Software::SpongeForge | Software::SpongeNeo => sponge_on_loader(ctx, dir, s, &mc, build, task).await?,
        _ => ready_made(ctx, dir, s, &mc, build, task).await?,
    };
    let needed = meta::required_java(ctx, &mc).await.unwrap_or(21);
    done.java_major = done.java_major.max(needed);
    done.mc_version = mc;
    Ok(done)
}

/// Mojang's configuration against the Log4Shell hole (CVE-2021-44228), for the versions that
/// cannot be fixed with an option. Anyone in the chat could take over an open server without it.
/// <https://help.minecraft.net/hc/en-us/articles/4416199399693>
async fn log4j_fix(ctx: &Ctx, dir: &Path, mc: &str, task: &TaskCtx) -> Result<Vec<String>> {
    let within = |a: &str, b: &str| {
        let cmp = pumice_game::platform::compare_dotted;
        is_release(mc) && cmp(mc, a).is_ge() && cmp(mc, b).is_le()
    };
    if within("1.17", "1.18") {
        return Ok(vec!["-Dlog4j2.formatMsgNoLookups=true".into()]);
    }
    let (name, sha1, size) = if within("1.7", "1.11.2") {
        ("log4j2_17-111.xml", "4bb89a97a66f350bc9f73b3ca8509632682aea2e", 1263u64)
    } else if within("1.12", "1.16.5") {
        ("log4j2_112-116.xml", "02937d122c86ce73319ef9975b58896fc1b491d1", 1175)
    } else {
        return Ok(vec![]);
    };
    let d = Download::new(format!("https://launcher.mojang.com/v1/objects/{sha1}/{name}"), dir.join(name)).size(size).sha1(sha1);
    ctx.net.fetch(&d, task).await?;
    Ok(vec![format!("-Dlog4j.configurationFile={name}")])
}

fn no_build(s: Software, mc: &str) -> Error {
    Error::unsupported(format!("{} is not available for Minecraft {mc}", s.name())).hint("Pick another version, or another kind of server.")
}

/// Software that comes as one finished file.
async fn ready_made(ctx: &Ctx, dir: &Path, s: Software, mc: &str, build: Option<&str>, task: &TaskCtx) -> Result<Installed> {
    task.stage(text!("hosting.stage.build", "Looking for the newest {name}", name = s.name()));
    let a = upstream::find(ctx, s, mc, build).await?;
    fetch_jar(ctx, dir, s, &a, JAR, task).await?;
    let mut done = Installed {
        build: Some(a.build.id),
        experimental: a.build.channel != BuildChannel::Stable,
        launch_args: jar_args(),
        ..Default::default()
    };
    if s == Software::SpongeVanilla {
        done.launch_args = vec!["-jar".into(), JAR.into(), "--nogui".into()];
    }
    if matches!(s, Software::Paper | Software::Folia) {
        let project = if s == Software::Folia { "folia" } else { "paper" };
        let info: FillVersion = ctx.net.get_json_cached(&format!("{FILL}/{project}/versions/{mc}"), TTL).await?;
        let java = &info.version.java;
        done.java_major = java["version"]["minimum"].as_u64().unwrap_or(0) as u32;
        done.flags = java["flags"]["recommended"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|f| f.starts_with("-X"))
            .map(str::to_string)
            .collect();
    }
    Ok(done)
}

/// Sponge for Forge and NeoForge is a mod, made for one version of the loader.
async fn sponge_on_loader(ctx: &Ctx, dir: &Path, s: Software, mc: &str, build: Option<&str>, task: &TaskCtx) -> Result<Installed> {
    task.stage(text!("hosting.stage.build", "Looking for the newest {name}", name = s.name()));
    let a = upstream::find(ctx, s, mc, build).await?;
    let (kind, version) = s.loader().zip(a.build.loader.clone()).ok_or_else(|| no_build(s, mc))?;
    let loader = Loader { kind, version };
    let launch_args = pumice_game::install::install_server(ctx, dir, mc, Some(&loader), &task.phase(0.0, 0.8)).await?;
    let prefix = format!("{}-", s.name().to_lowercase());
    let file = format!("{prefix}{}.jar", a.build.id);
    fetch_jar(ctx, dir, s, &a, &format!("mods/{file}"), &task.phase(0.8, 1.0)).await?;
    for old in std::fs::read_dir(dir.join("mods"))?.flatten() {
        let name = old.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && name != file {
            fsx::trash_or_remove(&old.path())?;
        }
    }
    Ok(Installed { experimental: a.build.channel != BuildChannel::Stable, build: Some(a.build.id), launch_args, ..Default::default() })
}

/// The new file replaces the old one only when it is complete.
async fn fetch_jar(ctx: &Ctx, dir: &Path, s: Software, a: &upstream::Artifact, to: &str, task: &TaskCtx) -> Result<()> {
    task.stage(text!("hosting.stage.download", "Downloading {name}", name = s.name()));
    let dest = dir.join(to);
    let d = Download::new(&a.url, dir.join("server.jar.new")).size(a.size).hash(a.hash.clone());
    if d.hash.is_none() {
        // Without a checksum, what an earlier attempt left cannot be told from a complete file.
        fsx::remove_all(&d.dest)?;
    }
    ctx.net.fetch_all(vec![d.clone()], task).await?;
    let new = d.dest.clone();
    fsx::blocking(move || {
        pumice_base::zipx::open(&new).map_err(|_| Error::external("The downloaded server file is damaged").hint("Try again."))?;
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        Ok(fsx::rename_retry(&new, &dest)?)
    })
    .await
}

/// Make Spigot on this computer with its own tool. Finished files may not be handed out, and sites
/// that do it anyway are a common source of malware.
async fn spigot(ctx: &Ctx, dir: &Path, mc: &str, task: &TaskCtx) -> Result<Installed> {
    let info: Value = ctx
        .net
        .get_json_cached(&format!("{SPIGOT}/versions/{mc}.json"), TTL)
        .await
        .map_err(|e| if e.code == ErrorCode::NotFound { no_build(Software::Spigot, mc) } else { e })?;
    let needed = meta::required_java(ctx, mc).await?;
    let major = build_java(&info, needed);
    let runtime = java::ensure(ctx, major, &task.phase(0.0, 0.15)).await?;
    let work = ctx.paths.tmp().join(format!("buildtools-{}", uuid::Uuid::new_v4()));
    let out = run_build_tools(ctx, &work, &runtime, mc, dir, task).await;
    let w = work.clone();
    let _ = fsx::blocking(move || fsx::remove_all(&w)).await;
    out?;
    Ok(Installed { build: info["name"].as_str().map(str::to_string), java_major: needed, launch_args: jar_args(), ..Default::default() })
}

/// The tool names versions of class files: 69 is Java 25.
fn build_java(info: &Value, needed: u32) -> u32 {
    let n = |i: usize| info["javaVersions"][i].as_u64().map(|v| (v as u32).saturating_sub(44)).filter(|v| *v >= 8);
    let low = n(0).unwrap_or(needed);
    needed.clamp(low, n(1).unwrap_or(needed.max(low)).max(low))
}

async fn run_build_tools(ctx: &Ctx, work: &Path, rt: &JavaRuntime, mc: &str, dir: &Path, task: &TaskCtx) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    task.stage(text!("hosting.stage.buildTools", "Downloading BuildTools from spigotmc.org"));
    let jar = work.join("BuildTools.jar");
    let url = format!("{SPIGOT}/jenkins/job/BuildTools/lastSuccessfulBuild/artifact/target/BuildTools.jar");
    ctx.net.fetch(&Download::new(url, &jar), task).await?;
    task.stage(text!("hosting.stage.building", "Building Spigot. This takes about ten minutes."));
    let mut cmd = tokio::process::Command::new(&rt.path);
    cmd.args(["-Xmx1024M", "-jar"]).arg(&jar).args(["--rev", mc]).current_dir(work);
    crate::job::prepare(&mut cmd);
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let mut child = cmd.spawn().ctx("Starting BuildTools")?;
    // Git and Maven run below it: the job takes them all down on a cancel.
    let _job = crate::job::contain(&child);
    let mut last = String::new();
    let mut lines = BufReader::new(child.stdout.take().ctx("BuildTools has no output")?).lines();
    loop {
        let line = tokio::select! {
            l = lines.next_line() => l,
            _ = task.cancelled() => {
                let _ = child.kill().await;
                return Err(Error::cancelled());
            }
        };
        match line {
            Ok(Some(l)) if !l.trim().is_empty() => last = l,
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
    let status = child.wait().await?;
    let made = work.join(format!("spigot-{mc}.jar"));
    if !status.success() || !made.is_file() {
        return Err(Error::external("BuildTools could not make Spigot")
            .hint("Try again later, or use Paper, which runs the same plugins.")
            .details(json!({ "output": last })));
    }
    let dest = dir.join(JAR);
    fsx::blocking(move || Ok(fsx::copy_file(&made, &dest)?)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_for_build_tools() {
        assert_eq!(build_java(&json!({"javaVersions": [69, 71]}), 25), 25);
        assert_eq!(build_java(&json!({"javaVersions": [52, 60]}), 8), 8);
        assert_eq!(build_java(&json!({"javaVersions": [61, 63]}), 21), 19);
        assert_eq!(build_java(&json!({}), 21), 21);
    }

    #[test]
    fn versions_are_safe_in_addresses() {
        for bad in ["", "../x", "1.21/../..", "1.21?x", "1.21&y"] {
            assert!(checked(bad).is_err(), "{bad}");
        }
        assert!(checked("1.14 Pre-Release 3").is_ok());
        assert!(is_release("26.4.1") && !is_release("26.4-rc-1") && !is_release("26w10a"));
    }

    #[test]
    fn every_kind_explains_itself() {
        let all = all();
        assert_eq!(all.len(), Software::ALL.len());
        for s in all.iter() {
            assert!(s.website.starts_with("https://") && s.about.en.len() < 120, "{}", s.name);
            // Hybrids never go without the warning.
            assert!(s.extends != Extends::Both || s.note.as_ref().is_some_and(|n| n.key.ends_with("hybridNote")), "{}", s.name);
        }
    }
}
