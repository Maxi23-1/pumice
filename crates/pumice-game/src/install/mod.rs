//! Installing the game, its loader and its Java.

pub mod files;
pub mod plan;
mod server;

pub use plan::{Plan, load as load_plan};
pub use server::install_server;

use crate::java;
use crate::loaders::{self, fabric, forge, optifine, processors};
use crate::meta::libraries::{self, Selection};
use crate::meta::merge::merge;
use crate::meta::model::{AssetIndex, Logging, VersionJson};
use crate::meta::{self, maven::Coord};
use crate::platform::{Arch, Os, Platform, compare_dotted};
use plan::{AssetMode, PlanFile, SCHEMA};
use pumice_base::instance::{GameKind, InstallState, Loader, LoaderKind, Look};
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use std::time::Duration;

/// Installs share folders, so two of them never run at the same time.
#[derive(Default)]
pub(crate) struct InstallLock(Arc<tokio::sync::Mutex<()>>);

impl InstallLock {
    pub(crate) async fn acquire(ctx: &Ctx, task: &TaskCtx) -> Result<tokio::sync::OwnedMutexGuard<()>> {
        let lock = ctx.ext::<InstallLock>().0.clone();
        if let Ok(g) = lock.clone().try_lock_owned() {
            return Ok(g);
        }
        task.stage(text!("game.stage.waiting", "Waiting for another installation"));
        tokio::select! {
            g = lock.lock_owned() => Ok(g),
            _ = task.cancelled() => Err(Error::cancelled()),
        }
    }
}

/// What an instance should become.
#[derive(Debug, Clone)]
pub struct Target {
    pub mc: String,
    pub loader: Option<Loader>,
}

/// Bring the files of an instance in line with its configuration. With `repair`, every file is
/// read and checked, and install steps run again.
pub async fn install(ctx: &Ctx, instance: &str, repair: bool, task: &TaskCtx) -> Result<()> {
    let inst = ctx.instances.get(instance)?;
    if inst.game == GameKind::Horizon {
        return crate::horizon::install_instance(ctx, &inst, task).await;
    }
    if !repair
        && inst.state == InstallState::Ready
        && let Some(p) = load_plan(ctx, &inst.id).await?
    {
        let meta = ctx.paths.meta();
        if fsx::blocking(move || Ok(p.missing(&meta))).await?.is_none() {
            return Ok(());
        }
    }
    let target = Target { mc: inst.mc_version.clone(), loader: inst.loader.clone() };
    install_target(ctx, &inst.id, target, repair, task).await
}

/// Install `target` and only then switch the instance to it: a failure leaves it as it was.
pub async fn install_target(ctx: &Ctx, instance: &str, target: Target, repair: bool, task: &TaskCtx) -> Result<()> {
    if crate::launch::is_running(ctx, instance) {
        return Err(Error::conflict("The game is running").hint("Close it before changing its files."));
    }
    let _guard = InstallLock::acquire(ctx, task).await?;
    let before = ctx.instances.get(instance)?;
    ctx.instances.update(instance, |i| i.state = InstallState::Installing)?;
    let result = build(ctx, instance, &ctx.paths.game_dir(instance), &target, repair, task).await;
    match result {
        Ok(p) => {
            let file = plan::file(ctx, instance);
            let plan = p.clone();
            let plan = fsx::blocking(move || fsx::write_json(&file, &plan).map(|()| plan)).await?;
            ctx.instances.update(instance, |i| {
                i.mc_version = p.mc_version.clone();
                i.loader = p.loader.clone();
                i.state = InstallState::Ready;
            })?;
            crate::launch::rehearse(ctx, instance, &plan).await;
            Ok(())
        }
        Err(e) => {
            let state = match before.state {
                InstallState::Ready if load_plan(ctx, instance).await?.is_some() && !repair => InstallState::Ready,
                InstallState::NotInstalled if e.is_cancelled() => InstallState::NotInstalled,
                _ => InstallState::Broken,
            };
            ctx.instances.update(instance, |i| i.state = state)?;
            Err(e)
        }
    }
}

/// Everything the loader adds.
struct LoaderPart {
    loader: Loader,
    json: VersionJson,
    forge: Option<forge::Prepared>,
}

/// The files of a vanilla version, for something that is not an instance.
pub(crate) async fn vanilla_files(ctx: &Ctx, mc: &str, work: &Path, task: &TaskCtx) -> Result<Plan> {
    let _guard = InstallLock::acquire(ctx, task).await?;
    build(ctx, "", work, &Target { mc: mc.into(), loader: None }, false, task).await
}

async fn build(ctx: &Ctx, instance: &str, game_dir: &Path, target: &Target, repair: bool, task: &TaskCtx) -> Result<Plan> {
    task.stage(text!("game.stage.metadata", "Reading version information"));
    let vanilla = meta::version_json(ctx, &target.mc).await?;
    let mc = vanilla.id.clone();
    let java_major = meta::java_of(&vanilla);
    let platform = Platform::current();
    let arch = libraries::target_arch(&vanilla.libraries, platform);
    let platform = platform.with_arch(arch);
    let need = java::Need { major: java_major, arch };
    let client = client_download(ctx, &vanilla)?;

    let part = match &target.loader {
        Some(l) => Some(loader_part(ctx, instance, l, &mc, need, &client, task).await?),
        None => None,
    };
    task.check()?;
    let mut merged = part.as_ref().map_or_else(|| vanilla.clone(), |p| merge(&vanilla, &p.json));
    if platform.os == Os::Linux && platform.arch == Arch::Arm64 {
        merged.libraries = libraries::use_stock_lwjgl(&merged.libraries)?;
    }
    let mut sel = libraries::select(&merged.libraries, &platform)?;
    let logging = match safe_logging(&vanilla, &merged, &sel).and_then(|l| l.client) {
        Some(c) => {
            let file = fsx::safe_join(&ctx.paths.assets().join("log_configs"), &c.file.id)?;
            Some((c.argument, Download::new(&c.file.url, file).size(c.file.size).sha1(&c.file.sha1)))
        }
        None => None,
    };
    let tools = match part.as_ref().and_then(|p| p.forge.as_ref()).and_then(|f| f.profile.as_ref()) {
        Some(p) => libraries::select_for_tools(&p.libraries, &platform)?,
        None => vec![],
    };
    find_hashes(ctx, &mut sel).await;

    let (index_id, index) = asset_index(ctx, &merged, task).await?;
    let objects = ctx.paths.assets().join("objects");
    let libs_dir = ctx.paths.libraries();

    // Everything goes into one pool, so that small files fill the gaps between big ones.
    let mut downloads = vec![client.clone()];
    for l in sel.classpath.iter().chain(sel.natives.iter().map(|n| &n.lib)).chain(&tools).filter(|l| !l.url.is_empty()) {
        downloads.push(l.download(&libs_dir)?);
    }
    downloads.extend(files::asset_downloads(&index, &objects)?);
    if let Some((_, d)) = &logging {
        downloads.push(d.clone());
    }
    let java_lock = ctx.ext::<java::JavaLock>().0.clone();
    let java_guard = java_lock.lock().await;
    let mut runtime = java::resolve(ctx, need).await?;
    let java_plan = if runtime.is_none() { Some(java::download::plan(ctx, need).await?) } else { None };
    if let Some(p) = &java_plan {
        downloads.extend(p.downloads.iter().cloned());
    }
    let (root, list) = (ctx.paths.root().to_path_buf(), downloads.clone());
    fsx::blocking(move || files::check_space(&root, &list)).await?;

    task.stage(text!("game.stage.download", "Downloading Minecraft {version}", version = mc));
    ctx.net.fetch_all_with(downloads, &task.phase(0.02, 0.86), repair).await?;
    task.check()?;
    if let Some(p) = java_plan {
        task.stage(text!("game.stage.javaUnpack", "Setting up Java {major}", major = java_major));
        runtime = Some(p.finish(ctx).await?);
    }
    drop(java_guard);
    let runtime = runtime.ctx("Java is missing after its installation")?;

    let mut required = vec![];
    if let Some(f) = part.as_ref().and_then(|p| p.forge.as_ref()) {
        required = run_installer(ctx, f, &merged.id, &mc, &client.dest, &runtime.path, repair, &task.phase(0.87, 0.97)).await?;
    }

    task.stage(text!("game.stage.finish", "Finishing"));
    let meta_dir = ctx.paths.meta();
    let game_dir = game_dir.to_path_buf();
    let strip = part.as_ref().and_then(|p| p.forge.as_ref()).is_some_and(|f| f.strip_signatures);
    let version_type = merged.kind.clone().unwrap_or_else(|| "release".into());
    let args = merged.args();
    let stripped = meta::version_dir(ctx, &merged.id)?.join(format!("{}.jar", merged.id));
    let natives_rel = format!("natives/{}-{}", fsx::sanitize_filename(&mc), arch.as_str());
    let old_format = vanilla.arguments.is_none();
    let mode = if index.map_to_resources {
        AssetMode::Resources
    } else if index.is_virtual {
        AssetMode::Virtual
    } else {
        AssetMode::Objects
    };
    let plan = Plan {
        schema: SCHEMA,
        platform: Platform::current().id(),
        arch,
        mc_version: mc.clone(),
        loader: part.as_ref().map(|p| p.loader.clone()),
        version_id: merged.id.clone(),
        version_type,
        released_ms: vanilla.release_time.as_deref().and_then(meta::parse_time).unwrap_or(0),
        java_major,
        main_class: merged.main_class.clone().ctx("The version file names no main class")?,
        args,
        old_format,
        classpath: vec![],
        required,
        natives: natives_rel.clone(),
        asset_index: index_id.clone(),
        asset_mode: mode,
        logging: logging.map(|(arg, d)| (arg, fsx::rel_str(&meta_dir, &d.dest).unwrap_or_default())),
        installed_at: now_ms(),
    };
    fsx::blocking(move || {
        files::verify_any(&sel.classpath, &libs_dir)?;
        let natives = meta_dir.join(&natives_rel);
        files::extract_natives(&sel.natives, &libs_dir, &natives, repair)?;
        for sub in plan.native_subfolders() {
            std::fs::create_dir_all(fsx::safe_join(&natives, &sub)?)?;
        }
        match mode {
            AssetMode::Resources => files::place_by_name(&index, &objects, &game_dir.join("resources"))?,
            AssetMode::Virtual => {
                let dir = meta_dir.join("assets/virtual").join(fsx::sanitize_filename(&index_id));
                files::place_by_name(&index, &objects, &dir)?;
            }
            AssetMode::Objects => std::fs::create_dir_all(&game_dir)?,
        }
        let mut client_jar = client.dest.clone();
        if strip {
            if repair || !stripped.is_file() {
                forge::strip_signatures(&client_jar, &stripped)?;
            }
            client_jar = stripped;
        }
        let mut classpath = vec![];
        for path in sel.classpath.iter().map(|l| fsx::safe_join(&libs_dir, &l.path)).chain([Ok(client_jar)]) {
            classpath.push(plan_file(&meta_dir, &path?)?);
        }
        Ok(Plan { classpath, ..plan })
    })
    .await
}

fn plan_file(meta: &Path, path: &Path) -> Result<PlanFile> {
    let size = std::fs::metadata(path)
        .map_err(|_| {
            Error::corrupt(format!("{} is missing after the installation", path.file_name().unwrap_or_default().to_string_lossy()))
                .hint("Repair the instance. If that does not help, pick another loader version.")
        })?
        .len();
    Ok(PlanFile { path: fsx::rel_str(meta, path).ctx("Finding a game file")?, size })
}

pub(crate) fn client_download(ctx: &Ctx, v: &VersionJson) -> Result<Download> {
    let c = v.downloads.as_ref().and_then(|d| d.get("client")).with_ctx(|| format!("Minecraft {} has no client to download", v.id))?;
    let dest = meta::version_dir(ctx, &v.id)?.join(format!("{}.jar", v.id));
    Ok(Download::new(&c.url, dest).size(c.size).hash(c.sha1.clone().map(Hash::Sha1)))
}

async fn loader_part(
    ctx: &Ctx,
    instance: &str,
    l: &Loader,
    mc: &str,
    need: java::Need,
    client: &Download,
    task: &TaskCtx,
) -> Result<LoaderPart> {
    let version = loaders::resolve(ctx, l.kind, mc, &l.version).await?;
    let loader = |version| Loader { kind: l.kind, version };
    Ok(match l.kind {
        LoaderKind::Fabric | LoaderKind::Quilt => {
            let (version, json) = fabric::profile(ctx, l.kind, mc, &version, false).await?;
            LoaderPart { loader: loader(version), json, forge: None }
        }
        LoaderKind::Forge | LoaderKind::Neoforge => {
            task.stage(text!("game.stage.loader", "Downloading {name}", name = loaders::display_name(l.kind)));
            let file = forge::installer(ctx, l.kind, mc, &version, &task.phase(0.0, 0.02)).await?;
            let f = forge::prepare(ctx, file).await?;
            let wanted = f.profile.as_ref().map(|p| p.minecraft.as_str()).filter(|m| !m.is_empty());
            if let Some(other) = wanted.filter(|m| *m != mc) {
                return Err(Error::unsupported(format!("{} {version} is for Minecraft {other}, not {mc}", loaders::display_name(l.kind))));
            }
            LoaderPart { loader: loader(version), json: f.json.clone(), forge: Some(f) }
        }
        LoaderKind::Optifine => {
            // Patching needs the game and Java first.
            ctx.net.fetch_all(vec![client.clone()], &task.phase(0.0, 0.01)).await?;
            let runtime = java::ensure_for(ctx, need, &task.phase(0.01, 0.02)).await?;
            let jar = optifine_file(ctx, instance)?;
            let info = optifine::inspect(&jar)?;
            let json = optifine::prepare(ctx, &jar, mc, &client.dest, &runtime.path, task).await?;
            LoaderPart { loader: loader(info.edition), json, forge: None }
        }
    })
}

/// The file the user supplied, kept inside the instance so that repairs work.
fn optifine_file(ctx: &Ctx, instance: &str) -> Result<PathBuf> {
    let dir = ctx.paths.instance(instance).join("optifine");
    std::fs::read_dir(&dir)
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar"))))
        .ok_or_else(|| {
            Error::not_found("The OptiFine file of this instance is missing")
                .hint("Download it again from optifine.net and add it to the instance.")
        })
}

/// Loader files often come without checksums. Their Maven publishes one next to each file.
async fn find_hashes(ctx: &Ctx, sel: &mut Selection) {
    use futures_util::StreamExt;
    let wanted: Vec<(usize, String)> = sel
        .classpath
        .iter()
        .enumerate()
        .filter(|(_, l)| l.sha1.is_none() && l.any_sha1.is_empty() && !l.url.is_empty())
        .map(|(i, l)| (i, l.url.clone()))
        .collect();
    let found: Vec<(usize, Option<String>)> = futures_util::stream::iter(wanted)
        .map(|(i, url)| async move {
            let text = ctx.net.get_text_cached(&format!("{url}.sha1"), Duration::from_secs(365 * 86_400)).await.ok();
            // Some servers append the file name.
            let hash = text.and_then(|t| t.split_whitespace().next().map(str::to_ascii_lowercase));
            (i, hash.filter(|h| pumice_base::store::is_sha1(h)))
        })
        .buffer_unordered(16)
        .collect()
        .await;
    for (i, hash) in found {
        sel.classpath[i].sha1 = hash;
    }
}

/// Mojang's logging file closes the Log4Shell hole. Forge switches it off because it brings its
/// own setup, which is fine only when it also brings a fixed log4j.
fn safe_logging(vanilla: &VersionJson, merged: &VersionJson, sel: &Selection) -> Option<Logging> {
    let own = merged.logging.clone().filter(|l| l.client.is_some());
    if own.is_some() {
        return own;
    }
    let core = sel.classpath.iter().find_map(|l| l.path.strip_prefix("org/apache/logging/log4j/log4j-core/")?.split('/').next());
    if core.is_some_and(|v| compare_dotted(v, "2.15.0").is_lt()) { vanilla.logging.clone() } else { None }
}

async fn asset_index(ctx: &Ctx, v: &VersionJson, task: &TaskCtx) -> Result<(String, AssetIndex)> {
    let r = v.asset_index.as_ref().ctx("The version file names no assets")?;
    let file = fsx::safe_join(&ctx.paths.assets().join("indexes"), &format!("{}.json", r.id))?;
    let d = Download::new(&r.url, &file).sha1(&r.sha1);
    let probe = d.clone();
    if !fsx::blocking(move || Ok(probe.is_intact())).await? {
        ctx.net.fetch(&d, &task.phase(0.0, 0.0)).await?;
    }
    let index = fsx::blocking(move || fsx::read_json(&file)).await?;
    Ok((r.id.clone(), index))
}

/// Remembers a finished processor run, so that a second instance with the same loader is instant.
#[derive(Serialize, Deserialize)]
struct Processed {
    schema: u32,
    installer: u64,
    outputs: Vec<PlanFile>,
}

#[allow(clippy::too_many_arguments)]
async fn run_installer(
    ctx: &Ctx,
    f: &forge::Prepared,
    id: &str,
    mc: &str,
    client: &Path,
    java: &Path,
    repair: bool,
    task: &TaskCtx,
) -> Result<Vec<PlanFile>> {
    let Some(profile) = &f.profile else { return Ok(vec![]) };
    let marker = meta::version_dir(ctx, id)?.join("processed.json");
    let meta_dir = ctx.paths.meta();
    let size = std::fs::metadata(&f.installer)?.len();
    if !repair
        && let Ok(Some(p)) = fsx::read_json_opt::<Processed>(&marker)
        && p.schema == SCHEMA
        && p.installer == size
        && p.outputs.iter().all(|o| std::fs::metadata(meta_dir.join(&o.path)).is_ok_and(|m| m.len() == o.size))
    {
        return Ok(p.outputs);
    }
    // The marker says "finished". While the steps run, it must not exist.
    fsx::remove_all(&marker)?;
    let tmp = ctx.paths.tmp().join(format!("installer-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&tmp)?;
    let job = processors::Job {
        java,
        installer: &f.installer,
        profile,
        client_jar: client,
        mc_version: mc,
        root: &meta_dir,
        libraries: &ctx.paths.libraries(),
        tmp: &tmp,
    };
    let result = processors::run(job, repair, task).await;
    let _ = fsx::remove_all(&tmp);
    result?;

    // What the steps produced is not listed in the version file, but the game looks for it.
    let mut outputs = vec![];
    for v in profile.data.values() {
        let Some(name) = v.client.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else { continue };
        let c = Coord::parse(name)?;
        let path = fsx::safe_join(&ctx.paths.libraries(), &c.path())?;
        if c.ext == "jar" && path.is_file() {
            outputs.push(plan_file(&meta_dir, &path)?);
        }
    }
    let done = Processed { schema: SCHEMA, installer: size, outputs };
    fsx::write_json(&marker, &done)?;
    Ok(done.outputs)
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct LoaderChoice {
    pub kind: LoaderKind,
    /// Exact version. Leave it out for the recommended one.
    #[serde(default)]
    pub version: Option<String>,
}

impl From<LoaderChoice> for Loader {
    fn from(c: LoaderChoice) -> Self {
        Loader { kind: c.kind, version: c.version.unwrap_or_default() }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateParams {
    pub name: String,
    /// Exact version, `latest` or `latest-snapshot`.
    pub mc_version: String,
    #[serde(default)]
    pub loader: Option<LoaderChoice>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub look: Option<Look>,
    /// Download the game now. Otherwise the first launch does it.
    #[serde(default = "yes")]
    pub install: bool,
    /// `horizon` creates a Rust Edition instance. The Minecraft version is then the one its build
    /// plays, whatever `mcVersion` says.
    #[serde(default)]
    pub game: GameKind,
    /// Only for `horizon`: id of a build from `horizon.builds`. Without it, the instance follows the newest.
    #[serde(default)]
    pub build: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InstallParams {
    pub instance: String,
    /// Read and check every file instead of only looking for missing ones.
    #[serde(default)]
    pub repair: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeVersionParams {
    pub instance: String,
    /// Leave it out to keep the current version.
    #[serde(default)]
    pub mc_version: Option<String>,
    /// Loader to install or switch to. Without it, the current loader is kept and moved to the
    /// version recommended for the new Minecraft version.
    #[serde(default)]
    pub loader: Option<LoaderChoice>,
    #[serde(default)]
    pub remove_loader: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OptifineParams {
    pub instance: String,
    /// The jar downloaded from optifine.net.
    pub path: PathBuf,
}

/// Create an instance record from the parameters of `game.create`.
pub async fn create_record(ctx: &Ctx, p: &CreateParams) -> Result<Arc<Instance>> {
    let mut choice = None;
    let (mc, loader) = if p.game == GameKind::Horizon {
        if p.loader.is_some() {
            return Err(Error::invalid("Rust Edition has its own mods and does not use mod loaders"));
        }
        let (mc, build) = crate::horizon::new_instance(ctx, p.build.as_deref()).await?;
        choice = Some(build);
        (mc, None)
    } else {
        let mc = meta::manifest(ctx).await?.resolve(&p.mc_version)?.id.clone();
        let loader = match &p.loader {
            Some(l) if l.kind == LoaderKind::Optifine => {
                return Err(Error::invalid("OptiFine is added after the instance exists")
                    .hint("Create the instance, then add the OptiFine file to it."));
            }
            Some(l) => {
                Some(Loader { kind: l.kind, version: loaders::resolve(ctx, l.kind, &mc, l.version.as_deref().unwrap_or("")).await? })
            }
            None => None,
        };
        (mc, loader)
    };
    let mut inst = Instance::new(String::new(), p.name.trim().to_string(), mc, loader);
    inst.game = p.game;
    inst.group = p.group.clone().filter(|g| !g.trim().is_empty());
    inst.look = p.look.clone().unwrap_or_default();
    if let Some(c) = choice {
        inst.ext.insert("horizon".into(), c);
    }
    ctx.instances.create(inst)
}

async fn change_version(ctx: &Ctx, p: ChangeVersionParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    if inst.game == GameKind::Horizon {
        return Err(Error::unsupported("Rust Edition has its own list of versions").hint("Choose one in the settings of the instance."));
    }
    let mc = match &p.mc_version {
        Some(v) => meta::manifest(ctx).await?.resolve(v)?.id.clone(),
        None => inst.mc_version.clone(),
    };
    let loader = match (p.remove_loader, p.loader, &inst.loader) {
        (true, Some(_), _) => return Err(Error::invalid("Choose a loader or remove it, not both")),
        (true, None, _) => None,
        (_, Some(l), _) if l.kind == LoaderKind::Optifine => {
            return Err(Error::invalid("OptiFine needs the file from optifine.net").hint("Use the OptiFine option of the instance."));
        }
        (_, Some(l), _) => Some(Loader::from(l)),
        (_, None, Some(l)) if l.kind == LoaderKind::Optifine && mc != inst.mc_version => {
            return Err(Error::conflict("OptiFine only works with the Minecraft version it was made for").hint("Remove it first."));
        }
        (_, None, Some(l)) if mc != inst.mc_version => Some(Loader { kind: l.kind, version: String::new() }),
        (_, None, current) => current.clone(),
    };
    // Fail now, with a clear reason, and not after a snapshot was taken.
    let loader = match loader {
        Some(l) => Some(Loader { kind: l.kind, version: loaders::resolve(ctx, l.kind, &mc, &l.version).await? }),
        None => None,
    };
    let title = text!("task.game.changeVersion", "Change {name} to {version}", name = inst.name, version = mc);
    let spec = TaskSpec::new("instance.install", title).subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        let reason = text!("snapshot.reason.version", "Before changing from {from} to {to}", from = inst.mc_version, to = mc);
        pumice_base::hooks::before_change(&ctx, &inst.id, reason).await;
        install_target(&ctx, &inst.id, Target { mc, loader }, false, &t).await?;
        ctx.instances.get(&inst.id)
    }))
}

async fn add_optifine(ctx: &Ctx, p: OptifineParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let path = p.path.clone();
    let info = fsx::blocking(move || optifine::inspect(&path)).await?;
    if info.mc != inst.mc_version {
        return Err(Error::invalid(format!("This OptiFine is for Minecraft {}, and the instance uses {}", info.mc, inst.mc_version)));
    }
    let as_mod = match inst.loader.as_ref().map(|l| l.kind) {
        Some(LoaderKind::Forge | LoaderKind::Neoforge) => true,
        Some(LoaderKind::Fabric | LoaderKind::Quilt) => {
            return Err(Error::unsupported("OptiFine does not work with Fabric or Quilt").hint("Sodium and Iris do the same job there."));
        }
        Some(LoaderKind::Optifine) | None => false,
    };
    let name = fsx::sanitize_filename(&p.path.file_name().unwrap_or_default().to_string_lossy());
    let spec = TaskSpec::new("instance.install", text!("task.game.optifine", "Add OptiFine to {name}", name = inst.name)).subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        pumice_base::hooks::before_change(&ctx, &inst.id, text!("snapshot.reason.optifine", "Before adding OptiFine")).await;
        if as_mod {
            let to = ctx.paths.game_dir(&inst.id).join("mods").join(name);
            fsx::blocking(move || {
                if let Some(d) = to.parent() {
                    std::fs::create_dir_all(d)?;
                }
                fsx::copy_file(&p.path, &to).ctx("Copying OptiFine")
            })
            .await?;
            ctx.events.emit(Event::ContentChanged { instance: inst.id.clone() });
            return ctx.instances.get(&inst.id);
        }
        let dir = ctx.paths.instance(&inst.id).join("optifine");
        fsx::blocking(move || {
            let bytes = std::fs::read(&p.path)?;
            // Only one build at a time: the folder is what a repair reads.
            fsx::remove_all(&dir)?;
            fsx::write_atomic(&dir.join(name), &bytes)
        })
        .await?;
        let target = Target { mc: inst.mc_version.clone(), loader: Some(Loader { kind: LoaderKind::Optifine, version: info.edition }) };
        install_target(&ctx, &inst.id, target, false, &t).await?;
        ctx.instances.get(&inst.id)
    }))
}

pub fn register(r: &mut Registry) {
    r.add(
        "game.create",
        Scope::InstancesWrite,
        "Create an instance and install the game. The task result is the instance.",
        |ctx, p: CreateParams| async move {
            let inst = create_record(&ctx, &p).await?;
            let title = text!("task.game.create", "Install {name}", name = inst.name);
            let spec = TaskSpec::new("instance.install", title).subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                if p.install {
                    install(&ctx, &inst.id, false, &t).await?;
                }
                ctx.instances.get(&inst.id)
            }))
        },
    );
    r.add(
        "game.install",
        Scope::InstancesWrite,
        "Download what an instance is missing, or check and repair every file.",
        |ctx, p: InstallParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            let title = if p.repair {
                text!("task.game.repair", "Repair {name}", name = inst.name)
            } else {
                text!("task.game.create", "Install {name}", name = inst.name)
            };
            let spec = TaskSpec::new("instance.install", title).subject(&inst.id);
            Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
                install(&ctx, &inst.id, p.repair, &t).await?;
                ctx.instances.get(&inst.id)
            }))
        },
    );
    r.add(
        "game.changeVersion",
        Scope::InstancesWrite,
        "Change the Minecraft version or the mod loader of an instance.",
        |ctx, p: ChangeVersionParams| async move { change_version(&ctx, p).await },
    );
    r.add(
        "game.optifine",
        Scope::InstancesWrite,
        "Add OptiFine to an instance from a file downloaded by the user.",
        |ctx, p: OptifineParams| async move { add_optifine(&ctx, p).await },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logging_config_is_only_dropped_for_a_fixed_log4j() {
        let with = |v: Value| -> VersionJson { serde_json::from_value(v).unwrap() };
        let logging = json!({"client": {"argument": "-D=${path}", "file": {"id": "client-1.12.xml", "sha1": "a", "size": 1, "url": "u"}}});
        let core = |v: &str| json!([{"name": format!("org.apache.logging.log4j:log4j-core:{v}")}]);
        let vanilla = with(json!({"id": "1.12.2", "logging": logging, "libraries": core("2.8.1")}));
        let pick = |child: Value| {
            let m = merge(&vanilla, &with(child));
            let sel = libraries::select(&m.libraries, &crate::platform::fake(Os::Linux, Arch::X64, "6")).unwrap();
            safe_logging(&vanilla, &m, &sel).is_some()
        };
        assert!(pick(json!({"id": "fabric", "libraries": []})));
        assert!(pick(json!({"id": "forge-old", "logging": {}, "libraries": []})), "old Forge keeps Mojang's fix");
        assert!(!pick(json!({"id": "forge-new", "logging": {}, "libraries": core("2.15.0")})));
    }
}
