//! Horizon, the unofficial community rewrite of the game in Rust. People see it as "Rust Edition".
//!
//! The project documents a Launch API and a Content API for launchers like this one, and a command
//! line for everything else; this module follows them. The game's own files are prepared from the
//! player's copy. Accounts follow the rules of the Java Edition in Pumice: offline ones are for people who
//! own the game, which `pumice_accounts::for_launch` looks at, and the game then plays without a session,
//! as it does by itself when nobody signs in. Everything lives in this folder, so that it can be removed
//! without touching anything else.

mod builds;
mod catalogue;
mod graphics;
mod lists;
mod mods;
mod play;
mod source;
mod tool;

pub use builds::{HorizonBuild, HorizonNews, install_instance};
pub use play::{BackUpWorlds, start};

use crate::InstanceParams;
use crate::platform::{Arch, Os, Platform};
use pumice_accounts::LaunchAccount;
use pumice_base::instance::GameKind;
use pumice_base::prelude::*;

const SOURCE: &str = "https://github.com/horizon-rust/horizon";

fn root(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("horizon")
}

fn asset(p: &Platform) -> Option<&'static str> {
    Some(match (p.os, p.arch) {
        (Os::Windows, Arch::X64) => "horizon-windows-x64.zip",
        (Os::Windows, Arch::Arm64) => "horizon-windows-arm64.zip",
        (Os::Macos, Arch::Arm64) => "horizon-macos-arm64.zip",
        (Os::Macos, Arch::X64) => "horizon-macos-x64.zip",
        (Os::Linux, Arch::X64) if !p.musl => "horizon-linux-x86_64.tar.gz",
        _ => return None,
    })
}

fn supported() -> Result<()> {
    let p = Platform::current();
    if asset(p).is_some() && tool::supported() {
        return Ok(());
    }
    Err(Error::unsupported(format!("Rust Edition has no version for this computer ({})", p.id())))
}

/// Proof that there is an account that may play. Everything that downloads, prepares, builds or starts
/// asks for it.
#[derive(Debug, Clone, Copy)]
struct Owner(());

/// `for_launch` is what gives out accounts, and it refuses the ones that may not play.
fn owner(_: &LaunchAccount) -> Owner {
    Owner(())
}

/// The same for the account that an instance plays with.
async fn owner_of(ctx: &Ctx, inst: &Instance) -> Result<Owner> {
    Ok(owner(&pumice_accounts::for_launch(ctx, inst.overrides.account.as_deref()).await?))
}

/// Add the catalogue to the ones that people search.
pub fn init(ctx: &Ctx) {
    if supported().is_ok() {
        pumice_content::source::add(ctx, Arc::new(source::Catalogue));
    }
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

fn horizon_instance(ctx: &Ctx, instance: &str) -> Result<Arc<Instance>> {
    let i = ctx.instances.find(instance)?;
    if i.game == GameKind::Horizon {
        return Ok(i);
    }
    Err(Error::invalid(format!("{} is not a Rust Edition instance", i.name)))
}

/// Keep the choice of a new instance. `build` is an id of `horizon.builds`, or nothing for the newest.
pub async fn new_instance(ctx: &Ctx, build: Option<&str>) -> Result<(String, Value)> {
    supported()?;
    let b = match build {
        Some(id) => builds::find(ctx, id).await?,
        None => builds::newest(ctx, false).await?,
    };
    let mc = match b.minecraft {
        Some(v) => v,
        // The installation corrects it.
        None => crate::meta::manifest(ctx).await?.latest.release.clone(),
    };
    Ok((mc, json!(builds::Choice { pin: build.map(str::to_owned), ..Default::default() })))
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonStatus {
    /// There is a version for this computer.
    pub supported: bool,
    pub reason: Option<Text>,
    pub source: String,
    pub notice: Text,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct HorizonBuildsParams {
    /// Ask the server again, although the list is only some minutes old.
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonBuildParams {
    pub build: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonChooseParams {
    pub instance: String,
    /// Id of a build. Leave it out to follow the newest one.
    #[serde(default)]
    pub build: Option<String>,
}

/// What an instance plays, and what could change.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonState {
    /// It follows the newest build.
    pub follows: bool,
    pub build: Option<HorizonBuild>,
    /// The build before, to go back to.
    pub previous: Option<HorizonBuild>,
    /// A newer build that the next start takes.
    pub update: Option<HorizonBuild>,
    /// Names of the mods that keep the instance on its build, because they do not work with the newer one.
    pub held_by: Vec<String>,
    pub held_build: Option<HorizonBuild>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonProjectParams {
    pub id: String,
    #[serde(default)]
    pub instance: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonAddParams {
    pub instance: String,
    /// Ids of the catalogue.
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonUpdateParams {
    pub instance: String,
    /// Ids of the catalogue. Everything when empty.
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonFileParams {
    pub instance: String,
    /// `file` of `horizon.mods`.
    pub file: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonToggleParams {
    pub instance: String,
    pub file: String,
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonTrustParams {
    /// Whether mods with full access to the computer may be built and run.
    pub trusted: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonPackParams {
    /// Id of a modpack in the catalogue.
    pub id: String,
    /// Name of the new instance. The one of the modpack by default.
    #[serde(default)]
    pub name: Option<String>,
}

async fn state(ctx: &Ctx, instance: &str) -> Result<HorizonState> {
    let i = horizon_instance(ctx, instance)?;
    let c = builds::choice(&i);
    let list = lists::releases(ctx, false).await;
    let all = builds::describe(ctx, list.as_ref().ok());
    let find = |id: &Option<String>| id.as_ref().and_then(|id| all.iter().find(|b| b.id == *id)).cloned();
    let held = c.held.as_ref().map(|h| h.build.clone());
    let newest = all.iter().find(|b| b.latest).cloned();
    let update = newest.filter(|n| c.pin.is_none() && c.build.as_ref().is_some_and(|b| *b != n.id) && held.as_ref() != Some(&n.id));
    let index = if c.held.is_some() { catalogue::index(ctx, &TaskCtx::silent()).await.ok() } else { None };
    let name = |id: &String| index.as_ref().and_then(|i| i.project(id)).map_or_else(|| id.clone(), |p| p.name.clone());
    Ok(HorizonState {
        follows: c.pin.is_none(),
        build: find(&c.build),
        previous: find(&c.previous).filter(|p| Some(&p.id) != c.build.as_ref()),
        update,
        held_by: c.held.iter().flat_map(|h| &h.because).map(name).collect(),
        held_build: find(&held),
    })
}

fn task<F, Fut, R>(ctx: &Ctx, kind: &'static str, title: Text, inst: &Instance, work: F) -> Result<TaskInfo>
where
    F: FnOnce(Ctx, Arc<Instance>, TaskCtx) -> Fut + Send + 'static,
    Fut: Future<Output = Result<R>> + Send + 'static,
    R: Serialize + Send + 'static,
{
    supported()?;
    pumice_base::hooks::not_running(ctx, &inst.id)?;
    let id = inst.id.clone();
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new(kind, title).subject(&inst.id), move |ctx, t| async move {
        let inst = ctx.instances.get(&id)?;
        let done = work(ctx.clone(), inst, t).await;
        ctx.events.emit(Event::ContentChanged { instance: id });
        done
    }))
}

fn choose(ctx: &Ctx, p: HorizonChooseParams) -> Result<TaskInfo> {
    let inst = horizon_instance(ctx, &p.instance)?;
    let title = text!("task.horizon.choose", "Change the version of {name}", name = inst.name);
    task(ctx, "instance.install", title, &inst, move |ctx, inst, t| async move {
        if let Some(b) = &p.build {
            builds::find(&ctx, b).await?;
        }
        pumice_base::hooks::before_change(&ctx, &inst.id, text!("snapshot.reason.horizon", "Before changing the version of Rust Edition"))
            .await;
        let before = builds::choice(&inst);
        builds::set_choice(&ctx, &inst.id, |c| (c.pin, c.held) = (p.build, None))?;
        let inst = ctx.instances.get(&inst.id)?;
        let done = match owner_of(&ctx, &inst).await {
            Ok(o) => builds::ready(&ctx, &inst, o, builds::Move::Insist, &t).await,
            Err(e) => Err(e),
        };
        match done {
            Ok(_) => state(&ctx, &inst.id).await,
            Err(e) => {
                builds::set_choice(&ctx, &inst.id, |c| (c.pin, c.held) = (before.pin, before.held))?;
                Err(e)
            }
        }
    })
}

async fn from_pack(ctx: &Ctx, p: HorizonPackParams) -> Result<TaskInfo> {
    supported()?;
    let own = owner(&pumice_accounts::for_launch(ctx, None).await?);
    let index = catalogue::index(ctx, &TaskCtx::silent()).await?;
    let pack = index
        .project(&p.id)
        .filter(|x| x.kind() == Some(mods::HorizonKind::Modpack))
        .ok_or_else(|| Error::not_found("This is not in the catalogue of Rust Edition"))?;
    let name = p.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| pack.name.clone());
    let (mc, choice) = new_instance(ctx, None).await?;
    let mut inst = Instance::new(String::new(), name, mc, None);
    inst.game = GameKind::Horizon;
    inst.look.icon = pack.icon.clone();
    inst.ext.insert("horizon".into(), choice);
    let inst = ctx.instances.create(inst)?;
    let title = text!("task.game.create", "Install {name}", name = inst.name);
    task(ctx, "instance.install", title, &inst, move |ctx, inst, t| async move {
        let choice = builds::ready(&ctx, &inst, own, builds::Move::Stay, &t.phase(0.0, 0.6)).await?;
        let build = choice.build.ctx("The installation did not finish")?;
        t.stage(text!("horizon.stage.get", "Getting {name}", name = inst.name));
        mods::unpack(&ctx, &inst, &p.id, &build, &t).await?;
        builds::ready(&ctx, &inst, own, builds::Move::Stay, &t.phase(0.7, 1.0)).await?;
        ctx.instances.get(&inst.id)
    })
}

/// The build that searching compares with: the one of the instance, or the newest known.
async fn build_of(ctx: &Ctx, instance: Option<&str>) -> Option<String> {
    let own = instance.and_then(|i| ctx.instances.find(i).ok()).and_then(|i| {
        let c = builds::choice(&i);
        c.build.or(c.pin)
    });
    match own {
        Some(b) => Some(b),
        None => builds::describe(ctx, lists::releases_known(ctx).await.as_ref()).into_iter().find(|b| b.latest).map(|b| b.id),
    }
}

async fn content(ctx: &Ctx, instance: &str) -> Result<mods::HorizonContent> {
    let inst = horizon_instance(ctx, instance)?;
    // Without a network the names of the files have to do.
    let index = catalogue::index(ctx, &TaskCtx::silent()).await.ok();
    let c = ctx.clone();
    fsx::blocking(move || mods::list(&c, &inst, index.as_deref())).await
}

pub fn register(r: &mut Registry) {
    r.add("horizon.status", Scope::Basic, "Whether Rust Edition works on this computer.", |_, _: NoParams| async move {
        Ok::<_, Error>(HorizonStatus {
            supported: supported().is_ok(),
            reason: supported().err().map(|_| text!("horizon.unsupported", "There is no version for this computer.")),
            source: SOURCE.into(),
            notice: text!(
                "horizon.notice.what",
                "Made by the Horizon project, not by Mojang or Microsoft. It opens your worlds and joins the same servers. Java mods do not run here: it has its own."
            ),
        })
    });
    r.add(
        "horizon.builds",
        Scope::Basic,
        "Versions of Rust Edition: the ones that can be downloaded and the installed ones, newest first.",
        |ctx, p: HorizonBuildsParams| async move {
            supported()?;
            let list = lists::releases(&ctx, p.refresh).await;
            let all = builds::describe(&ctx, list.as_ref().ok());
            match list {
                Err(e) if all.is_empty() => Err(e),
                _ => Ok(all),
            }
        },
    );
    r.add(
        "horizon.news",
        Scope::Basic,
        "What came with a version, in few words. `null` when nobody wrote it down.",
        |ctx, p: HorizonBuildParams| async move { Ok::<_, Error>(builds::news(&ctx, &p.build).await) },
    );
    r.add(
        "horizon.state",
        Scope::InstancesRead,
        "The version an instance plays, and what could change.",
        |ctx, p: InstanceParams| async move { state(&ctx, &p.instance).await },
    );
    r.add(
        "horizon.choose",
        Scope::InstancesWrite,
        "Make an instance play a certain version, or follow the newest one. Its mods are built again.",
        |ctx, p: HorizonChooseParams| async move { choose(&ctx, p) },
    )
    .yields::<HorizonState>();
    r.add(
        "horizon.search",
        Scope::ContentRead,
        "Search the mods, packs and shaders made for Rust Edition.",
        |ctx, p: catalogue::HorizonSearch| async move {
            let index = catalogue::index(&ctx, &TaskCtx::silent()).await?;
            let build = build_of(&ctx, p.instance.as_deref()).await;
            Ok::<_, Error>(catalogue::search(&index, &p, build.as_deref()))
        },
    );
    r.add("horizon.project", Scope::ContentRead, "Everything about one mod, pack or shader.", |ctx, p: HorizonProjectParams| async move {
        let index = catalogue::index(&ctx, &TaskCtx::silent()).await?;
        let build = build_of(&ctx, p.instance.as_deref()).await;
        catalogue::details(&index, &p.id, build.as_deref())
    });
    r.add(
        "horizon.mods",
        Scope::ContentRead,
        "Mods, resource packs and shaders of a Rust Edition instance.",
        |ctx, p: InstanceParams| async move { content(&ctx, &p.instance).await },
    );
    r.add(
        "horizon.add",
        Scope::ContentWrite,
        "Add things from the catalogue with everything they need, switched on and ready for the next start.",
        |ctx, p: HorizonAddParams| async move {
            let inst = horizon_instance(&ctx, &p.instance)?;
            let title = text!("task.horizon.add", "Add mods to {name}", name = inst.name);
            task(&ctx, "content.install", title, &inst, move |ctx, inst, t| async move {
                pumice_base::hooks::before_change(&ctx, &inst.id, text!("snapshot.reason.horizonMods", "Before changing the mods")).await;
                mods::add(&ctx, &inst, owner_of(&ctx, &inst).await?, &p.ids, &t).await
            })
        },
    )
    .yields::<mods::HorizonContent>();
    r.add("horizon.updateMods", Scope::ContentWrite, "Take newer versions from the catalogue.", |ctx, p: HorizonUpdateParams| async move {
        let inst = horizon_instance(&ctx, &p.instance)?;
        let title = text!("task.horizon.updateMods", "Update the mods of {name}", name = inst.name);
        task(&ctx, "content.update", title, &inst, move |ctx, inst, t| async move {
            pumice_base::hooks::before_change(&ctx, &inst.id, text!("snapshot.reason.horizonMods", "Before changing the mods")).await;
            mods::update(&ctx, &inst, owner_of(&ctx, &inst).await?, &p.ids, &t).await
        })
    })
    .yields::<mods::HorizonContent>();
    r.add(
        "horizon.rebuild",
        Scope::ContentWrite,
        "Try again to build the mods that could not be built.",
        |ctx, p: InstanceParams| async move {
            let inst = horizon_instance(&ctx, &p.instance)?;
            let title = text!("task.horizon.rebuild", "Build the mods of {name}", name = inst.name);
            task(&ctx, "content.install", title, &inst, |ctx, inst, t| async move {
                mods::rebuild(&ctx, &inst, owner_of(&ctx, &inst).await?, &t).await
            })
        },
    )
    .yields::<mods::HorizonContent>();
    r.add(
        "horizon.toggle",
        Scope::ContentWrite,
        "Switch a mod, resource pack or shader on or off.",
        |ctx, p: HorizonToggleParams| async move {
            let inst = horizon_instance(&ctx, &p.instance)?;
            pumice_base::hooks::not_running(&ctx, &inst.id)?;
            let game = ctx.paths.game_dir(&inst.id);
            fsx::blocking(move || mods::toggle(&game, &p.file, p.enabled)).await?;
            ctx.events.emit(Event::ContentChanged { instance: inst.id.clone() });
            content(&ctx, &inst.id).await
        },
    );
    r.add("horizon.remove", Scope::ContentWrite, "Remove a mod, resource pack or shader.", |ctx, p: HorizonFileParams| async move {
        let inst = horizon_instance(&ctx, &p.instance)?;
        let title = text!("task.horizon.remove", "Remove from {name}", name = inst.name);
        task(&ctx, "content.remove", title, &inst, move |ctx, inst, t| async move {
            pumice_base::hooks::before_change(&ctx, &inst.id, text!("snapshot.reason.horizonMods", "Before changing the mods")).await;
            mods::remove(&ctx, &inst, &p.file, &t).await?;
            content(&ctx, &inst.id).await
        })
    })
    .yields::<mods::HorizonContent>();
    r.add(
        "horizon.trust",
        Scope::System,
        "Allow or forbid mods that have full access to this computer. For a person who was told what it means.",
        |ctx, p: HorizonTrustParams| async move { mods::set_trusted(&ctx, p.trusted).map(|()| Ok_::Yes) },
    );
    r.add(
        "horizon.createFromPack",
        Scope::InstancesWrite,
        "Make an instance from a modpack of the catalogue.",
        |ctx, p: HorizonPackParams| async move { from_pack(&ctx, p).await },
    )
    .yields::<Instance>();
    r.add(
        "horizon.graphics",
        Scope::InstancesRead,
        "How the game looks: the presets, and which one is set.",
        |ctx, p: InstanceParams| async move {
            let inst = horizon_instance(&ctx, &p.instance)?;
            graphics::get(&ctx, &inst)
        },
    );
    r.add("horizon.setGraphics", Scope::InstancesWrite, "Set a graphics preset.", |ctx, p: graphics::HorizonGraphicsParams| async move {
        let inst = horizon_instance(&ctx, &p.instance)?;
        pumice_base::hooks::not_running(&ctx, &inst.id)?;
        graphics::set(&ctx, &inst, p.preset)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn offline_accounts_follow_the_rule_of_java() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let inst = Instance::new("r".into(), "R".into(), "26.4.1".into(), None);
        assert_eq!(owner_of(&ctx, &inst).await.unwrap_err().code, ErrorCode::AuthRequired, "nobody is there");
        let mut r = Registry::default();
        pumice_accounts::register(&mut r);
        let steve = || json!({ "name": "Steve" });
        assert!(r.call(&ctx, "accounts.addOffline", steve()).await.is_err(), "nobody said that they own the game");
        // Which of the two proofs is asked for depends on whether the build can sign in.
        ctx.settings.update(|s| s.owns_game = true).unwrap();
        if r.call(&ctx, "accounts.addOffline", steve()).await.is_ok() {
            assert!(owner_of(&ctx, &inst).await.is_ok());
            ctx.settings.update(|s| s.owns_game = false).unwrap();
            assert_eq!(owner_of(&ctx, &inst).await.unwrap_err().code, ErrorCode::PermissionDenied, "looked at again before playing");
        }
    }

    /// Every step of a player. `PUMICE_HOME` is kept, so that a second run is quick. The words in
    /// `HORIZON_TRY` are ids of the catalogue. A window appears for some seconds.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "downloads and compiles for minutes, and starts the game"]
    async fn live_choose_add_and_play() {
        use crate::launch::LaunchRequest;
        use pumice_base::events::GamePhase;
        let ctx = App::for_tests(Path::new(&std::env::var("PUMICE_HOME").expect("PUMICE_HOME")));
        let a = LaunchAccount {
            id: "1".into(),
            name: "Tester".into(),
            uuid: "069a79f444e94726a5befca90e38aaf5".into(),
            access_token: "none".into(),
            user_type: std::env::var("HORIZON_USER").unwrap_or("legacy".into()),
            xuid: String::new(),
            client_id: "c".into(),
            offline: true,
        };
        let own = owner(&a);
        let t = TaskCtx::silent();
        let id = match ctx.instances.find("rust") {
            Ok(i) => i.id.clone(),
            Err(_) => {
                let (mc, choice) = new_instance(&ctx, None).await.unwrap();
                let mut i = Instance::new("rust".into(), "Rust".into(), mc, None);
                i.game = GameKind::Horizon;
                i.ext.insert("horizon".into(), choice);
                ctx.instances.create(i).unwrap().id.clone()
            }
        };
        let at = std::time::Instant::now();
        let inst = ctx.instances.get(&id).unwrap();
        let c = builds::ready(&ctx, &inst, own, builds::Move::Stay, &t).await.unwrap();
        println!("{:?} build {:?}", at.elapsed(), c.build);
        mods::set_trusted(&ctx, true).unwrap();
        let ids: Vec<String> = std::env::var("HORIZON_TRY").unwrap_or_default().split_whitespace().map(str::to_owned).collect();
        let have = content(&ctx, &id).await.unwrap().items;
        let ids: Vec<_> = ids.into_iter().filter(|i| !have.iter().any(|h| h.id == *i)).collect();
        if !ids.is_empty() {
            let inst = ctx.instances.get(&id).unwrap();
            println!("{:?}", mods::add(&ctx, &inst, own, &ids, &t).await.map(|l| l.needs_build));
        }
        for m in content(&ctx, &id).await.unwrap().items {
            println!("{:?} {} {} {:?} {:?} {:?}", at.elapsed(), m.file, m.version, m.state, m.problem, m.details);
        }
        println!("{:?}", builds::choice(&ctx.instances.get(&id).unwrap()));
        let target = std::env::var("HORIZON_WORLD").ok().map(|folder| pumice_base::events::QuickPlay::World { folder });
        let g =
            crate::launch::launch_as(&ctx, LaunchRequest { instance: id.clone(), target, ..Default::default() }, Some(a)).await.unwrap();
        let s = ctx.ext::<crate::launch::session::Sessions>().get(&g.session).unwrap();
        for _ in 0..600 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if s.state().phase != GamePhase::Starting {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        println!("{:?} {:?}", at.elapsed(), s.state());
        crate::launch::kill(&ctx, &g.session).unwrap();
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if !s.active() {
                break;
            }
        }
        let end = s.state();
        println!("{:?} {end:?}", at.elapsed());
        assert!(end.ready_at.is_some());
        assert_eq!(end.phase, GamePhase::Exited);
    }
}
