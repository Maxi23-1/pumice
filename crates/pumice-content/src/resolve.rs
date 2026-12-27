//! From "install this" to the full list of files, with everything they need.

use crate::compat::findings::Finding;
use crate::compat::{known, vet};
use crate::install::{self, Item, Pick};
use crate::model::*;
use crate::modfile::{ModFile, Relation};
use crate::scan;
use crate::search::{Target, find_installed, same, suits_kind};
use crate::source::{self, LocalFile, VersionQuery};
use crate::state::State;
use crate::{modrinth, stores};
use futures_util::StreamExt;
use pumice_base::content::{ContentEntry, ContentKind, Origin};
use pumice_base::hooks;
use pumice_base::instance::LoaderKind;
use pumice_base::prelude::*;
use std::collections::{HashMap, HashSet};

/// Projects that do the same job, so having one is enough: Fabric API and Quilt's own version.
const EQUIVALENT: &[(&str, &str)] = &[("P7dR8mSH", "qvIfYCYJ")];
/// Longest chain of dependencies followed. Real ones have three or four links.
const MAX_LEVELS: usize = 20;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallItem {
    pub provider: String,
    /// Id or slug.
    pub project_id: String,
    /// Leave out to get the best version for the instance.
    #[serde(default)]
    pub version_id: Option<String>,
    /// For projects that ship as several kinds, such as a mod and a data pack.
    #[serde(default)]
    pub kind: Option<ContentKind>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallParams {
    pub instance: String,
    pub items: Vec<InstallItem>,
    /// Only work out what would happen.
    #[serde(default)]
    pub dry_run: bool,
    /// Go ahead although the plan has serious problems.
    #[serde(default)]
    pub force: bool,
    /// Do not look for dependencies.
    #[serde(default)]
    pub skip_dependencies: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepReason {
    Requested,
    Dependency,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    pub title: String,
    pub version: String,
    pub channel: Channel,
    pub kind: ContentKind,
    pub file_name: String,
    pub size: u64,
    pub icon_url: Option<String>,
    pub reason: StepReason,
    /// Titles of the projects that need it.
    pub required_by: Vec<String>,
    /// Path of the installed file it replaces.
    pub replaces: Option<String>,
    /// The newest version, when an older one was picked because of `because`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub because: Option<Text>,
}

/// An update that was left out, because the game would not start with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HeldUpdate {
    pub title: String,
    pub path: String,
    pub version: String,
    pub because: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OptionalStep {
    pub provider: String,
    pub project_id: String,
    pub title: String,
    pub icon_url: Option<String>,
    /// Title of the project that suggests it.
    pub suggested_by: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanProblemKind {
    /// No version for this game version and loader.
    NoVersion,
    /// The instance has no mod loader.
    NoLoader,
    /// The author only allows downloads from the website.
    Blocked,
    Incompatible,
    /// A dependency that is hosted somewhere else.
    External,
    /// The project does not exist any more.
    Gone,
    /// Made for another game version; will probably work.
    OtherVersion,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlanProblem {
    pub kind: PlanProblemKind,
    pub message: Text,
    /// Title of the project it is about.
    pub subject: String,
    /// Page where the user can solve it.
    pub url: Option<String>,
    /// Stops the install unless `force` is set.
    pub serious: bool,
    /// For a blocked file: the version to pass to `content.awaitDownload` once its page is open.
    pub manual: Option<Pick>,
    /// For a blocked file: another store that has the project and lets it be downloaded.
    pub instead: Option<Pick>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub steps: Vec<PlanStep>,
    /// Installed dependencies that are switched off and will be switched on.
    pub enable: Vec<String>,
    /// Paths of installed files that already cover something needed.
    pub satisfied: Vec<String>,
    pub optional: Vec<OptionalStep>,
    pub problems: Vec<PlanProblem>,
    /// What does not work between the new mods and the installed ones, worst first, see `compat.check`.
    #[serde(default)]
    pub findings: Vec<Finding>,
    #[serde(default)]
    pub held: Vec<HeldUpdate>,
    pub download_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InstallResponse {
    /// With `dryRun`.
    pub plan: Option<InstallPlan>,
    /// Without it. The result of the task is an `InstallOutcome`.
    pub task: Option<TaskInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InstallOutcome {
    pub installed: Vec<ContentEntry>,
    pub plan: InstallPlan,
}

pub async fn install(ctx: &Ctx, p: InstallParams) -> Result<InstallResponse> {
    let inst = ctx.instances.find(&p.instance)?;
    if p.items.is_empty() {
        return Err(Error::invalid("Nothing to install"));
    }
    if p.dry_run {
        let (mut plan, mut items) = plan(ctx, &inst, &p.items, p.skip_dependencies).await?;
        let exact = picked(&p.items, &items);
        vet::plan(ctx, &inst, &mut plan, &mut items, &exact, true).await?;
        return Ok(InstallResponse { plan: Some(plan), task: None });
    }
    let title = text!("task.content.install", "Installing content in {name}", name = inst.name);
    let task = ctx.tasks.spawn(ctx, TaskSpec::new("content.install", title).subject(&inst.id), move |ctx, task| async move {
        run(&ctx, &inst, &p.items, p.skip_dependencies, p.force, &task).await
    });
    Ok(InstallResponse { plan: None, task: Some(task) })
}

pub(crate) async fn run(
    ctx: &Ctx,
    inst: &Instance,
    wants: &[InstallItem],
    alone: bool,
    force: bool,
    task: &TaskCtx,
) -> Result<InstallOutcome> {
    task.stage(text!("task.content.resolve", "Looking for what it needs"));
    let (mut plan, mut items) = plan(ctx, inst, wants, alone).await?;
    if !force && !plan.problems.iter().any(|p| p.serious) {
        let exact = picked(wants, &items);
        vet::plan(ctx, inst, &mut plan, &mut items, &exact, false).await?;
    }
    if !force && let Some(p) = plan.problems.iter().find(|p| p.serious) {
        return Err(Error::conflict(p.message.en.clone()).key(p.message.key.clone()).details(serde_json::to_value(&plan)?));
    }
    task.check()?;
    if !items.is_empty() || !plan.enable.is_empty() {
        let names: Vec<&str> = plan.steps.iter().filter(|s| s.reason == StepReason::Requested).map(|s| s.title.as_str()).take(3).collect();
        hooks::before_change(ctx, &inst.id, text!("timeline.content.install", "Before installing {name}", name = names.join(", "))).await;
    }
    let installed = install::apply(ctx, &inst.id, items, task).await?;
    if !plan.enable.is_empty() {
        crate::manage::set_enabled(ctx, &inst.id, &plan.enable, Some(true)).await?;
    }
    Ok(InstallOutcome { installed, plan })
}

/// Whether somebody asked for exactly this version of each item.
fn picked(wants: &[InstallItem], items: &[Item]) -> Vec<bool> {
    items.iter().map(|i| wants.iter().any(|w| w.version_id.as_ref() == Some(&i.version.id))).collect()
}

/// A project to add, seen from one catalogue.
struct Want {
    provider: String,
    project: String,
    version: Option<String>,
    kind: Option<ContentKind>,
    /// Title of what needs it. None for what the user asked for.
    parent: Option<String>,
}

struct Chosen {
    card: SearchHit,
    version: Version,
    kind: ContentKind,
    required_by: Vec<String>,
    requested: bool,
    replaces: Option<String>,
}

pub async fn plan(ctx: &Ctx, inst: &Instance, wants: &[InstallItem], alone: bool) -> Result<(InstallPlan, Vec<Item>)> {
    if wants.iter().any(|w| source::get(ctx, &w.provider).is_ok_and(|s| s.info(ctx).game.is_some())) {
        return Err(Error::unsupported("Things made for Rust Edition are added with `horizon.add`"));
    }
    let entries = scan::scan(ctx, &inst.id).await?.entries;
    let target = Target::of(inst);
    let mut out = InstallPlan::default();
    let mut chosen: Vec<Chosen> = Vec::new();
    let mut done: HashSet<(String, String)> = HashSet::new();
    let mut optional: Vec<(String, String, String)> = Vec::new();
    // What the installed files are on each catalogue, looked up at most once.
    let mut twins: HashMap<String, HashMap<String, String>> = HashMap::new();

    let mut level: Vec<Want> = wants
        .iter()
        .map(|w| Want {
            provider: w.provider.clone(),
            project: w.project_id.clone(),
            version: w.version_id.clone(),
            kind: w.kind,
            parent: None,
        })
        .collect();
    for _ in 0..MAX_LEVELS {
        if level.is_empty() {
            break;
        }
        let cards = cards(ctx, &level).await?;
        // Decide what is needed before asking for versions, which takes one request each.
        let mut todo: Vec<(Want, SearchHit, Option<String>)> = Vec::new();
        for w in std::mem::take(&mut level) {
            let card = cards
                .get(&w.provider)
                .and_then(|l| l.iter().find(|c| c.project_id == w.project || c.slug.eq_ignore_ascii_case(&w.project)));
            let Some(card) = card.cloned() else {
                if w.parent.is_none() {
                    return Err(Error::not_found(format!("{} is not on {}", w.project, w.provider)));
                }
                out.problems.push(PlanProblem {
                    kind: PlanProblemKind::Gone,
                    message: text!(
                        "content.plan.gone",
                        "{parent} needs a project that does not exist any more.",
                        parent = w.parent.clone().unwrap_or_default()
                    ),
                    subject: w.project,
                    url: None,
                    serious: true,
                    manual: None,
                    instead: None,
                });
                continue;
            };
            match install::runs_here(inst, w.kind.filter(|k| card.kinds.contains(k)).unwrap_or(card.kind), &card.title) {
                // A pack for Rust Edition works without the Java mod that it wants elsewhere.
                Err(_) if w.parent.is_some() => continue,
                other => other?,
            }
            if let Some(c) = chosen
                .iter_mut()
                .find(|c| (c.card.provider == card.provider && c.card.project_id == card.project_id) || same(&c.card, &card))
            {
                c.required_by.extend(w.parent.filter(|p| !c.required_by.contains(p)));
                continue;
            }
            let mut have = find_installed(&entries, &card).or_else(|| equivalent(&entries, &card));
            if have.is_none() && w.parent.is_some() {
                // The same mod may have come from another site, or from a file.
                if !twins.contains_key(&w.provider) {
                    let known = recognise(ctx, inst, &entries, &w.provider).await;
                    twins.insert(w.provider.clone(), known);
                }
                have = twins[&w.provider].get(&card.project_id).and_then(|path| entries.iter().find(|e| e.path == *path)).map(installed);
            }
            if w.parent.is_some()
                && let Some(i) = &have
            {
                let list = if i.enabled { &mut out.satisfied } else { &mut out.enable };
                if !list.contains(&i.path) {
                    list.push(i.path.clone());
                }
                continue;
            }
            if !done.insert((card.provider.clone(), card.project_id.clone())) {
                continue;
            }
            todo.push((w, card, have.map(|i| i.path)));
        }

        let found: Vec<_> = futures_util::stream::iter(todo)
            .map(|(w, card, replaces)| {
                let target = &target;
                async move {
                    // A dependency is the same sort of thing as what needs it, when it can be.
                    let kind = w.kind.filter(|k| card.kinds.contains(k)).unwrap_or(card.kind);
                    let v = pick_version(ctx, target, &w, &card, kind).await;
                    (w, card, kind, replaces, v)
                }
            })
            .buffered(8)
            .collect()
            .await;
        for (w, card, kind, replaces, picked) in found {
            let (version, problem) = picked?;
            out.problems.extend(problem);
            let Some(mut version) = version else { continue };
            let (mut card, mut manual, mut instead) = (card, None, None);
            let at_hand = |v: &Version| v.primary().is_some_and(|f| f.url.is_some() || f.sha1.as_ref().is_some_and(|h| ctx.store.has(h)));
            if !at_hand(&version) {
                match elsewhere(ctx, &target, &version, &card, kind).await {
                    // The very same file, or something only needed by what was asked for.
                    Some((v, c)) if w.parent.is_some() || same_file(&v, &version) => (version, card) = (v, c),
                    other => {
                        instead = other.map(|(v, _)| pick_of(&v));
                        manual = crate::downloads::ManualFile::of(&version).map(|_| pick_of(&version));
                    }
                }
            }
            if !at_hand(&version) {
                out.problems.push(PlanProblem {
                    kind: PlanProblemKind::Blocked,
                    message: text!("content.plan.blocked", "{name} can only be downloaded from its website.", name = card.title.clone()),
                    subject: card.title.clone(),
                    url: version.url.clone().or(card.url.clone()),
                    serious: true,
                    manual,
                    instead,
                });
                continue;
            }
            let already = entries
                .iter()
                .any(|e| e.enabled && e.origin.as_ref().is_some_and(|o| o.provider == version.provider && o.version_id == version.id));
            if already && w.parent.is_none() {
                out.satisfied.extend(replaces);
                continue;
            }
            if !alone {
                for d in &version.dependencies {
                    follow(ctx, d, &version, &card, kind, &mut level, &mut optional, &mut out).await?;
                }
            }
            let requested = w.parent.is_none();
            chosen.push(Chosen { card, version, kind, required_by: w.parent.into_iter().collect(), requested, replaces });
        }
    }

    incompatibilities(ctx, inst, &entries, &chosen, &mut out)?;
    suggest(ctx, &entries, &chosen, optional, &mut out).await;
    let mut items = Vec::new();
    for c in chosen {
        let file = c.version.primary().cloned().unwrap_or_default();
        out.download_size += if file.sha1.as_deref().is_some_and(|h| ctx.store.has(h)) { 0 } else { file.size };
        out.steps.push(PlanStep {
            provider: c.version.provider.clone(),
            project_id: c.version.project_id.clone(),
            version_id: c.version.id.clone(),
            title: c.card.title.clone(),
            version: c.version.number.clone(),
            channel: c.version.channel,
            kind: c.kind,
            file_name: file.name,
            size: file.size,
            icon_url: c.card.icon_url.clone(),
            reason: if c.requested { StepReason::Requested } else { StepReason::Dependency },
            required_by: c.required_by,
            replaces: c.replaces.clone(),
            instead_of: None,
            because: None,
        });
        let mut item = Item::with_card(c.version, &c.card);
        item.kind = Some(c.kind);
        item.dependency = !c.requested;
        item.replaces = c.replaces;
        items.push(item);
    }
    Ok((out, items))
}

fn pick_of(v: &Version) -> Pick {
    Pick { provider: v.provider.clone(), project_id: v.project_id.clone(), version_id: v.id.clone() }
}

fn same_file(a: &Version, b: &Version) -> bool {
    let sha1 = |v: &Version| v.primary().and_then(|f| f.sha1.as_ref()).map(|h| h.to_ascii_lowercase());
    sha1(a).is_some() && sha1(a) == sha1(b)
}

/// Authors who close downloads in one store often leave them open in another. The same file there is
/// best; otherwise the version of the same project that suits the instance.
async fn elsewhere(ctx: &Ctx, t: &Target, v: &Version, card: &SearchHit, kind: ContentKind) -> Option<(Version, SearchHit)> {
    let sha1 = v.primary().and_then(|f| f.sha1.clone()).map(|h| h.to_ascii_lowercase());
    if let (Some(h), "curseforge") = (sha1, v.provider.as_str())
        && let Some(found) = modrinth::by_sha1(ctx, std::slice::from_ref(&h)).await.ok().and_then(|mut m| m.remove(&h))
        && same_file(&found, v)
        && let Some(c) = modrinth::projects(ctx, std::slice::from_ref(&found.project_id)).await.ok().and_then(|mut c| c.pop())
    {
        return Some((found, c));
    }
    let q = t.query(kind);
    for c in stores::twins(ctx, card, &[]).await {
        let Ok(s) = source::get(ctx, &c.provider) else { continue };
        let list = s.versions(ctx, &c.project_id, &q).await.unwrap_or_default();
        let fits = |v: &Version| q.accepts(v) && suits_kind(v, kind) && v.primary().is_some_and(|f| f.url.is_some());
        if let Some(v) = t.choose(list.into_iter().filter(fits).collect()) {
            return Some((v, c));
        }
    }
    None
}

fn installed(e: &ContentEntry) -> Installed {
    Installed {
        path: e.path.clone(),
        version: e.version.clone(),
        version_id: e.origin.as_ref().map(|o| o.version_id.clone()),
        enabled: e.enabled,
    }
}

fn equivalent(entries: &[ContentEntry], card: &SearchHit) -> Option<Installed> {
    let other = EQUIVALENT.iter().find_map(|(a, b)| {
        if card.project_id == *a {
            Some(*b)
        } else if card.project_id == *b {
            Some(*a)
        } else {
            None
        }
    })?;
    entries.iter().find(|e| e.origin.as_ref().is_some_and(|o| o.project_id == other)).map(installed)
}

async fn cards(ctx: &Ctx, level: &[Want]) -> Result<HashMap<String, Vec<SearchHit>>> {
    let mut ids: HashMap<String, Vec<String>> = HashMap::new();
    for w in level {
        let list = ids.entry(w.provider.clone()).or_default();
        if !list.contains(&w.project) {
            list.push(w.project.clone());
        }
    }
    let mut out = HashMap::new();
    for (provider, list) in ids {
        out.insert(provider.clone(), source::get(ctx, &provider)?.cards(ctx, &list).await?);
    }
    Ok(out)
}

/// Project id to path, for installed files that did not come from `provider`.
async fn recognise(ctx: &Ctx, inst: &Instance, entries: &[ContentEntry], provider: &str) -> HashMap<String, String> {
    let game = ctx.paths.game_dir(&inst.id);
    let files: Vec<LocalFile> = entries
        .iter()
        .filter(|e| !e.sha1.is_empty() && e.origin.as_ref().is_none_or(|o| o.provider != provider))
        .map(|e| LocalFile { disk: crate::mixins::file_on_disk(&game, &e.path), sha1: e.sha1.clone(), kind: e.kind })
        .collect();
    if files.is_empty() {
        return HashMap::new();
    }
    let Ok(s) = source::get(ctx, provider) else { return HashMap::new() };
    // Without an answer the worst case is a duplicate, which is noticed when the file is placed.
    let found = s.identify(ctx, &files).await.unwrap_or_default();
    entries.iter().filter_map(|e| Some((found.get(&e.sha1)?.project_id.clone(), e.path.clone()))).collect()
}

/// The version to use, or the reason there is none.
async fn pick_version(
    ctx: &Ctx,
    t: &Target,
    w: &Want,
    card: &SearchHit,
    kind: ContentKind,
) -> Result<(Option<Version>, Option<PlanProblem>)> {
    let s = source::get(ctx, &w.provider)?;
    let q = t.query(kind);
    let problem = |kind, message, serious| PlanProblem {
        kind,
        message,
        subject: card.title.clone(),
        url: card.url.clone(),
        serious,
        manual: None,
        instead: None,
    };
    if let Some(id) = &w.version {
        let v = s.exact(ctx, &[(card.project_id.clone(), id.clone())]).await?.pop();
        match v {
            // The user's word is final; a dependency's is only good when it fits.
            Some(v) if w.parent.is_none() || q.accepts(&v) => return Ok((Some(v), None)),
            None if w.parent.is_none() => return Err(Error::not_found(format!("This version of {} does not exist any more", card.title))),
            _ => {}
        }
    }
    if kind == ContentKind::Mod && t.mod_loaders.is_empty() {
        let m = text!("content.plan.noLoader", "{name} is a mod, and this instance has no mod loader.", name = card.title.clone());
        return Ok((None, Some(problem(PlanProblemKind::NoLoader, m, true))));
    }
    let list: Vec<Version> =
        s.versions(ctx, &card.project_id, &q).await?.into_iter().filter(|v| q.accepts(v) && suits_kind(v, kind)).collect();
    if let Some(v) = t.choose(list) {
        return Ok((Some(v), None));
    }
    // Textures, shaders and plugins rarely break between versions.
    if matches!(kind, ContentKind::Resourcepack | ContentKind::Shaderpack | ContentKind::Plugin)
        && let Some(v) = source::best(s.versions(ctx, &card.project_id, &VersionQuery::default()).await?)
    {
        let m = text!(
            "content.plan.otherVersion",
            "{name} has no version for Minecraft {mc}; the newest one is used.",
            name = card.title.clone(),
            mc = t.mc_version.clone()
        );
        return Ok((Some(v), Some(problem(PlanProblemKind::OtherVersion, m, false))));
    }
    let loader = t.mod_loaders.first().filter(|_| kind == ContentKind::Mod).map(|l| format!(" ({l})")).unwrap_or_default();
    let m = text!(
        "content.plan.noVersion",
        "{name} has no version for Minecraft {mc}{loader}.",
        name = card.title.clone(),
        mc = t.mc_version.clone(),
        loader = loader
    );
    Ok((None, Some(problem(PlanProblemKind::NoVersion, m, true))))
}

#[allow(clippy::too_many_arguments)]
async fn follow(
    ctx: &Ctx,
    d: &Dependency,
    v: &Version,
    card: &SearchHit,
    kind: ContentKind,
    level: &mut Vec<Want>,
    optional: &mut Vec<(String, String, String)>,
    out: &mut InstallPlan,
) -> Result<()> {
    match (d.kind, &d.project_id, &d.version_id) {
        (DepKind::Required, Some(p), ver) => level.push(Want {
            provider: v.provider.clone(),
            project: p.clone(),
            version: ver.clone(),
            kind: Some(kind),
            parent: Some(card.title.clone()),
        }),
        (DepKind::Required, None, Some(ver)) => {
            let found = source::get(ctx, &v.provider)?.exact(ctx, &[(String::new(), ver.clone())]).await?;
            level.extend(found.into_iter().map(|x| Want {
                provider: v.provider.clone(),
                project: x.project_id,
                version: Some(x.id),
                kind: Some(kind),
                parent: Some(card.title.clone()),
            }));
        }
        (DepKind::Required, None, None) => {
            let name = d.name.clone().unwrap_or_default();
            out.problems.push(PlanProblem {
                kind: PlanProblemKind::External,
                message: text!(
                    "content.plan.external",
                    "{parent} needs {name}, which is not on {provider}.",
                    parent = card.title.clone(),
                    name = name.clone(),
                    provider = v.provider.clone()
                ),
                subject: name,
                url: d.url.clone(),
                serious: false,
                manual: None,
                instead: None,
            });
        }
        (DepKind::Optional, Some(p), _) => optional.push((v.provider.clone(), p.clone(), card.title.clone())),
        _ => {}
    }
    Ok(())
}

fn incompatibilities(ctx: &Ctx, inst: &Instance, entries: &[ContentEntry], chosen: &[Chosen], out: &mut InstallPlan) -> Result<()> {
    let mut add = |a: &str, b: &str, why: &str| {
        let subject = a.to_string();
        // Reported once, whichever side declares it.
        let known =
            out.problems.iter().any(|p| p.kind == PlanProblemKind::Incompatible && p.message.en.contains(a) && p.message.en.contains(b));
        if !known {
            out.problems.push(PlanProblem {
                kind: PlanProblemKind::Incompatible,
                message: text!("content.plan.incompatible", "{a} does not work together with {b}. {why}", a = a, b = b, why = why),
                subject,
                url: None,
                serious: true,
                manual: None,
                instead: None,
            });
        }
    };
    let replaced: HashSet<&str> = chosen.iter().filter_map(|c| c.replaces.as_deref()).collect();
    let staying: Vec<&ContentEntry> = entries.iter().filter(|e| e.enabled && !replaced.contains(e.path.as_str())).collect();
    for c in chosen {
        for d in c.version.dependencies.iter().filter(|d| d.kind == DepKind::Incompatible) {
            let Some(p) = &d.project_id else { continue };
            for o in chosen.iter().filter(|o| o.version.provider == c.version.provider && o.version.project_id == *p) {
                add(&c.card.title, &o.card.title, "");
            }
            let is = |o: &Origin| o.provider == c.version.provider && o.project_id == *p;
            for e in staying.iter().filter(|e| e.origin.as_ref().is_some_and(is)) {
                add(&c.card.title, &e.name, "");
            }
        }
    }
    // What the installed mods say about the new ones.
    let state = ctx.ext::<State>();
    let metas: HashMap<String, Arc<ModFile>> = state.metas(ctx, staying.iter().map(|e| e.sha1.as_str()))?;
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    for c in chosen.iter().filter(|c| c.kind == ContentKind::Mod) {
        let slug = squash(&c.card.slug);
        for e in &staying {
            let breaks = metas.get(&e.sha1).into_iter().flat_map(|m| m.mods_for(loader)).flat_map(|m| &m.dependencies);
            // Only blanket statements: the version of a file that is not here yet is not reliable.
            let any = |r: &[String]| r.is_empty() || r.iter().any(|r| r == "*");
            if breaks.into_iter().any(|d| d.relation == Relation::Breaks && any(&d.ranges) && squash(&d.id) == slug) {
                add(&e.name, &c.card.title, "");
            }
        }
        for e in &staying {
            if let Some(k) = known::between(&c.card.slug, &e.mod_ids) {
                add(&c.card.title, &e.name, &k.why().en);
            }
        }
        for o in chosen {
            if let Some(k) = known::between(&c.card.slug, std::slice::from_ref(&o.card.slug)) {
                add(&c.card.title, &o.card.title, &k.why().en);
            }
        }
        if inst.loader.as_ref().is_some_and(|l| l.kind == LoaderKind::Optifine) {
            // i18n-texts
            add(&c.card.title, "OptiFine", "OptiFine on its own does not load mods.");
        }
    }
    Ok(())
}

/// Names for the optional dependencies that are not there yet.
async fn suggest(ctx: &Ctx, entries: &[ContentEntry], chosen: &[Chosen], wanted: Vec<(String, String, String)>, out: &mut InstallPlan) {
    let mut by_provider: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (provider, project, by) in wanted {
        let list = by_provider.entry(provider).or_default();
        if list.len() < 30 && !list.iter().any(|(p, _)| *p == project) && !chosen.iter().any(|c| c.card.project_id == project) {
            list.push((project, by));
        }
    }
    for (provider, list) in by_provider {
        let ids: Vec<String> = list.iter().map(|(p, _)| p.clone()).collect();
        let Ok(s) = source::get(ctx, &provider) else { continue };
        for card in s.cards(ctx, &ids).await.unwrap_or_default() {
            if find_installed(entries, &card).is_some() {
                continue;
            }
            let by = list.iter().find(|(p, _)| *p == card.project_id).map(|(_, b)| b.clone()).unwrap_or_default();
            out.optional.push(OptionalStep {
                provider: provider.clone(),
                project_id: card.project_id,
                title: card.title,
                icon_url: card.icon_url,
                suggested_by: by,
            });
        }
    }
    out.optional.sort_by(|a, b| a.title.cmp(&b.title));
}

impl From<Pick> for InstallItem {
    fn from(p: Pick) -> Self {
        Self { provider: p.provider, project_id: p.project_id, version_id: Some(p.version_id), kind: None }
    }
}
