//! The plan of a merge: what the merged pack will contain and where each file comes from.

use crate::checks::{self, Warning};
use crate::formats::{Compat, FormatRange, client_jar};
use crate::pack::{Layout, Pack};
use crate::paths::Category;
use crate::project::{Project, Target, locate};
use crate::resolve::{Asset, LeftOut, Outcome, Resolved, Resolver};
use crate::{cache, par, png};
use pumice_base::prelude::*;
use std::collections::BTreeMap;
use std::time::Instant;

/// A resolved project, ready to be shown or built.
pub struct Plan {
    pub project: Project,
    /// `None` for sources that cannot be used.
    pub packs: Vec<Option<Arc<Pack>>>,
    /// The client jar of the target version, when it is installed.
    pub vanilla: Option<Arc<Pack>>,
    pub resolved: Resolved,
    pub warnings: Vec<Warning>,
}

impl Plan {
    pub fn resolver(&self) -> Result<Resolver<'_>> {
        Resolver::new(&self.project, &self.packs, self.vanilla.as_deref())
    }

    /// Error when a source is missing or is not a resource pack.
    pub fn require_all(&self) -> Result<()> {
        for (s, p) in self.project.sources.iter().zip(&self.packs) {
            if p.is_none() {
                return Err(Error::not_found(format!("{} cannot be used", s.name))
                    .hint("Remove it from the project, or add it again if it was moved."));
            }
        }
        if self.packs.is_empty() {
            return Err(Error::invalid("The project has no packs yet"));
        }
        Ok(())
    }
}

/// Compute the plan of a project, or reuse the last one when nothing changed. Blocking.
pub fn compute(ctx: &Ctx, project: Project) -> Result<Arc<Plan>> {
    let started = Instant::now();
    let mut warnings = Vec::new();
    let mut packs: Vec<Option<Arc<Pack>>> = Vec::with_capacity(project.sources.len());
    let mut key = serde_json::to_string(&(
        &project.id,
        &project.target,
        &project.sources,
        &project.overrides,
        &project.excluded,
        &project.output,
    ))?;
    let found: Vec<_> = project.sources.iter().map(|s| locate(ctx, s)).collect();
    let opened = par::map(&found, par::readers(), 1, |p| p.as_ref().map(|p| cache::open(ctx, p)));
    for (i, (s, pack)) in project.sources.iter().zip(opened).enumerate() {
        // The address changes when a pack is opened again, which is when its content may differ.
        let state = pack.as_ref().map(|p| p.as_ref().map(Arc::as_ptr).map_err(|e| &e.message));
        key.push_str(&format!("|{state:?}"));
        let pack = match pack {
            None => {
                warnings.push(checks::missing_source(i, &s.name));
                None
            }
            Some(Err(e)) => {
                warnings.push(checks::unreadable_source(i, &e));
                None
            }
            Some(Ok(p)) => {
                if fsx::mtime_ms(&s.path).is_some_and(|m| m != s.modified_at) {
                    warnings.push(checks::changed_source(i, &s.name));
                }
                warnings.extend(checks::of_pack(&p, Some(project.target.format), Some(i)));
                (p.layout == Layout::Resource).then_some(p)
            }
        };
        packs.push(pack);
    }
    if let Some(plan) = cache::plan(ctx, &key) {
        return Ok(plan);
    }
    let jar = project.target.mc_version.as_deref().and_then(|v| client_jar(ctx, v));
    let vanilla =
        jar.and_then(|j| cache::open(ctx, &j).inspect_err(|e| tracing::warn!("client jar not readable: {e}")).ok());
    let mut plan = Plan { project, packs, vanilla, resolved: Resolved::default(), warnings };
    let resolver = plan.resolver()?;
    let resolved = resolver.resolve(Some(plan.project.target.format))?;
    let more = checks::of_result(&resolver, &resolved);
    plan.resolved = resolved;
    plan.warnings.extend(more);
    plan.warnings.sort_by_key(|w| w.severity);
    tracing::debug!(files = plan.resolved.assets.len(), ms = started.elapsed().as_millis() as u64, "merge plan");
    let plan = Arc::new(plan);
    cache::store_plan(ctx, key, plan.clone());
    Ok(plan)
}

/// How the packs relate for one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RespackAssetState")]
pub enum AssetState {
    /// Only one pack has it.
    Unique,
    /// Several packs have the same file.
    Identical,
    /// Several packs have different versions; one was chosen.
    Conflict,
    /// Several packs have different versions and they are combined.
    Merged,
    /// Not part of the result.
    LeftOut,
}

fn state(a: &Asset) -> AssetState {
    match &a.outcome {
        Outcome::Out(_) => AssetState::LeftOut,
        Outcome::Merged(_) => AssetState::Merged,
        Outcome::One(_) if a.differs() => AssetState::Conflict,
        Outcome::One(_) if a.visible().count() > 1 => AssetState::Identical,
        Outcome::One(_) => AssetState::Unique,
    }
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[schemars(rename = "RespackPlanFilter")]
pub struct PlanFilter {
    /// Only files where packs disagree and one had to be chosen.
    pub only_conflicts: bool,
    pub state: Option<AssetState>,
    pub category: Option<Category>,
    /// Words that must appear in the path, in any order.
    pub text: String,
    /// Only files that this source provides, by index.
    pub source: Option<usize>,
    pub offset: usize,
    /// Files per page, 100 when 0, at most 1000.
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackPlanSource")]
pub struct PlanSource {
    pub id: String,
    pub index: usize,
    pub name: String,
    pub compat: Compat,
    pub formats: Option<FormatRange>,
    /// Resource files in the pack for this version.
    pub files: usize,
    /// Files of the result that come from it, alone or combined.
    pub used: usize,
    /// Overlay folders that apply to the target.
    pub overlays: Vec<String>,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackTotals")]
pub struct Totals {
    pub files: usize,
    /// Uncompressed size of the result, before combining and compressing.
    pub bytes: u64,
    pub conflicts: usize,
    pub merged: usize,
    pub identical: usize,
    pub left_out: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackCategoryCount")]
pub struct CategoryCount {
    pub category: Category,
    pub files: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackCandidate")]
pub struct CandidateRow {
    /// Index of the source.
    pub source: usize,
    pub size: u64,
    /// Pixels, for PNG images.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Frames of an animated texture.
    pub frames: Option<u32>,
    /// Same content as the first candidate.
    pub same: bool,
    /// Hidden by the `filter` block of a higher pack.
    pub hidden: bool,
    /// Asset address of this version of the file.
    pub url: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackAsset")]
pub struct AssetRow {
    pub path: String,
    pub category: Category,
    pub state: AssetState,
    /// Sources that provide it, by index. More than one when it is combined, none when left out.
    pub winners: Vec<usize>,
    pub left_out: Option<LeftOut>,
    /// Index of the project rule that decided.
    pub rule: Option<usize>,
    /// Chosen to match the texture it belongs to, not by priority.
    pub follows: bool,
    /// Every pack that has the file, highest priority first.
    pub candidates: Vec<CandidateRow>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackPlan")]
pub struct PlanPage {
    pub project: String,
    pub target: Target,
    pub sources: Vec<PlanSource>,
    pub totals: Totals,
    pub categories: Vec<CategoryCount>,
    /// Most serious first.
    pub warnings: Vec<Warning>,
    /// Files that match the filter.
    pub total: usize,
    pub offset: usize,
    pub assets: Vec<AssetRow>,
    /// Time spent answering, in milliseconds.
    pub took_ms: u64,
}

/// Build one page of the plan for the UI. Blocking.
pub fn page(plan: &Plan, f: &PlanFilter, started: Instant) -> PlanPage {
    let words: Vec<String> = f.text.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let mut totals = Totals::default();
    let mut categories: BTreeMap<Category, (usize, usize)> = BTreeMap::new();
    let mut files = vec![0usize; plan.packs.len()];
    let mut used = vec![0usize; plan.packs.len()];
    let mut hits: Vec<(&Asset, AssetState)> = Vec::new();
    for a in &plan.resolved.assets {
        let state = state(a);
        a.candidates.iter().for_each(|c| files[c.source] += 1);
        match state {
            AssetState::LeftOut => totals.left_out += 1,
            AssetState::Conflict => totals.conflicts += 1,
            AssetState::Merged => totals.merged += 1,
            AssetState::Identical => totals.identical += 1,
            AssetState::Unique => {}
        }
        if state != AssetState::LeftOut {
            totals.files += 1;
            let c = categories.entry(a.category).or_default();
            c.0 += 1;
            c.1 += usize::from(state == AssetState::Conflict);
            for &s in a.used() {
                used[s] += 1;
                if let (Some(p), Some(c)) = (&plan.packs[s], a.candidate(s)) {
                    totals.bytes += p.entry(c.entry).size;
                }
            }
        }
        let wanted = (!f.only_conflicts || state == AssetState::Conflict)
            && f.state.is_none_or(|s| s == state)
            && f.category.is_none_or(|c| c == a.category)
            && f.source.is_none_or(|s| a.used().contains(&s))
            && words.iter().all(|w| a.path.contains(w.as_str()) || a.path.to_lowercase().contains(w.as_str()));
        if wanted {
            hits.push((a, state));
        }
    }
    for m in &plan.resolved.moved {
        totals.files += 1;
        used[m.source] += 1;
        if let Some(p) = &plan.packs[m.source] {
            totals.bytes += p.entry(m.entry).size;
        }
    }
    let limit = if f.limit == 0 { 100 } else { f.limit.min(1000) };
    let shown: Vec<_> = hits.iter().skip(f.offset).take(limit).collect();
    let assets = par::map(&shown, par::readers(), 4, |(a, state)| row(plan, a, *state));
    let target = plan.project.target.format;
    let sources = plan
        .project
        .sources
        .iter()
        .zip(&plan.packs)
        .enumerate()
        .map(|(index, (s, p))| PlanSource {
            id: s.id.clone(),
            index,
            name: s.name.clone(),
            compat: p.as_ref().map_or(Compat::Unknown, |p| p.meta.compat(target)),
            formats: p.as_ref().and_then(|p| p.meta.declared()),
            files: files[index],
            used: used[index],
            overlays: p
                .as_ref()
                .map(|p| p.overlays_for(target).into_iter().map(str::to_owned).collect())
                .unwrap_or_default(),
            icon_url: p.as_ref().and_then(|p| {
                Some(url(&plan.project.id, index, "pack.png", p.entry(p.find("pack.png")?).size, s.modified_at))
            }),
        })
        .collect();
    PlanPage {
        project: plan.project.id.clone(),
        target: plan.project.target.clone(),
        sources,
        totals,
        categories: categories
            .into_iter()
            .map(|(category, (files, conflicts))| CategoryCount { category, files, conflicts })
            .collect(),
        warnings: plan.warnings.clone(),
        total: hits.len(),
        offset: f.offset,
        assets,
        took_ms: started.elapsed().as_millis() as u64,
    }
}

fn row(plan: &Plan, a: &Asset, state: AssetState) -> AssetRow {
    let is_png = a.path.ends_with(".png");
    let target = Some(plan.project.target.format);
    let candidates = a
        .candidates
        .iter()
        .filter_map(|c| {
            let pack = plan.packs[c.source].as_deref()?;
            let entry = pack.entry(c.entry);
            let size = if is_png { pack.head(c.entry, 33).ok().and_then(|h| png::size(&h)) } else { None };
            let frames = size.and_then(|(w, h)| {
                let meta = pack.read(pack.resolve(&format!("{}.mcmeta", a.path), target)?).ok()?;
                let (fw, fh, _) = png::frame_size(&meta, w, h)?;
                Some((w / fw) * (h / fh))
            });
            Some(CandidateRow {
                source: c.source,
                size: entry.size,
                width: size.map(|s| s.0),
                height: size.map(|s| s.1),
                frames,
                same: c.same,
                hidden: c.hidden,
                url: url(&plan.project.id, c.source, &a.path, entry.size, plan.project.sources[c.source].modified_at),
            })
        })
        .collect();
    AssetRow {
        path: a.path.to_string(),
        category: a.category,
        state,
        winners: a.used().to_vec(),
        left_out: if let Outcome::Out(why) = a.outcome { Some(why) } else { None },
        rule: a.rule,
        follows: a.follows,
        candidates,
    }
}

/// Address of a file in the asset provider. The version part changes with the pack, so the UI can
/// keep images for ever. The place in the list is not enough: packs can be reordered.
fn url(project: &str, source: usize, path: &str, size: u64, modified: i64) -> String {
    format!("/respack/{project}/{source}/{}?v={modified:x}-{size:x}", encode(path))
}

/// Percent-encode a path, keeping the slashes.
pub fn encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("%{b:02X}"));
        }
    }
    out
}
