//! One search over every catalogue.

use crate::curseforge;
use crate::model::*;
use crate::modfile;
use crate::scan;
use crate::source::{self, Category, Filter, SearchPage, SearchQuery, SortBy, Source, SourceStatus, VersionQuery};
use crate::twins::{Match, compare};
use futures_util::future::join_all;
use pumice_base::content::{ContentEntry, ContentKind};
use pumice_base::instance::GameKind;
use pumice_base::prelude::*;
use std::collections::{HashMap, VecDeque};

fn default_limit() -> u32 {
    20
}
fn default_kind() -> ContentKind {
    ContentKind::Mod
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchParams {
    #[serde(default)]
    pub query: String,
    #[serde(default = "default_kind")]
    pub kind: ContentKind,
    /// Source ids. Empty means every source that has this kind and works.
    #[serde(default)]
    pub providers: Vec<String>,
    /// Marks what this instance already has.
    #[serde(default)]
    pub instance: Option<String>,
    /// Take the game version, loader and shader loader from the instance.
    #[serde(default)]
    pub match_instance: bool,
    /// Any of these.
    #[serde(default)]
    pub game_versions: Vec<String>,
    /// Any of these.
    #[serde(default)]
    pub loaders: Vec<String>,
    /// All of these.
    #[serde(default)]
    pub categories: Vec<String>,
    /// None of these.
    #[serde(default)]
    pub exclude_categories: Vec<String>,
    #[serde(default)]
    pub sort: SortBy,
    /// SPDX ids, any of these, for example `MIT`.
    #[serde(default)]
    pub licenses: Vec<String>,
    #[serde(default)]
    pub open_source: bool,
    #[serde(default)]
    pub environment: Option<Environment>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub min_downloads: u64,
    /// Finds projects few people know about.
    #[serde(default)]
    pub max_downloads: Option<u64>,
    #[serde(default)]
    pub updated_within_days: Option<u32>,
    #[serde(default)]
    pub created_within_days: Option<u32>,
    /// Bytes, compared with the newest file.
    #[serde(default)]
    pub max_size: Option<u64>,
    /// BCP 47 tag. No integrated source publishes it yet, so it is reported as ignored.
    #[serde(default)]
    pub language: Option<String>,
    /// Shaders only: any of `iris`, `optifine`, `vanilla`, `canvas`.
    #[serde(default)]
    pub shader_loaders: Vec<String>,
    #[serde(default)]
    pub performance: Vec<PerformanceImpact>,
    /// Only projects that need this one (id or slug).
    #[serde(default)]
    pub depends_on: Option<String>,
    /// Only projects whose newest file needs nothing else.
    #[serde(default)]
    pub no_dependencies: bool,
    #[serde(default)]
    pub hide_installed: bool,
    /// `next` of the previous answer, to continue it.
    #[serde(default)]
    pub cursor: Option<String>,
    /// 1 to 50.
    #[serde(default = "default_limit")]
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProviderReport {
    pub provider: String,
    /// Matches on that site, before the filters applied here.
    pub total: u64,
    /// Criteria checked here, on the results received. The total does not account for them.
    pub filtered_here: Vec<Filter>,
    /// Criteria this source has no data for. Its results were not filtered by them.
    pub ignored: Vec<Filter>,
    pub note: Option<Text>,
    /// Why this source gave nothing. The others are not affected.
    pub error: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    /// Pass as `cursor` to get more. Null at the end.
    pub next: Option<String>,
    pub providers: Vec<ProviderReport>,
}

/// Results of one source with the position each one had there.
struct Lane {
    id: String,
    hits: VecDeque<(u32, SearchHit)>,
    /// Position after the last result received.
    end: u32,
    more: bool,
    report: ProviderReport,
}

/// Pages fetched per source when results are thrown away here.
const MAX_PAGES: u32 = 3;

pub async fn search(ctx: &Ctx, p: SearchParams) -> Result<SearchResult> {
    let mut q = SearchQuery {
        text: p.query.trim().to_string(),
        kind: p.kind,
        game_versions: p.game_versions,
        loaders: p.loaders,
        categories: p.categories,
        exclude_categories: p.exclude_categories,
        sort: p.sort,
        licenses: p.licenses,
        open_source: p.open_source,
        environment: p.environment,
        author: p.author.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()),
        min_downloads: p.min_downloads,
        max_downloads: p.max_downloads,
        updated_after: p.updated_within_days.map(|d| now_ms() - d as i64 * 86_400_000),
        created_after: p.created_within_days.map(|d| now_ms() - d as i64 * 86_400_000),
        max_size: p.max_size,
        shader_loaders: p.shader_loaders,
        performance: p.performance,
        depends_on: p.depends_on.map(|a| a.trim().to_string()).filter(|a| !a.is_empty()),
        no_dependencies: p.no_dependencies,
        language: p.language,
        opens_in: None,
        instance: None,
        offset: 0,
        limit: p.limit.clamp(1, 50),
    };
    let mut installed: Vec<ContentEntry> = Vec::new();
    let mut game = GameKind::default();
    if let Some(i) = &p.instance {
        let inst = ctx.instances.find(i)?;
        game = inst.game;
        installed = scan::scan(ctx, &inst.id).await?.entries;
        if p.match_instance {
            let t = Target::of(&inst);
            q.instance = Some(inst.id.clone());
            if q.kind == ContentKind::World {
                q.opens_in = q.game_versions.is_empty().then(|| inst.mc_version.clone());
            } else if q.game_versions.is_empty() {
                q.game_versions = vec![inst.mc_version.clone()];
            }
            if q.loaders.is_empty() {
                q.loaders = t.search_loaders(q.kind);
            }
            if q.kind == ContentKind::Shaderpack && q.shader_loaders.is_empty() {
                q.shader_loaders = crate::shaders::formats(&inst, &installed);
            }
        }
    }

    let starts = parse_cursor(p.cursor.as_deref())?;
    let mut lanes: Vec<(Arc<dyn Source>, u32)> = Vec::new();
    let off = source::settings(ctx).disabled_sources;
    for s in source::all(ctx) {
        let info = s.info(ctx);
        let asked = p.providers.iter().any(|x| x == s.id());
        let usable = info.serves(q.kind, game) && info.status == SourceStatus::Ready && !off.iter().any(|o| o == s.id());
        // A source the user named is asked anyway, so that the answer says what is wrong with it.
        if !asked && !(p.providers.is_empty() && usable) {
            continue;
        }
        match &starts {
            None => lanes.push((s, 0)),
            Some(m) => lanes.extend(m.get(s.id()).map(|o| (s, *o))),
        }
    }
    if let Some(bad) = p.providers.iter().find(|x| source::get(ctx, x).is_err()) {
        return Err(Error::not_found(format!("There is no content source called \"{bad}\"")));
    }

    let lanes = join_all(lanes.into_iter().map(|(s, start)| lane(ctx, s, &q, start))).await;
    let mark = |mut h: SearchHit| {
        h.installed = find_installed(&installed, &h);
        h
    };
    Ok(merge(lanes, q.sort, q.limit as usize, &q.text, p.hide_installed, &mark))
}

/// `modrinth:20,curseforge:12`: where each source continues. Sources that ended are absent.
fn parse_cursor(c: Option<&str>) -> Result<Option<HashMap<String, u32>>> {
    let Some(c) = c.filter(|c| !c.is_empty()) else { return Ok(None) };
    let one = |p: &str| p.rsplit_once(':').and_then(|(k, v)| Some((k.to_string(), v.parse().ok()?)));
    c.split(',').map(one).collect::<Option<_>>().map(Some).ok_or_else(|| Error::invalid("The search cursor is not valid"))
}

async fn lane(ctx: &Ctx, s: Arc<dyn Source>, q: &SearchQuery, start: u32) -> Lane {
    let mut lane = Lane {
        id: s.id().to_string(),
        hits: VecDeque::new(),
        end: start,
        more: false,
        report: ProviderReport { provider: s.id().to_string(), total: 0, filtered_here: vec![], ignored: vec![], note: None, error: None },
    };
    if let Err(e) = fill(ctx, &*s, q, &mut lane).await {
        tracing::info!(source = lane.id, "search failed: {e}");
        lane.report.error = Some(e);
        // Keep what arrived before the failure, and let the next page try again.
        lane.more = lane.report.total > lane.end as u64;
    }
    lane
}

async fn fill(ctx: &Ctx, s: &dyn Source, q: &SearchQuery, lane: &mut Lane) -> Result<()> {
    let mut q = q.clone();
    let mut known: Vec<Filter> = Vec::new();
    for _ in 0..MAX_PAGES {
        q.offset = lane.end;
        let SearchPage { hits, total, applied, note } = s.search(ctx, &q).await?;
        let count = hits.len() as u32;
        lane.report.total = total;
        lane.report.note = note.or(lane.report.note.take());
        let left: Vec<Filter> = q.active().into_iter().filter(|f| !applied.contains(f)).collect();
        let hits =
            if left.iter().any(|f| matches!(f, Filter::MaxSize | Filter::NoDependencies)) { s.enrich(ctx, hits).await? } else { hits };
        // A filter counts as ignored when nothing in the answer could be judged by it.
        for f in &left {
            if !known.contains(f) && hits.iter().any(|h| judge(&q, h, *f).is_some()) {
                known.push(*f);
            }
        }
        for (i, h) in hits.into_iter().enumerate() {
            if left.iter().all(|f| judge(&q, &h, *f) != Some(false)) {
                lane.hits.push_back((lane.end + i as u32, h));
            }
        }
        lane.end += count;
        lane.more = count > 0 && (lane.end as u64) < total;
        lane.report.ignored = left.iter().filter(|f| !known.contains(f)).copied().collect();
        lane.report.filtered_here = known.clone();
        if !lane.more || lane.hits.len() >= q.limit as usize || left.is_empty() {
            break;
        }
        // Results are being thrown away: ask for bigger pages.
        q.limit = 50;
    }
    Ok(())
}

/// Does a hit meet one criterion? `None` when it does not say.
fn judge(q: &SearchQuery, h: &SearchHit, f: Filter) -> Option<bool> {
    let any =
        |want: &[String], have: &[String]| (!have.is_empty()).then(|| want.iter().any(|w| have.iter().any(|x| x.eq_ignore_ascii_case(w))));
    match f {
        Filter::GameVersions => match &q.opens_in {
            Some(game) => crate::maps::opens(&h.game_versions, game),
            None => any(&q.game_versions, &h.game_versions),
        },
        Filter::Loaders => any(&q.loaders, &h.loaders),
        Filter::Categories => Some(q.categories.iter().all(|c| has_category(h, c))),
        Filter::ExcludeCategories => Some(!q.exclude_categories.iter().any(|c| has_category(h, c))),
        Filter::Licenses => h.license.as_ref().map(|l| q.licenses.iter().any(|w| w.eq_ignore_ascii_case(l))),
        Filter::OpenSource => h.open_source,
        Filter::Environment => match (q.environment?, h.environment?) {
            (Environment::Client, e) => Some(e.runs_on_client_alone()),
            (Environment::Server, e) => Some(e.runs_on_server_alone()),
            (w, e) => Some(w == e),
        },
        Filter::Author => q.author.as_ref().map(|a| h.author.eq_ignore_ascii_case(a)),
        Filter::MinDownloads => Some(h.downloads >= q.min_downloads),
        Filter::MaxDownloads => Some(h.downloads <= q.max_downloads?),
        Filter::CreatedWithin => (h.created_at > 0).then_some(h.created_at >= q.created_after?),
        Filter::UpdatedWithin => (h.updated_at > 0).then_some(h.updated_at >= q.updated_after?),
        Filter::MaxSize => Some(h.size? <= q.max_size?),
        Filter::Language => None,
        Filter::ShaderLoaders => any(&q.shader_loaders, &h.loaders),
        Filter::Performance => h.performance.map(|p| q.performance.iter().any(|w| (p..=h.performance_max.unwrap_or(p)).contains(w))),
        Filter::DependsOn => {
            let want = q.depends_on.as_ref()?;
            // Hits name their dependencies by id only.
            want.parse::<u32>().ok()?;
            Some(h.required_dependencies.as_ref()?.contains(want))
        }
        Filter::NoDependencies => Some(h.required_dependencies.as_ref()?.is_empty()),
    }
}

fn has_category(h: &SearchHit, want: &str) -> bool {
    let alias = if h.provider == curseforge::ID { curseforge::category_name(want) } else { want };
    h.categories.iter().any(|c| squash(c) == squash(alias) || squash(c) == squash(want))
}

fn sort_key(h: &SearchHit, sort: SortBy) -> i64 {
    match sort {
        SortBy::Downloads => h.downloads as i64,
        SortBy::Newest => h.created_at,
        SortBy::Updated => h.updated_at,
        // Likes on one site do not compare with follows on another.
        SortBy::Relevance | SortBy::Follows => 0,
    }
}

/// The same project published twice.
pub(crate) fn same(a: &SearchHit, b: &SearchHit) -> bool {
    compare(a, b) == Match::Same
}

/// Take turns between the sources, or follow the sort order when its values can be compared.
fn merge(
    mut lanes: Vec<Lane>,
    sort: SortBy,
    limit: usize,
    text: &str,
    hide_installed: bool,
    mark: &dyn Fn(SearchHit) -> SearchHit,
) -> SearchResult {
    let mut out: Vec<SearchHit> = Vec::new();
    let comparable = !matches!(sort, SortBy::Relevance | SortBy::Follows);
    let mut turn = 0;
    // An exact name comes first whichever source has it.
    if !comparable && !text.is_empty() {
        let exact = |l: &Lane| l.hits.front().is_some_and(|(_, h)| squash(&h.title) == squash(text) || squash(&h.slug) == squash(text));
        turn = lanes.iter().position(exact).unwrap_or(0);
    }
    while out.len() < limit {
        let next = if comparable {
            // The first source wins ties, so the order is stable.
            let heads = lanes.iter().enumerate().filter_map(|(i, l)| Some((i, sort_key(&l.hits.front()?.1, sort))));
            heads.max_by_key(|(i, k)| (*k, std::cmp::Reverse(*i))).map(|(i, _)| i)
        } else {
            (0..lanes.len()).map(|n| (turn + n) % lanes.len()).find(|i| !lanes[*i].hits.is_empty())
        };
        let Some(i) = next else { break };
        turn = i + 1;
        let Some((_, h)) = lanes[i].hits.pop_front() else { break };
        if let Some(first) = out.iter_mut().find(|o| same(o, &h) && !o.also_on.iter().any(|t| t.provider == h.provider)) {
            first.also_on.push(Twin { provider: h.provider, project_id: h.project_id, slug: h.slug, url: h.url, downloads: h.downloads });
            // It may be installed from the other site.
            let twin = first.clone();
            first.installed = first.installed.take().or_else(|| mark(twin).installed);
            continue;
        }
        let h = mark(h);
        if !(hide_installed && h.installed.is_some()) {
            out.push(h);
        }
    }
    // Continue at the first result that was not shown.
    let next: Vec<String> = lanes
        .iter()
        .filter_map(|l| match l.hits.front() {
            Some((at, _)) => Some(format!("{}:{at}", l.id)),
            None => l.more.then(|| format!("{}:{}", l.id, l.end)),
        })
        .collect();
    SearchResult { hits: out, next: (!next.is_empty()).then(|| next.join(",")), providers: lanes.into_iter().map(|l| l.report).collect() }
}

/// By origin first; then by a mod id that equals the slug, for files that came from elsewhere.
pub fn find_installed(entries: &[ContentEntry], h: &SearchHit) -> Option<Installed> {
    let mut ids = vec![(h.provider.as_str(), h.project_id.as_str())];
    ids.extend(h.also_on.iter().map(|t| (t.provider.as_str(), t.project_id.as_str())));
    let by_origin = entries.iter().find(|e| e.origin.as_ref().is_some_and(|o| ids.contains(&(o.provider.as_str(), o.project_id.as_str()))));
    let slug = squash(&h.slug);
    let e = by_origin.or_else(|| {
        entries.iter().find(|e| {
            let known_here = e.origin.as_ref().is_some_and(|o| o.provider == h.provider);
            !known_here && h.kinds.contains(&e.kind) && e.mod_ids.iter().any(|i| squash(i) == slug)
        })
    })?;
    Some(Installed {
        path: e.path.clone(),
        version: e.version.clone(),
        version_id: e.origin.as_ref().map(|o| o.version_id.clone()),
        enabled: e.enabled,
    })
}

// ---------------------------------------------------------------- what fits an instance

/// What an instance can run.
#[derive(Debug, Clone)]
pub struct Target {
    pub mc_version: String,
    /// Mod loaders whose mods run here, best first.
    pub mod_loaders: Vec<String>,
}

impl Target {
    pub fn of(i: &Instance) -> Self {
        let mut mod_loaders: Vec<String> =
            i.loader.as_ref().map(|l| l.kind.compatible_mod_loaders().iter().map(|s| s.to_string()).collect()).unwrap_or_default();
        if i.game == GameKind::Horizon {
            mod_loaders = vec!["horizon".into()];
        }
        // NeoForge 47.1 for 1.20.1 is Forge under another name.
        if i.mc_version == "1.20.1" && mod_loaders == ["neoforge"] {
            mod_loaders.push("forge".into());
        }
        Self { mc_version: i.mc_version.clone(), mod_loaders }
    }

    /// Loader tags to search for.
    pub fn search_loaders(&self, kind: ContentKind) -> Vec<String> {
        match kind {
            ContentKind::Mod | ContentKind::Modpack => self.mod_loaders.clone(),
            _ => vec![],
        }
    }

    pub fn query(&self, kind: ContentKind) -> VersionQuery {
        // What Rust Edition runs depends on its build, and its own source looks at that.
        if kind == ContentKind::World || kind == ContentKind::Mod && self.mod_loaders == ["horizon"] {
            return VersionQuery { game_versions: vec![], loaders: self.search_loaders(kind) };
        }
        let loaders = match kind {
            ContentKind::Mod => self.mod_loaders.clone(),
            ContentKind::Datapack => vec!["datapack".into()],
            _ => vec![],
        };
        VersionQuery { game_versions: vec![self.mc_version.clone()], loaders }
    }

    /// The version to install: right loader first, then stable, then new.
    pub fn choose(&self, list: Vec<Version>) -> Option<Version> {
        let rank = |v: &Version| self.mod_loaders.iter().position(|l| v.loaders.contains(l)).unwrap_or(usize::MAX);
        let first = list.iter().map(rank).min()?;
        source::best(list.into_iter().filter(|v| rank(v) == first).collect())
    }
}

/// Whether the source mixes kinds under one project, in which case versions must be told apart.
pub fn suits_kind(v: &Version, kind: ContentKind) -> bool {
    let mod_loader = |l: &String| {
        !modfile::accepts(l).is_empty()
            || matches!(l.as_str(), "horizon" | "liteloader" | "legacy-fabric" | "ornithe" | "babric" | "rift" | "modloader")
    };
    let server = |l: &String| {
        matches!(l.as_str(), "paper" | "spigot" | "bukkit" | "purpur" | "folia" | "sponge" | "velocity" | "bungeecord" | "waterfall")
    };
    match kind {
        ContentKind::Plugin => v.loaders.is_empty() || v.loaders.iter().any(server),
        ContentKind::Mod => v.loaders.is_empty() || v.loaders.iter().any(mod_loader),
        ContentKind::Datapack => v.loaders.is_empty() || v.loaders.iter().any(|l| l == "datapack"),
        _ => true,
    }
}

// ---------------------------------------------------------------- content.project, versions, changelog, categories

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectParams {
    pub provider: String,
    /// Id or slug.
    pub project_id: String,
    /// Marks the project as installed when this instance has it.
    #[serde(default)]
    pub instance: Option<String>,
}

pub async fn project(ctx: &Ctx, p: ProjectParams) -> Result<Project> {
    let mut found = source::get(ctx, &p.provider)?.project(ctx, &p.project_id).await?;
    if let Some(i) = &p.instance {
        found.hit.installed = find_installed(&scan::scan(ctx, i).await?.entries, &found.hit);
    }
    Ok(found)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CardsParams {
    pub provider: String,
    /// At most a hundred are useful at once.
    pub project_ids: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionsParams {
    pub provider: String,
    pub project_id: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    /// The least stable channel to list. Everything when left out.
    #[serde(default)]
    pub channel: Option<Channel>,
    /// Picks the best version for this instance. Does not hide the others.
    #[serde(default)]
    pub instance: Option<String>,
    /// Kind to install, for projects that ship as several.
    #[serde(default)]
    pub kind: Option<ContentKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionList {
    /// Newest first.
    pub versions: Vec<Version>,
    /// Id of the version to install in the given instance. Null when none fits.
    pub recommended: Option<String>,
    /// Ids of the versions that run in the instance.
    pub compatible: Vec<String>,
    /// Id of the installed one.
    pub installed: Option<String>,
}

pub async fn versions(ctx: &Ctx, p: VersionsParams) -> Result<VersionList> {
    let s = source::get(ctx, &p.provider)?;
    let q = VersionQuery { game_versions: p.game_versions, loaders: p.loaders };
    let mut versions = s.versions(ctx, &p.project_id, &q).await?;
    versions.retain(|v| p.channel.is_none_or(|c| v.channel <= c) && p.kind.is_none_or(|k| suits_kind(v, k)));
    let mut out = VersionList { versions, recommended: None, compatible: vec![], installed: None };
    if let Some(i) = &p.instance {
        let inst = ctx.instances.find(i)?;
        let lock = scan::scan(ctx, &inst.id).await?;
        let project = out.versions.first().map(|v| v.project_id.clone()).unwrap_or_else(|| p.project_id.clone());
        let entry = lock.by_project(&p.provider, &project);
        out.installed = entry.and_then(|e| e.origin.as_ref()).map(|o| o.version_id.clone());
        let kind = match (p.kind, entry) {
            (Some(k), _) => k,
            (None, Some(e)) => e.kind,
            _ => s.cards(ctx, std::slice::from_ref(&project)).await?.first().map_or(ContentKind::Mod, |h| h.kind),
        };
        let t = Target::of(&inst);
        let fits = t.query(kind);
        if kind == ContentKind::World {
            let good: Vec<Version> =
                out.versions.iter().filter(|v| crate::maps::opens(&v.game_versions, &inst.mc_version) != Some(false)).cloned().collect();
            out.compatible = good.iter().map(|v| v.id.clone()).collect();
            out.recommended = crate::maps::choose(&good, &inst.mc_version).map(|v| v.id);
        // A mod without any loader to run it fits nowhere.
        } else if kind != ContentKind::Mod || !fits.loaders.is_empty() {
            let good: Vec<Version> = out.versions.iter().filter(|v| fits.accepts(v)).cloned().collect();
            out.compatible = good.iter().map(|v| v.id.clone()).collect();
            out.recommended = t.choose(good).map(|v| v.id);
        }
    }
    Ok(out)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangelogParams {
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Changelog {
    pub text: String,
    pub format: BodyFormat,
}

pub async fn changelog(ctx: &Ctx, p: ChangelogParams) -> Result<Changelog> {
    let text = source::get(ctx, &p.provider)?.changelog(ctx, &p.project_id, &p.version_id).await?;
    let format = if p.provider == curseforge::ID || p.provider == crate::spigot::ID { BodyFormat::Html } else { BodyFormat::Markdown };
    Ok(Changelog { text, format })
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CategoriesParams {
    pub kind: ContentKind,
    /// Empty means every source that works.
    #[serde(default)]
    pub providers: Vec<String>,
}

pub async fn categories(ctx: &Ctx, p: CategoriesParams) -> Result<Vec<Category>> {
    let list: Vec<_> = source::active(ctx)
        .into_iter()
        .filter(|s| s.info(ctx).kinds.contains(&p.kind) && (p.providers.is_empty() || p.providers.iter().any(|x| x == s.id())))
        .collect();
    let answers = join_all(list.iter().map(|s| s.categories(ctx, p.kind))).await;
    let mut out = Vec::new();
    let mut failed = None;
    for a in answers {
        match a {
            Ok(v) => out.extend(v),
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn blank(provider: &str, id: &str, title: &str, author: &str) -> SearchHit {
        SearchHit {
            provider: provider.into(),
            project_id: id.into(),
            slug: squash(title),
            kind: ContentKind::Mod,
            kinds: vec![ContentKind::Mod],
            title: title.into(),
            description: String::new(),
            author: author.into(),
            icon_url: None,
            banner_url: None,
            color: None,
            categories: vec![],
            loaders: vec![],
            game_versions: vec![],
            downloads: 0,
            follows: 0,
            created_at: 0,
            updated_at: 0,
            license: None,
            open_source: None,
            environment: None,
            performance: None,
            performance_max: None,
            url: None,
            source_url: None,
            downloadable: true,
            latest_version: None,
            size: None,
            required_dependencies: None,
            also_on: vec![],
            installed: None,
        }
    }

    fn lane_of(id: &str, start: u32, more: bool, hits: Vec<SearchHit>) -> Lane {
        let end = start + hits.len() as u32;
        Lane {
            id: id.into(),
            hits: hits.into_iter().enumerate().map(|(i, h)| (start + i as u32, h)).collect(),
            end,
            more,
            report: ProviderReport { provider: id.into(), total: 0, filtered_here: vec![], ignored: vec![], note: None, error: None },
        }
    }

    #[test]
    fn merging_is_fair_and_resumable() {
        let a =
            || lane_of("a", 0, true, vec![blank("a", "1", "JEI", "mezz"), blank("a", "2", "Sodium", "jelly"), blank("a", "3", "X", "x")]);
        let b = || {
            lane_of(
                "b",
                0,
                false,
                vec![blank("b", "9", "Other", "o"), blank("b", "8", "jei", "Mezz"), blank("b", "7", "Sodium", "someone else")],
            )
        };
        let r = merge(vec![a(), b()], SortBy::Relevance, 4, "", false, &|h| h);
        let ids: Vec<_> = r.hits.iter().map(|h| h.project_id.as_str()).collect();
        assert_eq!(ids, ["1", "9", "2", "3"], "one from each in turn, without the copy");
        assert_eq!(r.hits[0].also_on[0].project_id, "8");
        assert_eq!(r.next.as_deref(), Some("a:3,b:2"));
        assert_eq!(parse_cursor(r.next.as_deref()).unwrap().unwrap()["b"], 2);
        assert!(parse_cursor(Some("zzz")).is_err());

        let r = merge(vec![a(), b()], SortBy::Relevance, 10, "other", false, &|h| h);
        assert_eq!(r.hits[0].project_id, "9", "the exact name wins");
        assert_eq!(r.next.as_deref(), Some("a:3"), "the finished source is dropped");
        assert_eq!(r.hits.len(), 5, "same name by another author is another project");
    }

    #[test]
    fn sorted_merge_compares_values() {
        let d = |p: &str, id: &str, n| SearchHit { downloads: n, ..blank(p, id, id, p) };
        let r = merge(
            vec![
                lane_of("a", 0, false, vec![d("a", "a1", 50), d("a", "a2", 1)]),
                lane_of("b", 0, false, vec![d("b", "b1", 90), d("b", "b2", 20)]),
            ],
            SortBy::Downloads,
            3,
            "",
            false,
            &|h| h,
        );
        assert_eq!(r.hits.iter().map(|h| h.downloads).collect::<Vec<_>>(), [90, 50, 20]);
        assert_eq!(r.next.as_deref(), Some("a:1"));
    }

    #[test]
    fn judging() {
        let q = SearchQuery {
            max_size: Some(10),
            depends_on: Some("5".into()),
            environment: Some(Environment::Client),
            exclude_categories: vec!["optimization".into()],
            ..Default::default()
        };
        let mut h = blank("curseforge", "1", "x", "y");
        assert_eq!(judge(&q, &h, Filter::MaxSize), None);
        h.size = Some(11);
        h.required_dependencies = Some(vec!["5".into()]);
        h.environment = Some(Environment::Either);
        h.categories = vec!["Performance".into()];
        assert_eq!(judge(&q, &h, Filter::MaxSize), Some(false));
        assert_eq!(judge(&q, &h, Filter::DependsOn), Some(true));
        assert_eq!(judge(&q, &h, Filter::Environment), Some(true));
        assert_eq!(judge(&q, &h, Filter::ExcludeCategories), Some(false), "categories are matched across sites");
    }

    #[test]
    fn maps_open_in_their_version_and_newer_ones() {
        let q = SearchQuery { kind: ContentKind::World, opens_in: Some("1.20.4".into()), ..Default::default() };
        assert_eq!(q.active(), [Filter::GameVersions]);
        let of = |v: &[&str]| SearchHit { game_versions: v.iter().map(|s| s.to_string()).collect(), ..blank("x", "1", "a", "b") };
        for (have, want) in [
            (&["1.12.2"][..], Some(true)),
            (&["26.1", "1.20.4"], Some(true)),
            (&["1.20.10"], Some(false)),
            (&["26.1"], Some(false)),
            (&["24w10a"], None),
            (&[], None),
        ] {
            assert_eq!(judge(&q, &of(have), Filter::GameVersions), want, "{have:?}");
        }
    }

    #[test]
    fn choosing_a_version() {
        let v = |id: &str, loader: &str, channel, at| Version {
            provider: "x".into(),
            project_id: "p".into(),
            id: id.into(),
            name: id.into(),
            number: id.into(),
            channel,
            published_at: at,
            downloads: 0,
            game_versions: vec!["1.20.1".into()],
            loaders: vec![loader.into()],
            environment: None,
            files: vec![VersionFile::default()],
            dependencies: vec![],
            changelog: None,
            url: None,
        };
        let t = Target { mc_version: "1.20.1".into(), mod_loaders: vec!["quilt".into(), "fabric".into()] };
        let pick = |l: Vec<Version>| t.choose(l).map(|v| v.id);
        assert_eq!(pick(vec![v("f", "fabric", Channel::Release, 9), v("q", "quilt", Channel::Beta, 1)]).as_deref(), Some("q"));
        assert_eq!(
            pick(vec![
                v("old", "fabric", Channel::Release, 1),
                v("new", "fabric", Channel::Release, 2),
                v("beta", "fabric", Channel::Beta, 3)
            ])
            .as_deref(),
            Some("new")
        );
        assert_eq!(pick(vec![]), None);
    }
}
