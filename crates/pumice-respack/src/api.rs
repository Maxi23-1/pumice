//! The `respack.*` methods.

use crate::build;
use crate::formats::{self, Format, FormatInfo};
use crate::inspect::{self, PackInfo};
use crate::options;
use crate::pack::Pack;
use crate::plan::{self, PlanFilter, PlanPage};
use crate::project::{self, OutputSettings, OverrideRule, Project};
use crate::{cache, provider, undo};
use pumice_base::prelude::*;
use std::time::Instant;

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[schemars(rename = "RespackTargetInput")]
pub struct TargetInput {
    /// Game version such as `1.21.4`.
    pub mc_version: Option<String>,
    /// Take the version of this instance.
    pub instance: Option<String>,
    /// A pack format, when no version is given or to override its format.
    pub format: Option<Format>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackCreateParams")]
pub struct CreateParams {
    pub name: String,
    #[serde(default)]
    pub target: TargetInput,
    /// Full paths of zips or folders, highest priority first.
    #[serde(default)]
    pub sources: Vec<PathBuf>,
}

/// Fields left out stay as they are.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackUpdateParams")]
pub struct UpdateParams {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub target: Option<TargetInput>,
    /// The complete new list, highest priority first. Packs that stay keep their id and rules.
    #[serde(default)]
    pub sources: Option<Vec<PathBuf>>,
    /// The complete new list of rules.
    #[serde(default)]
    pub overrides: Option<Vec<OverrideRule>>,
    /// The complete new list of paths, folders or patterns to leave out.
    #[serde(default)]
    pub excluded: Option<Vec<String>>,
    #[serde(default)]
    pub output: Option<OutputSettings>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "RespackProjectDelete")]
pub struct ProjectDelete {
    pub id: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackPlanParams")]
pub struct PlanParams {
    /// Project id.
    pub id: String,
    #[serde(default)]
    pub filter: PlanFilter,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackInspectParams")]
pub struct InspectParams {
    /// Full path of a pack, or the name inside `resourcepacks` when an instance is given.
    pub path: String,
    #[serde(default)]
    pub instance: Option<String>,
    /// Version to check against. Defaults to the version of the instance.
    #[serde(default)]
    pub mc_version: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackFromInstanceParams")]
pub struct FromInstanceParams {
    pub instance: String,
    /// Name of the project. Defaults to the name of the instance.
    #[serde(default)]
    pub name: Option<String>,
    /// Only these files of `resourcepacks`, also when they are not selected in the game. Their
    /// order is that of the game, followed by the others as given.
    #[serde(default)]
    pub files: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackFromInstance")]
pub struct FromInstance {
    pub project: Project,
    /// Active packs that could not be added, such as those of mods.
    pub skipped: Vec<String>,
}

pub fn register(r: &mut Registry) {
    r.add(
        "respack.formats",
        Scope::Basic,
        "Resource pack formats and the game versions that use them, newest first.",
        |_, _: NoParams| async { Ok::<Vec<FormatInfo>, Error>(formats::releases()) },
    );
    r.add("respack.projects", Scope::ContentRead, "Saved merge projects, last edited first.", |ctx, _: NoParams| async move {
        fsx::blocking(move || Ok(project::list(&ctx))).await
    });
    // Sources can be anywhere on the disk, so plugins may not choose them.
    r.add("respack.create", Scope::System, "Create a merge project from resource packs.", |ctx, p: CreateParams| async move {
        fsx::blocking(move || create(&ctx, p)).await
    });
    r.add("respack.update", Scope::System, "Change the packs, rules or settings of a merge project.", |ctx, p: UpdateParams| async move {
        fsx::blocking(move || update(&ctx, p)).await
    });
    r.add(
        "respack.delete",
        Scope::ContentWrite,
        "Move a merge project to the trash. The packs stay.",
        |ctx, p: ProjectDelete| async move {
            fsx::blocking(move || project::delete(&ctx, &p.id, p.permanent)).await?;
            Ok(Ok_::Yes)
        },
    )
    .destructive();
    r.add(
        "respack.plan",
        Scope::ContentRead,
        "What a merge would contain: conflicts, chosen files and warnings, page by page.",
        |ctx, p: PlanParams| async move { fsx::blocking(move || plan_page(&ctx, &p)).await },
    );
    r.add("respack.build", Scope::System, "Write the merged pack into an instance or to a file.", build::start)
        .yields::<build::BuildReport>();
    r.add("respack.undo", Scope::ContentWrite, "Take a pack that was just built or installed out of its instance again.", undo::undo);
    r.add(
        "respack.inspect",
        Scope::ContentRead,
        "Describe one resource pack: versions, resolution, contents and problems.",
        |ctx, p: InspectParams| async move { fsx::blocking(move || inspect_pack(&ctx, &p)).await },
    );
    r.add(
        "respack.fromInstance",
        Scope::ContentWrite,
        "Create a merge project from the resource packs selected in an instance, in the same order.",
        |ctx, p: FromInstanceParams| async move { fsx::blocking(move || from_instance(&ctx, &p)).await },
    );
}

fn resolve_target(ctx: &Ctx, t: &TargetInput) -> Result<project::Target> {
    let version = match (&t.mc_version, &t.instance) {
        (Some(v), _) => Some(v.clone()),
        (None, Some(i)) => Some(ctx.instances.find(i)?.mc_version.clone()),
        (None, None) => None,
    };
    project::target(ctx, version.as_deref(), t.format)
}

fn create(ctx: &Ctx, p: CreateParams) -> Result<Project> {
    let target = resolve_target(ctx, &p.target)?;
    let instance = p.target.instance.as_deref().map(|i| ctx.instances.find(i)).transpose()?.map(|i| i.id.clone());
    create_with(ctx, &p.name, target, instance, &p.sources)
}

/// The project file is only created once the packs are known to be good.
fn create_with(ctx: &Ctx, name: &str, target: project::Target, instance: Option<String>, sources: &[PathBuf]) -> Result<Project> {
    let mut p = project::create(ctx, name, target)?;
    p.instance = instance;
    match project::set_sources(&mut p, sources).and_then(|()| project::save(ctx, &mut p)) {
        Ok(()) => Ok(p),
        Err(e) => {
            let _ = std::fs::remove_file(ctx.paths.root().join("respack").join(format!("{}.json", p.id)));
            Err(e)
        }
    }
}

fn update(ctx: &Ctx, u: UpdateParams) -> Result<Project> {
    let mut p = project::load(ctx, &u.id)?;
    if let Some(n) = u.name {
        p.name = n.trim().to_string();
    }
    if let Some(t) = u.target {
        p.target = resolve_target(ctx, &t)?;
        if let Some(i) = t.instance {
            p.instance = Some(ctx.instances.find(&i)?.id.clone());
        }
    }
    if let Some(s) = u.sources {
        project::set_sources(&mut p, &s)?;
    }
    if let Some(o) = u.overrides {
        p.overrides = o;
    }
    if let Some(e) = u.excluded {
        p.excluded = e;
    }
    if let Some(o) = u.output {
        p.output = o;
    }
    project::save(ctx, &mut p)?;
    Ok(p)
}

fn plan_page(ctx: &Ctx, p: &PlanParams) -> Result<PlanPage> {
    let started = Instant::now();
    let plan = plan::compute(ctx, project::load(ctx, &p.id)?)?;
    Ok(plan::page(&plan, &p.filter, started))
}

fn inspect_pack(ctx: &Ctx, p: &InspectParams) -> Result<PackInfo> {
    let instance = p.instance.as_deref().map(|i| ctx.instances.find(i)).transpose()?;
    let version = p.mc_version.as_deref().or(instance.as_ref().map(|i| i.mc_version.as_str()));
    // Versions without resource packs, or unknown ones, still allow looking at the pack.
    let target = version.and_then(|v| formats::format_of(ctx, v).ok()).map(|l| l.format);
    let (path, url) = match &instance {
        Some(i) => {
            let folder = ctx.paths.game_dir(&i.id).join("resourcepacks");
            let name = p.path.strip_prefix("resourcepacks/").unwrap_or(&p.path);
            (fsx::safe_join(&folder, name)?, format!("/respack/_instance/{}/{}", i.id, plan::encode(name)))
        }
        None => {
            let path = PathBuf::from(&p.path);
            if !path.is_absolute() {
                return Err(Error::invalid("Give the full path of the pack"));
            }
            let token = provider::token(ctx, &path);
            (path, format!("/respack/_file/{token}"))
        }
    };
    // A list of packs is described once and rarely again, so the pack is not kept open.
    let pack = Pack::open(&path)?;
    let version = fsx::mtime_ms(&path).unwrap_or(0);
    Ok(inspect::describe(&pack, target, format!("{url}/pack.png?v={version:x}")))
}

fn from_instance(ctx: &Ctx, p: &FromInstanceParams) -> Result<FromInstance> {
    let instance = ctx.instances.find(&p.instance)?;
    let game = ctx.paths.game_dir(&instance.id);
    let target = project::target(ctx, Some(&instance.mc_version), None)?;
    let text = std::fs::read(game.join("options.txt")).unwrap_or_default();
    let mut skipped = Vec::new();
    let mut sources = Vec::new();
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let wanted = p.files.as_ref().map(|l| l.iter().map(|f| f.strip_prefix("resourcepacks/").unwrap_or(f)).collect::<Vec<_>>());
    // The file lists the lowest priority first.
    for id in options::active(&text).into_iter().rev() {
        let name = options::file_name(&id, target.format.major).unwrap_or("");
        if wanted.as_ref().is_some_and(|w| !w.iter().any(|f| same(f, name))) {
            continue;
        }
        let file = options::file_name(&id, target.format.major).and_then(|n| fsx::safe_join(&game.join("resourcepacks"), n).ok());
        match file.filter(|f| cache::open(ctx, f).is_ok()) {
            Some(f) => sources.push(f),
            None if id == "vanilla" => {}
            None => skipped.push(id),
        }
    }
    for f in wanted.into_iter().flatten() {
        let path = fsx::safe_join(&game.join("resourcepacks"), f)?;
        let known = sources.iter().any(|s| s.file_name().is_some_and(|n| same(&n.to_string_lossy(), f)));
        match cache::open(ctx, &path) {
            Ok(_) if !known => sources.push(path),
            Ok(_) => {}
            Err(_) => skipped.push(f.to_string()),
        }
    }
    if sources.is_empty() {
        return Err(Error::not_found(format!("{} has no resource packs selected", instance.name))
            .hint("Select them in the game, or create the project by hand."));
    }
    let name = p.name.as_deref().unwrap_or(&instance.name);
    let project = create_with(ctx, name, target, Some(instance.id.clone()), &sources)?;
    Ok(FromInstance { project, skipped })
}
