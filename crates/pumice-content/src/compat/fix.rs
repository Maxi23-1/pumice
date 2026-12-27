//! Doing something about a finding, with one click.
//!
//! Every fix is a method with its parameters, so the desktop app, the command line and an assistant all
//! do the same. Whatever picks a version tries it out with the same check first.

use super::findings::{Finding, FindingKind, FindingMod};
use super::{Around, Candidate, Certainty, Compared, CompatParams, CompatReport, known};
use crate::graph::{EdgeKind, ProblemKind};
use crate::install::{self, Item};
use crate::model::{Channel, Version, squash};
use crate::ranges::{Dialect, satisfies};
use crate::resolve::{self, InstallItem};
use crate::search::Target;
use crate::source::{self, LocalFile, SearchQuery};
use crate::{manage, scan};
use pumice_base::content::{ContentKind, Origin};
use pumice_base::hooks;
use pumice_base::prelude::*;
use std::collections::{BTreeSet, HashSet};

/// Versions of one mod that are tried before giving up. Each has to be downloaded.
const MAX_TRIES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompatFixKind {
    /// Look for versions that work together.
    Fit,
    Install,
    Enable,
    Disable,
    /// Switch off a part of a mod in its settings.
    Setting,
    Download,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatFix {
    pub kind: CompatFixKind,
    /// What the button says.
    pub label: Text,
    /// Why this one, when there was a choice.
    pub hint: Option<Text>,
    /// Method to call with `params`. It may answer with a task.
    pub method: String,
    pub params: Value,
}

// ---------------------------------------------------------------- what to offer

pub fn switch_off(instance: &str, m: &FindingMod, hint: Option<Text>) -> CompatFix {
    CompatFix {
        kind: CompatFixKind::Disable,
        label: text!("compat.fix.disable", "Switch off {name}", name = m.name.clone()),
        hint,
        method: "content.toggle".into(),
        params: json!({ "instance": instance, "paths": [m.path], "enabled": false }),
    }
}

pub fn setting(instance: &str, m: &FindingMod, file: &str, name: &str) -> Option<CompatFix> {
    Some(CompatFix {
        kind: CompatFixKind::Setting,
        label: text!("compat.fix.setting", "Switch off this part of {name}", name = m.name.clone()),
        hint: Some(text!("compat.fix.settingHint", "It sets {setting} to false in {file}.", setting = name, file = file)),
        method: "compat.setting".into(),
        params: json!({ "instance": instance, "file": file, "setting": name, "on": false }),
    })
}

fn fit(instance: &str, f: &Finding, which: &[&FindingMod]) -> CompatFix {
    let label = match which {
        [one] => text!("compat.fix.fitOne", "Find a version of {name} that works", name = one.name.clone()),
        _ => text!("compat.fix.fit", "Find versions that work together"),
    };
    let paths: Vec<&str> = which.iter().map(|m| m.path.as_str()).collect();
    CompatFix {
        kind: CompatFixKind::Fit,
        label,
        hint: None,
        method: "compat.fit".into(),
        params: json!({ "instance": instance, "finding": f.id, "paths": paths }),
    }
}

/// The fixes for a finding, best first. The ones it already has were only known to its maker.
pub fn offer(c: &Compared, f: &Finding) -> Vec<CompatFix> {
    let inst = c.inst.id.as_str();
    let mut out = f.fixes.clone();
    if f.certainty == Certainty::Information && f.kind != FindingKind::ServerOnly {
        return out;
    }
    let Some(first) = f.mods.first() else { return out };
    if let Some(p) = &f.problem {
        match p.kind {
            ProblemKind::Missing => {
                let id = p.mods.get(1).cloned().unwrap_or_default();
                out.push(CompatFix {
                    kind: CompatFixKind::Install,
                    label: text!("compat.fix.install", "Install {name}", name = id.clone()),
                    hint: None,
                    method: "compat.provide".into(),
                    params: json!({ "instance": inst, "modId": id, "path": first.path }),
                });
            }
            ProblemKind::Disabled => {
                if let Some(m) = f.mods.get(1) {
                    out.push(CompatFix {
                        kind: CompatFixKind::Enable,
                        label: text!("compat.fix.enable", "Switch on {name}", name = m.name.clone()),
                        hint: None,
                        method: "content.toggle".into(),
                        params: json!({ "instance": inst, "paths": [m.path], "enabled": true }),
                    });
                }
            }
            ProblemKind::Damaged => {
                if let Some(o) = c.files.iter().find(|x| x.entry.path == first.path).and_then(|x| x.entry.origin.as_ref()) {
                    out.push(CompatFix {
                        kind: CompatFixKind::Download,
                        label: text!("compat.fix.download", "Download it again"),
                        hint: None,
                        method: "content.switchVersion".into(),
                        params: json!({ "instance": inst, "path": first.path, "versionId": o.version_id }),
                    });
                }
            }
            ProblemKind::Duplicate => {
                // The loader uses the newest, so the others are only in the way.
                let newest = f.mods.iter().max_by(|a, b| crate::ranges::cmp_any(&a.version, &b.version));
                let old: Vec<&FindingMod> = f.mods.iter().filter(|m| Some(m.path.as_str()) != newest.map(|n| n.path.as_str())).collect();
                out.push(CompatFix {
                    kind: CompatFixKind::Disable,
                    label: text!("compat.fix.newest", "Keep only the newest"),
                    hint: None,
                    method: "content.toggle".into(),
                    params: json!({ "instance": inst, "paths": old.iter().map(|m| &m.path).collect::<Vec<_>>(), "enabled": false }),
                });
                return out;
            }
            _ => {}
        }
    }
    let versions = !matches!(f.problem.as_ref().map(|p| p.kind), Some(ProblemKind::Missing | ProblemKind::Disabled | ProblemKind::Damaged))
        && f.kind != FindingKind::ServerOnly
        && !hopeless(f);
    if versions {
        // The first says what it needs and the second has another version. When that is a newer one, the first
        // has most likely been updated for it. Going back would take it away from everybody else.
        let mut which: Vec<&FindingMod> = f.mods.iter().collect();
        if let (Some(p), Some(other)) = (&f.problem, f.mods.get(1))
            && p.kind == ProblemKind::OutOfRange
            && !newer_than(&other.version, &p.wanted)
        {
            which.reverse();
        }
        which.truncate(3);
        if !which.is_empty() {
            out.push(fit(inst, f, &which));
        }
    }
    let off: Vec<&FindingMod> = out
        .iter()
        .filter(|x| x.kind == CompatFixKind::Disable)
        .filter_map(|x| f.mods.iter().find(|m| x.params["paths"][0] == m.path.as_str()))
        .collect();
    if off.is_empty() {
        let mut order: Vec<(usize, i64, &FindingMod)> = f
            .mods
            .iter()
            .map(|m| {
                let added = c.files.iter().find(|x| x.entry.path == m.path).map_or(0, |x| x.entry.added_at);
                (needed_by(c, &m.path), -added, m)
            })
            .collect();
        // For a dependency that is missing or wrong only the one that asks can go.
        if f.problem.is_some() && !f.problem.as_ref().is_some_and(|p| p.kind == ProblemKind::Breaks) {
            order.truncate(1);
        }
        order.sort_by_key(|(n, added, _)| (*n, *added));
        for (n, _, m) in order.into_iter().take(2) {
            let hint = match n {
                0 => text!("compat.fix.unneeded", "No other mod needs it."),
                n => text!("compat.fix.needed", "{count} other mods need it.", count = n),
            };
            out.push(switch_off(inst, m, Some(hint)));
        }
    }
    out
}

/// Whether a version is above every number in these ranges.
fn newer_than(version: &str, ranges: &[String]) -> bool {
    let mut numbers = ranges
        .iter()
        .flat_map(|r| r.split(|c: char| !(c.is_ascii_alphanumeric() || ".+-".contains(c))))
        .map(|n| n.trim_end_matches(".x").trim_matches('-'))
        .filter(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        .peekable();
    numbers.peek().is_some() && numbers.all(|n| crate::ranges::cmp_any(version, n).is_gt())
}

/// Whether these mods go against each other in every version, so that looking for another one is in vain.
pub fn hopeless(f: &Finding) -> bool {
    let Some((first, rest)) = f.mods.split_first() else { return false };
    let ids: Vec<String> = rest.iter().map(|m| m.id.clone()).collect();
    f.kind == FindingKind::Known || known::between(&first.id, &ids).is_some()
}

/// How many files need something from this one.
fn needed_by(c: &Compared, path: &str) -> usize {
    let mine: HashSet<&str> = c.graph.nodes.iter().filter(|n| n.path.as_deref() == Some(path)).map(|n| n.id.as_str()).collect();
    let file_of = |id: &str| c.graph.nodes.iter().find(|n| n.id == id).and_then(|n| n.path.as_deref());
    let who: HashSet<&str> = c
        .graph
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Depends && mine.contains(e.to.as_str()))
        .filter_map(|e| file_of(&e.from))
        .filter(|p| *p != path)
        .collect();
    who.len()
}

// ---------------------------------------------------------------- compat.setting

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettingParams {
    pub instance: String,
    /// One of the settings files named by a fix, below the game folder.
    pub file: String,
    /// Such as `mixin.ai.pathing`.
    pub setting: String,
    pub on: bool,
}

/// Write one line of a settings file of the form `name=value`, and leave the rest as it is.
pub async fn set(ctx: &Ctx, p: SettingParams) -> Result<()> {
    let inst = ctx.instances.find(&p.instance)?;
    let plain = p.setting.starts_with("mixin.") && p.setting.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !known::switch_files().any(|f| f == p.file) || !plain {
        return Err(Error::invalid("This is not a setting that can switch off a part of a mod"));
    }
    hooks::before_change(ctx, &inst.id, text!("timeline.compat.setting", "Before changing {file}", file = p.file.clone())).await;
    let path = fsx::safe_join(&ctx.paths.game_dir(&inst.id), &p.file)?;
    let id = inst.id.clone();
    fsx::blocking(move || {
        let old = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        let name = |l: &str| l.split_once('=').map(|(k, _)| k.trim() == p.setting).unwrap_or(false);
        let mut lines: Vec<String> = old.lines().filter(|l| !name(l)).map(str::to_string).collect();
        lines.push(format!("{}={}", p.setting, p.on));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        fsx::write_atomic(&path, format!("{}\n", lines.join("\n")).as_bytes())
    })
    .await?;
    ctx.events.emit(Event::ContentChanged { instance: id });
    Ok(())
}

/// Settings of parts of mods that are switched off now.
pub fn switched_off(ctx: &App, instance: &str) -> BTreeSet<(String, String)> {
    let game = ctx.paths.game_dir(instance);
    let mut out = BTreeSet::new();
    for file in known::switch_files() {
        let Ok(text) = std::fs::read_to_string(game.join(file)) else { continue };
        for l in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            if let Some((k, v)) = l.split_once('=')
                && v.trim() == "false"
            {
                out.insert((file.to_string(), k.trim().to_string()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- compat.fit

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FitParams {
    pub instance: String,
    /// `id` of the finding that should go away.
    pub finding: String,
    /// The mods that may change, best first. Leave out for the ones the finding is about.
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionChange {
    pub name: String,
    /// Null when it was not there before.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatFixed {
    /// What was done, one sentence each.
    pub done: Vec<Text>,
    pub changes: Vec<VersionChange>,
    /// How things are now.
    pub report: CompatReport,
}

pub fn fit_task(ctx: &Ctx, p: FitParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let title = text!("task.compat.fit", "Finding mods that work together in {name}", name = inst.name);
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("compat.fit", title).subject(&inst.id), move |ctx, task| async move {
        let (done, change) = fit_now(&ctx, &inst, &p, &task).await?;
        result(&ctx, &inst.id, vec![done], vec![change]).await
    }))
}

async fn result(ctx: &Ctx, instance: &str, done: Vec<Text>, changes: Vec<VersionChange>) -> Result<CompatFixed> {
    let report = super::check(ctx, CompatParams { instance: instance.into(), fresh: false }).await?;
    Ok(CompatFixed { done, changes, report })
}

/// Try other versions until the finding is gone and nothing new takes its place.
async fn fit_now(ctx: &Ctx, inst: &Arc<Instance>, p: &FitParams, task: &TaskCtx) -> Result<(Text, VersionChange)> {
    hooks::not_running(ctx, &inst.id)?;
    task.stage(text!("task.compat.compare", "Comparing the mods"));
    let list = super::candidates(ctx, inst).await?;
    let around = Around::of(ctx, inst).await?;
    let now = inspect(ctx, inst, &list, &around).await?;
    let Some(f) = now.findings.iter().chain(&now.muted).find(|f| f.id == p.finding).cloned() else {
        return Err(Error::not_found("This problem is not there any more"));
    };
    let paths: Vec<String> = if p.paths.is_empty() { f.mods.iter().map(|m| m.path.clone()).collect() } else { p.paths.clone() };
    let mut asked = false;
    for (n, path) in paths.iter().enumerate() {
        let Some(c) = list.iter().find(|c| c.entry.path == *path) else { continue };
        let Some(origin) = origin_of(ctx, c).await else { continue };
        asked = true;
        let span = 1.0 / paths.len() as f64;
        let part = task.phase(n as f64 * span, (n + 1) as f64 * span);
        let wanted = f.problem.as_ref().filter(|p| p.mods.get(1).is_some_and(|m| c.entry.mod_ids.contains(m))).map(|p| p.wanted.clone());
        let tried = other_versions(ctx, inst, &origin, wanted.as_deref()).await?;
        for (i, v) in tried.iter().enumerate() {
            task.check()?;
            part.stage(text!("task.compat.try", "Trying {name} {version}", name = c.entry.name.clone(), version = v.number.clone()));
            let mut item = Item::new(v.clone(), None);
            (item.kind, item.replaces) = (Some(ContentKind::Mod), Some(path.clone()));
            let Some(new) = install::preview(ctx, inst, vec![item]).await?.pop() else { continue };
            let mut set = list.clone();
            set.iter_mut().filter(|x| x.entry.path == *path).for_each(|x| {
                *x = Candidate {
                    entry: pumice_base::content::ContentEntry { path: path.clone(), enabled: x.entry.enabled, ..new.entry.clone() },
                    ..new.clone()
                };
            });
            let then = inspect(ctx, inst, &set, &around).await?;
            if !better(&f, &now, &then, path) {
                continue;
            }
            tracing::info!(path, version = v.number, tries = i + 1, "found a version that fits");
            let want = InstallItem {
                provider: v.provider.clone(),
                project_id: v.project_id.clone(),
                version_id: Some(v.id.clone()),
                kind: Some(ContentKind::Mod),
            };
            resolve::run(ctx, inst, &[want], false, true, &TaskCtx::silent()).await?;
            part.finish_phase();
            let done =
                text!("compat.done.version", "{name} is now version {version}.", name = c.entry.name.clone(), version = v.number.clone());
            let change = VersionChange { name: c.entry.name.clone(), from: Some(c.entry.version.clone()), to: v.number.clone() };
            return Ok((done, change));
        }
    }
    let names = f.mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
    Err(if asked {
        Error::not_found(format!("No version of these mods works with the rest: {names}")).hint("Switch off one of them instead.")
    } else {
        Error::unsupported(format!("Nobody knows where these files came from: {names}"))
            .hint("Look for another version on the page of the mod.")
    })
}

async fn inspect(ctx: &Ctx, inst: &Arc<Instance>, list: &[Candidate], around: &Around) -> Result<CompatReport> {
    let (c, i, l, a) = (ctx.clone(), inst.clone(), list.to_vec(), around.clone());
    fsx::blocking(move || super::run(&c, &i, &l, &a)).await
}

/// Whether a change got rid of `f` without bringing something as bad for the changed file.
fn better(f: &Finding, before: &CompatReport, after: &CompatReport, path: &str) -> bool {
    let about =
        |r: &CompatReport| r.findings.iter().filter(|x| x.mods.iter().any(|m| m.path == path)).map(|x| x.certainty).collect::<Vec<_>>();
    let others: Vec<&str> = f.mods.iter().map(|m| m.path.as_str()).filter(|p| *p != path).collect();
    let still = after.findings.iter().any(|x| {
        x.certainty <= f.certainty
            && x.mods.iter().any(|m| m.path == path)
            && (others.is_empty() || x.mods.iter().any(|m| others.contains(&m.path.as_str())))
    });
    let bad = |v: Vec<Certainty>| v.iter().filter(|c| **c <= Certainty::Probably).count();
    !still && bad(about(after)) < bad(about(before)).max(1)
}

/// Where a file came from, also when it was put there by hand.
async fn origin_of(ctx: &Ctx, c: &Candidate) -> Option<Origin> {
    if let Some(o) = &c.entry.origin {
        return Some(o.clone());
    }
    let s = source::get(ctx, crate::modrinth::ID).ok()?;
    let file = LocalFile { disk: c.disk.clone(), sha1: c.entry.sha1.clone(), kind: ContentKind::Mod };
    let v = s.identify(ctx, &[file]).await.ok()?.remove(&c.entry.sha1)?;
    Some(Origin { provider: v.provider, project_id: v.project_id, version_id: v.id, slug: None, url: None })
}

/// Other versions for the same game: newer ones from the newest, then older ones from the nearest.
async fn other_versions(ctx: &Ctx, inst: &Instance, o: &Origin, wanted: Option<&[String]>) -> Result<Vec<Version>> {
    let t = Target::of(inst);
    let q = t.query(ContentKind::Mod);
    let all = source::get(ctx, &o.provider)?.versions(ctx, &o.project_id, &q).await?;
    let all: Vec<Version> = all.into_iter().filter(|v| q.accepts(v) && v.primary().is_some_and(|f| f.url.is_some())).collect();
    Ok(in_order(all, &o.version_id, wanted))
}

fn in_order(mut all: Vec<Version>, current: &str, wanted: Option<&[String]>) -> Vec<Version> {
    all.sort_by_key(|v| std::cmp::Reverse(v.published_at));
    let at = all.iter().find(|v| v.id == current).map(|v| v.published_at);
    let stable = at.is_none() || all.iter().any(|v| v.id == current && v.channel == Channel::Release);
    let (mut new, old): (Vec<Version>, Vec<Version>) =
        all.into_iter().filter(|v| v.id != current).partition(|v| at.is_none_or(|t| v.published_at > t));
    // Test versions come after finished ones for somebody who has a finished one.
    new.sort_by_key(|v| stable && v.channel != Channel::Release);
    let mut out: Vec<Version> = new.into_iter().chain(old).collect();
    if let Some(w) = wanted.filter(|w| !w.is_empty()) {
        // `mc1.21.1-0.6.13-fabric` hides the number that matters, so this only decides the order.
        let suits = |v: &Version| {
            let mut numbers = v.number.split(['-', '+', '_']).map(|p| p.trim_start_matches(['v', 'V']));
            // Forge writes ranges in brackets.
            let dialect = if w.iter().any(|r| r.contains(['[', '('])) { Dialect::Maven } else { Dialect::Fabric };
            numbers.any(|n| n.contains('.') && satisfies(dialect, n, w) == Some(true))
        };
        out.sort_by_key(|v| !suits(v));
    }
    out.truncate(MAX_TRIES);
    out
}

// ---------------------------------------------------------------- compat.provide

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProvideParams {
    pub instance: String,
    /// Id by which the loader knows the missing mod, such as `cloth-config`.
    pub mod_id: String,
    /// The mod that needs it.
    #[serde(default)]
    pub path: Option<String>,
}

pub fn provide_task(ctx: &Ctx, p: ProvideParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let title = text!("task.compat.provide", "Looking for {name}", name = p.mod_id.clone());
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("compat.provide", title).subject(&inst.id), move |ctx, task| async move {
        let (done, change) = provide_now(&ctx, &inst, &p, &task).await?;
        result(&ctx, &inst.id, vec![done], vec![change]).await
    }))
}

/// Find the project behind a mod id. Nothing is installed before its file has shown that it has that id.
async fn provide_now(ctx: &Ctx, inst: &Arc<Instance>, p: &ProvideParams, task: &TaskCtx) -> Result<(Text, VersionChange)> {
    hooks::not_running(ctx, &inst.id)?;
    let entries = scan::scan(ctx, &inst.id).await?.entries;
    let by = p.path.as_ref().and_then(|x| entries.iter().find(|e| e.path == *x)).and_then(|e| e.origin.clone());
    let provider = by.as_ref().map_or(crate::modrinth::ID.to_string(), |o| o.provider.clone());
    let s = source::get(ctx, &provider)?;
    // First what the page of the mod itself says that it needs.
    let mut projects: Vec<String> = vec![];
    if let Some(o) = &by {
        let v = s.exact(ctx, &[(o.project_id.clone(), o.version_id.clone())]).await.unwrap_or_default();
        let here: HashSet<&str> = entries.iter().filter_map(|e| Some(e.origin.as_ref()?.project_id.as_str())).collect();
        projects.extend(v.iter().flat_map(|v| &v.dependencies).filter_map(|d| d.project_id.clone()).filter(|d| !here.contains(d.as_str())));
    }
    let id = p.mod_id.as_str();
    let modules = id.starts_with("fabric-") && id.rsplit('-').next().is_some_and(|v| v.starts_with('v') && v[1..].parse::<u32>().is_ok());
    let name = if id == "fabric" || modules { "fabric-api" } else { id };
    let guesses = [name.to_string(), name.replace('_', "-"), name.trim_end_matches(char::is_numeric).to_string()];
    let mut cards = s.cards(ctx, &projects).await.unwrap_or_default();
    // The most likely one first, by its name.
    cards.sort_by_key(|c| squash(&c.slug) != squash(name) && squash(&c.title) != squash(name));
    for c in s.cards(ctx, &guesses).await.unwrap_or_default() {
        cards.push(c);
    }
    let t = Target::of(inst);
    let q = SearchQuery {
        text: name.replace(['-', '_'], " "),
        kind: ContentKind::Mod,
        game_versions: vec![inst.mc_version.clone()],
        loaders: t.search_loaders(ContentKind::Mod),
        limit: 5,
        ..Default::default()
    };
    cards.extend(s.search(ctx, &q).await.map(|r| r.hits).unwrap_or_default());
    let mut seen: HashSet<String> = HashSet::new();
    cards.retain(|c| seen.insert(c.project_id.clone()));
    for c in cards.into_iter().take(MAX_TRIES) {
        task.check()?;
        task.stage(text!("task.compat.look", "Looking into {name}", name = c.title.clone()));
        let vq = t.query(ContentKind::Mod);
        let list = s.versions(ctx, &c.project_id, &vq).await.unwrap_or_default();
        let list = list.into_iter().filter(|v| vq.accepts(v) && v.primary().is_some_and(|f| f.url.is_some())).collect();
        let Some(v) = t.choose(list) else { continue };
        let new = install::preview(ctx, inst, vec![Item::with_card(v.clone(), &c)]).await?;
        if !new.iter().any(|n| brings(n, id)) {
            continue;
        }
        let want =
            InstallItem { provider: v.provider.clone(), project_id: v.project_id.clone(), version_id: None, kind: Some(ContentKind::Mod) };
        let out = resolve::run(ctx, inst, &[want], false, true, &TaskCtx::silent()).await?;
        let version = out.installed.first().map_or(v.number.clone(), |e| e.version.clone());
        let done = text!("compat.done.installed", "{name} is installed.", name = c.title.clone());
        return Ok((done, VersionChange { name: c.title, from: None, to: version }));
    }
    Err(Error::not_found(format!("No mod with the id {id} was found")).hint("Look for it on the page of the mod that needs it."))
}

/// Whether a file has a mod of this id, also as another name or packed inside.
fn brings(c: &Candidate, id: &str) -> bool {
    let has = |m: &crate::modfile::ModMeta| m.id == id || m.provides.iter().any(|p| p == id);
    c.meta.as_ref().is_some_and(|f| f.mods.iter().chain(f.nested.iter().flat_map(|n| &n.mods)).any(has))
}

// ---------------------------------------------------------------- compat.fix

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatFixParams {
    pub instance: String,
    /// Ids of findings. Leave out for everything that stops the game from starting.
    #[serde(default)]
    pub findings: Vec<String>,
}

pub fn fix_task(ctx: &Ctx, p: CompatFixParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let title = text!("task.compat.fix", "Fixing the mods of {name}", name = inst.name);
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("compat.fix", title).subject(&inst.id), move |ctx, task| async move {
        fix_now(&ctx, &inst, &p.findings, &task).await
    }))
}

async fn fix_now(ctx: &Ctx, inst: &Arc<Instance>, only: &[String], task: &TaskCtx) -> Result<CompatFixed> {
    hooks::not_running(ctx, &inst.id)?;
    let params = || CompatParams { instance: inst.id.clone(), fresh: false };
    let (mut done, mut changes) = (vec![], vec![]);
    let mut given_up: HashSet<String> = HashSet::new();
    let mut report = super::check(ctx, params()).await?;
    // Every round removes a finding or gives it up. Fixing one can bring up another, so there is an end.
    for _ in 0..40 {
        let wanted = |f: &&Finding| if only.is_empty() { f.certainty == Certainty::WillCrash } else { only.contains(&f.id) };
        let Some(f) = report.findings.iter().filter(wanted).find(|f| !given_up.contains(&f.id)).cloned() else { break };
        task.check()?;
        task.stage(f.message.clone());
        given_up.insert(f.id.clone());
        for x in &f.fixes {
            match apply(ctx, inst, x, task).await {
                Ok((what, change)) => {
                    done.push(what);
                    changes.extend(change);
                    break;
                }
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => tracing::info!(finding = f.id, fix = x.method, "this did not help: {e}"),
            }
        }
        report = super::check(ctx, params()).await?;
    }
    Ok(CompatFixed { done, changes, report })
}

async fn apply(ctx: &Ctx, inst: &Arc<Instance>, x: &CompatFix, task: &TaskCtx) -> Result<(Text, Option<VersionChange>)> {
    let label = x.label.clone();
    match x.kind {
        CompatFixKind::Fit => fit_now(ctx, inst, &serde_json::from_value(x.params.clone())?, task).await.map(|(t, c)| (t, Some(c))),
        CompatFixKind::Install => provide_now(ctx, inst, &serde_json::from_value(x.params.clone())?, task).await.map(|(t, c)| (t, Some(c))),
        CompatFixKind::Enable | CompatFixKind::Disable => {
            let r = manage::toggle(ctx, serde_json::from_value(x.params.clone())?).await?;
            let names = r.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ");
            let what = if x.kind == CompatFixKind::Enable {
                text!("compat.done.on", "{names} is switched on.", names = names)
            } else {
                text!("compat.done.off", "{names} is switched off.", names = names)
            };
            Ok((what, None))
        }
        CompatFixKind::Setting => set(ctx, serde_json::from_value(x.params.clone())?).await.map(|()| (label, None)),
        CompatFixKind::Download => {
            let t = manage::switch_version(ctx, serde_json::from_value(x.params.clone())?)?;
            ctx.tasks.wait_ok(&t.id).await.map(|_| (label, None))
        }
    }
}

/// The same for a version somebody wants to install, see [`super::vet`].
pub(super) async fn alternatives(ctx: &Ctx, inst: &Instance, v: &Version) -> Result<Vec<Version>> {
    let o = Origin { provider: v.provider.clone(), project_id: v.project_id.clone(), version_id: v.id.clone(), slug: None, url: None };
    let mut list = other_versions(ctx, inst, &o, None).await?;
    // The one that was picked is the best new one, so only older ones are left to try.
    list.retain(|x| x.published_at < v.published_at);
    list.truncate(4);
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, number: &str, at: i64, channel: Channel) -> Version {
        Version {
            provider: "modrinth".into(),
            project_id: "p".into(),
            id: id.into(),
            name: number.into(),
            number: number.into(),
            channel,
            published_at: at,
            downloads: 0,
            game_versions: vec![],
            loaders: vec![],
            environment: None,
            files: vec![],
            dependencies: vec![],
            changelog: None,
            url: None,
        }
    }

    #[test]
    fn versions_in_the_order_they_are_worth_trying() {
        let all = vec![
            v("a", "mc1.21-0.1.0", 1, Channel::Release),
            v("b", "mc1.21-0.2.0", 2, Channel::Release),
            v("c", "mc1.21-0.3.0", 3, Channel::Release),
            v("d", "mc1.21-0.4.0", 4, Channel::Release),
            v("e", "mc1.21-0.5.0-beta", 5, Channel::Beta),
        ];
        let ids = |l: Vec<Version>| l.into_iter().map(|v| v.id).collect::<String>();
        assert_eq!(ids(in_order(all.clone(), "c", None)), "deba", "newer ones first, tests after finished ones");
        assert_eq!(ids(in_order(all.clone(), "?", None)), "dcbae");
        assert_eq!(ids(in_order(all, "e", Some(&["0.2.x".into()]))), "bdca");
    }

    #[test]
    fn which_side_is_behind() {
        let above = |v: &str, r: &[&str]| newer_than(v, &r.iter().map(|r| r.to_string()).collect::<Vec<_>>());
        assert!(above("0.8.15+mc1.21.1", &["0.6.x"]) && above("0.8.15", &[">=0.6.0 <0.7.0"]) && above("5.0", &["[4.0,4.9]"]));
        assert!(!above("0.5.11", &["0.6.x"]) && !above("0.6.5", &[">=0.6.0 <0.7.0"]) && !above("1", &["*"]));
    }

    #[tokio::test]
    async fn writes_one_setting() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = crate::scan::tests::app(dir.path(), Some(pumice_base::instance::LoaderKind::Fabric));
        let set_it = |file: &str, setting: &str, on| {
            set(&ctx, SettingParams { instance: "i".into(), file: file.into(), setting: setting.into(), on })
        };
        let file = ctx.paths.game_dir("i").join("config/lithium.properties");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "# Lithium\nmixin.ai=true\nmixin.world=false\n").unwrap();
        set_it("config/lithium.properties", "mixin.ai", false).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Lithium\nmixin.world=false\nmixin.ai=false\n");
        let off = switched_off(&ctx, "i");
        assert!(off.contains(&("config/lithium.properties".into(), "mixin.ai".into())) && off.len() == 2);
        set_it("config/sodium-mixins.properties", "mixin.core", false).await.unwrap();
        assert!(set_it("options.txt", "mixin.ai", false).await.is_err());
        assert!(set_it("config/lithium.properties", "a\nb", false).await.is_err());
    }
}
