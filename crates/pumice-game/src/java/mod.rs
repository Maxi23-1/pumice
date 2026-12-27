//! Java runtimes: find the ones on this machine, download the ones that are missing.

pub mod detect;
pub mod download;
pub mod probe;

use crate::platform::{Arch, Platform};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntime {
    /// The `java` executable.
    pub path: PathBuf,
    /// Full version, for example `25.0.5.1` or `1.8.0_432`.
    pub version: String,
    pub major: u32,
    /// `x64`, `x86` or `arm64`.
    pub arch: String,
    pub vendor: String,
    /// Downloaded by Pumice, and safe to remove from here.
    pub managed: bool,
}

impl JavaRuntime {
    pub fn arch(&self) -> Option<Arch> {
        Arch::parse(&self.arch)
    }

    /// OpenJ9 does not understand HotSpot's options and prints other logs, so it is never picked
    /// automatically.
    fn is_hotspot(&self) -> bool {
        !self.vendor.to_ascii_lowercase().contains("openj9")
    }

    /// Program for starting the game: `javaw.exe` on Windows, because graphics drivers keep
    /// their Minecraft profile under that name.
    pub fn game_program(&self) -> PathBuf {
        if cfg!(windows) {
            let w = self.path.with_file_name("javaw.exe");
            if w.exists() {
                return w;
            }
        }
        self.path.clone()
    }
}

/// What a game version accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Need {
    pub major: u32,
    pub arch: Arch,
}

impl Need {
    pub fn new(major: u32) -> Self {
        Self { major, arch: Platform::current().arch }
    }

    /// Strict check for automatic choices.
    pub fn accepts(&self, rt: &JavaRuntime) -> bool {
        // Java 16 lived six months and gets no fixes; the versions that ask for it run on 17.
        let major = rt.major == self.major || (self.major == 16 && rt.major == 17);
        major && rt.arch() == Some(self.arch) && rt.is_hotspot()
    }

    /// Looser check for a runtime the user picked by hand. Versions for Java 8 cast the class
    /// loader in a way that broke in 9; for the rest, newer is fine.
    pub fn tolerates(&self, rt: &JavaRuntime) -> bool {
        if self.major == 8 { rt.major == 8 } else { rt.major >= self.major }
    }

    fn key(&self) -> String {
        format!("{}-{}", self.major, self.arch.as_str())
    }
}

/// Settings of this crate, under `modules.game`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct GameModule {
    /// Use a suitable Java that is already installed instead of downloading one.
    pub use_system_java: bool,
}

impl Default for GameModule {
    fn default() -> Self {
        Self { use_system_java: true }
    }
}

/// Serialises downloads, so that two installs never write the same runtime.
#[derive(Default)]
pub struct JavaLock(pub Arc<tokio::sync::Mutex<()>>);

#[derive(Default)]
struct Found(Mutex<Option<Arc<Vec<JavaRuntime>>>>);

/// Remembers which detected runtime was chosen, so that a launch does not scan the disk.
#[derive(Default, Serialize, Deserialize)]
struct Chosen {
    by_need: BTreeMap<String, PathBuf>,
}

fn chosen_file(ctx: &Ctx) -> PathBuf {
    ctx.paths.cache().join("java-chosen.json")
}

/// A runtime of this major version, downloaded when there is none.
pub async fn ensure(ctx: &Ctx, major: u32, task: &TaskCtx) -> Result<JavaRuntime> {
    ensure_for(ctx, Need::new(major), task).await
}

pub async fn ensure_for(ctx: &Ctx, need: Need, task: &TaskCtx) -> Result<JavaRuntime> {
    if let Some(rt) = resolve(ctx, need).await? {
        return Ok(rt);
    }
    let lock = ctx.ext::<JavaLock>().0.clone();
    let _guard = lock.lock().await;
    // Someone else may have finished the same download while we waited.
    if let Some(rt) = resolve(ctx, need).await? {
        return Ok(rt);
    }
    task.stage(text!("game.stage.java", "Downloading Java {major}", major = need.major));
    let plan = download::plan(ctx, need).await?;
    ctx.net.fetch_all(plan.downloads.clone(), &task.phase(0.0, 0.9)).await?;
    task.check()?;
    plan.finish(ctx).await
}

/// The best runtime already on this machine, or `None`.
pub async fn resolve(ctx: &Ctx, need: Need) -> Result<Option<JavaRuntime>> {
    let system = ctx.settings.module::<GameModule>("game").use_system_java;
    let ctx = ctx.clone();
    fsx::blocking(move || {
        if let Some(rt) = pick(&managed(&ctx), need) {
            return Ok(Some(rt));
        }
        if !system {
            return Ok(None);
        }
        let file = chosen_file(&ctx);
        let mut chosen: Chosen = fsx::read_json_opt(&file).ok().flatten().unwrap_or_default();
        if let Some(path) = chosen.by_need.get(&need.key())
            && let Ok(rt) = probe::probe_cached(&ctx, path)
            && need.accepts(&rt)
        {
            return Ok(Some(rt));
        }
        let found = detect::detect(&ctx);
        let best = pick(&found, need);
        if let Some(rt) = &best {
            chosen.by_need.insert(need.key(), rt.path.clone());
            fsx::write_json(&file, &chosen)?;
        }
        *ctx.ext::<Found>().0.lock() = Some(Arc::new(found));
        Ok(best)
    })
    .await
}

/// Managed first, then the exact major version, then the newest update.
pub fn pick(all: &[JavaRuntime], need: Need) -> Option<JavaRuntime> {
    all.iter()
        .filter(|r| need.accepts(r))
        .max_by(|a, b| {
            let rank = |r: &JavaRuntime| (r.managed, r.major == need.major);
            rank(a).cmp(&rank(b)).then_with(|| probe::compare_versions(&a.version, &b.version)).then_with(|| b.path.cmp(&a.path))
        })
        .cloned()
}

/// Record next to every runtime Pumice downloaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Managed {
    /// Executable, relative to the runtime's folder.
    pub java: String,
    pub version: String,
    pub major: u32,
    pub arch: String,
    pub vendor: String,
    /// `mojang`, `adoptium` or `azul`.
    pub provider: String,
    /// Checksum of the archive, or of Mojang's file list.
    pub hash: String,
    pub installed_at: i64,
}

pub const MANAGED_FILE: &str = "pumice-java.json";

/// Runtimes downloaded by Pumice. Reads one small file each.
pub fn managed(ctx: &Ctx) -> Vec<JavaRuntime> {
    let Ok(dir) = std::fs::read_dir(ctx.paths.java()) else { return vec![] };
    let mut out = vec![];
    for e in dir.flatten() {
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(Some(m)) = fsx::read_json_opt::<Managed>(&e.path().join(MANAGED_FILE)) else { continue };
        let Ok(path) = fsx::safe_join(&e.path(), &m.java) else { continue };
        if path.is_file() {
            out.push(JavaRuntime { path, version: m.version, major: m.major, arch: m.arch, vendor: m.vendor, managed: true });
        }
    }
    out.sort_by(|a, b| b.major.cmp(&a.major).then(a.path.cmp(&b.path)));
    out
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JavaListParams {
    /// Look at the disk again instead of answering from the last scan.
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JavaMajorParams {
    /// Major version, for example 21.
    pub major: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JavaPathParams {
    /// The `java` executable, or the folder that contains `bin`.
    pub path: PathBuf,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JavaRequirement {
    /// Major version the game asks for.
    pub major: u32,
    pub arch: String,
    /// Only this major version works, not a newer one.
    pub exact: bool,
    /// The runtime that a launch would use now. `null` when it would be downloaded first.
    pub runtime: Option<JavaRuntime>,
    /// The Java chosen by hand for this instance cannot run this version and would be ignored.
    pub custom_rejected: bool,
    pub reason: Text,
}

/// The runtime for an instance: the one the user chose when it can work, else the automatic one.
/// `Err` carries nothing: an unusable choice is replaced, not reported as a failure.
pub async fn for_instance(ctx: &Ctx, inst: &Instance, need: Need) -> Result<(Option<JavaRuntime>, bool)> {
    if let pumice_base::instance::JavaChoice::Path { path } = &inst.java {
        let (c, p) = (ctx.clone(), path.clone());
        match fsx::blocking(move || probe::probe_cached(&c, &p)).await {
            Ok(rt) if need.tolerates(&rt) => return Ok((Some(rt), false)),
            Ok(rt) => tracing::info!(instance = %inst.id, "the chosen Java {} cannot run this version, using another", rt.major),
            Err(e) => tracing::info!(instance = %inst.id, "the chosen Java does not work, using another: {e}"),
        }
        return Ok((resolve(ctx, need).await?, true));
    }
    Ok((resolve(ctx, need).await?, false))
}

pub async fn requirement(ctx: &Ctx, inst: &Instance) -> Result<JavaRequirement> {
    let need = match crate::install::load_plan(ctx, &inst.id).await? {
        Some(p) => p.need(),
        None => Need::new(crate::meta::required_java(ctx, &inst.mc_version).await?),
    };
    let (runtime, custom_rejected) = for_instance(ctx, inst, need).await?;
    let version = &inst.mc_version;
    let reason = if need.major == 8 {
        text!(
            "java.reason.exact",
            "Minecraft {version} was written for Java {major} and does not start on newer ones.",
            version = version,
            major = need.major
        )
    } else {
        text!("java.reason.minimum", "Minecraft {version} needs Java {major}.", version = version, major = need.major)
    };
    Ok(JavaRequirement { major: need.major, arch: need.arch.as_str().into(), exact: need.major == 8, runtime, custom_rejected, reason })
}

pub async fn list(ctx: &Ctx, refresh: bool) -> Result<Vec<JavaRuntime>> {
    let c = ctx.clone();
    fsx::blocking(move || {
        let found = c.ext::<Found>();
        let cached = found.0.lock().clone().filter(|_| !refresh);
        let detected = cached.unwrap_or_else(|| {
            let v = Arc::new(detect::detect(&c));
            *found.0.lock() = Some(v.clone());
            v
        });
        let mut all = managed(&c);
        all.extend(detected.iter().filter(|d| d.path.exists()).cloned());
        Ok(all)
    })
    .await
}

pub fn register(r: &mut Registry) {
    r.add(
        "java.list",
        Scope::Basic,
        "List Java runtimes: the ones Pumice downloaded and the ones found on this computer.",
        |ctx, p: JavaListParams| async move { list(&ctx, p.refresh).await },
    );
    r.add(
        "java.install",
        Scope::System,
        "Download a Java runtime. The task result is the runtime.",
        |ctx, p: JavaMajorParams| async move {
            let spec = TaskSpec::new("java.install", text!("task.java.install", "Install Java {major}", major = p.major));
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                let need = Need::new(p.major);
                let c = ctx.clone();
                if let Some(rt) = fsx::blocking(move || Ok(pick(&managed(&c), need))).await? {
                    return Ok(rt);
                }
                let lock = ctx.ext::<JavaLock>().0.clone();
                let _guard = lock.lock().await;
                t.stage(text!("game.stage.java", "Downloading Java {major}", major = p.major));
                let plan = download::plan(&ctx, need).await?;
                ctx.net.fetch_all(plan.downloads.clone(), &t.phase(0.0, 0.9)).await?;
                plan.finish(&ctx).await
            }))
        },
    );
    r.add(
        "java.remove",
        Scope::System,
        "Delete a Java runtime that Pumice downloaded. It comes back when a game needs it.",
        |ctx, p: JavaPathParams| async move {
            fsx::blocking(move || {
                let root = ctx.paths.java();
                let rt = managed(&ctx).into_iter().find(|r| r.path == p.path || p.path.starts_with(&root) && r.path.starts_with(&p.path));
                let rt = rt.ok_or_else(|| {
                    Error::denied("Pumice only removes runtimes that it downloaded")
                        .hint("Uninstall this one with the tool that installed it.")
                })?;
                let dir = rt
                    .path
                    .strip_prefix(&root)
                    .ok()
                    .and_then(|r| r.components().next())
                    .map(|c| root.join(c))
                    .ctx("Finding the runtime")?;
                fsx::remove_all(&dir).map_err(|e| e.context("Removing Java").hint("Close the game that is using it and try again."))?;
                Ok(Ok_::Yes)
            })
            .await
        },
    );
    r.add(
        "java.probe",
        Scope::System,
        "Read the version and architecture of a Java executable or folder.",
        |ctx, p: JavaPathParams| async move { fsx::blocking(move || probe::probe_cached(&ctx, &p.path)).await },
    );
    r.add(
        "java.requirement",
        Scope::InstancesRead,
        "Which Java an instance needs, and which one it would use now.",
        |ctx, p: crate::InstanceParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            requirement(&ctx, &inst).await
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(path: &str, version: &str, arch: &str, vendor: &str, managed: bool) -> JavaRuntime {
        JavaRuntime {
            path: path.into(),
            version: version.into(),
            major: probe::major_of(version).unwrap(),
            arch: arch.into(),
            vendor: vendor.into(),
            managed,
        }
    }

    #[test]
    fn selection() {
        let x64 = |major| Need { major, arch: Arch::X64 };
        let all = [
            rt("/a/8-old", "1.8.0_51", "x64", "Oracle", false),
            rt("/a/8-new", "1.8.0_431", "x64", "Oracle", false),
            rt("/a/8-32", "1.8.0_500", "x86", "Oracle", false),
            rt("/a/17", "17.0.12", "x64", "Eclipse Adoptium", false),
            rt("/m/17", "17.0.8", "x64", "Microsoft", true),
            rt("/a/21-j9", "21.0.9", "x64", "Eclipse OpenJ9", false),
            rt("/a/25", "25.0.2", "arm64", "Oracle", false),
        ];
        let path = |n| pick(&all, n).map(|r| r.path.to_string_lossy().into_owned());
        assert_eq!(path(x64(8)).as_deref(), Some("/a/8-new"));
        assert_eq!(path(Need { major: 8, arch: Arch::X86 }).as_deref(), Some("/a/8-32"));
        assert_eq!(path(x64(17)).as_deref(), Some("/m/17"), "a managed runtime wins over a newer foreign one");
        assert_eq!(path(x64(16)).as_deref(), Some("/m/17"), "17 stands in for 16");
        assert_eq!(path(x64(21)), None, "OpenJ9 is never automatic");
        assert_eq!(path(x64(25)), None, "wrong architecture");
        assert!(x64(8).tolerates(&all[0]) && !x64(8).tolerates(&all[3]));
        assert!(x64(17).tolerates(&all[5]) && !x64(21).tolerates(&all[3]));
    }
}
