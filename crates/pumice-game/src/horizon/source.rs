//! The catalogue of Rust Edition as one of the sources that people search in Discover.
//!
//! Its files are not handed out here: adding something means checking its signature, looking at the exact
//! build and perhaps compiling, which is the work of `horizon.add`.

use super::catalogue::{self, Index, Project as Entry, Version as Release};
use super::mods::HorizonKind;
use pumice_base::content::ContentKind;
use pumice_base::instance::GameKind;
use pumice_base::prelude::*;
use pumice_content::curated;
use pumice_content::model::*;
use pumice_content::modrinth::title;
use pumice_content::source::*;

pub(super) const ID: &str = "horizon";
type Fut<'a, T> = futures_util::future::BoxFuture<'a, Result<T>>;

pub(super) struct Catalogue;

fn kind_of(p: &Entry) -> ContentKind {
    match p.kind() {
        Some(HorizonKind::Resourcepack) => ContentKind::Resourcepack,
        Some(HorizonKind::Shader) => ContentKind::Shaderpack,
        Some(HorizonKind::Modpack) => ContentKind::Modpack,
        _ => ContentKind::Mod,
    }
}

fn day(d: &str) -> i64 {
    if d.contains('T') { parse_date(d) } else { parse_date(&format!("{d}T00:00:00Z")) }
}

fn page(p: &Entry) -> String {
    format!("https://playhorizon.dev/mods/{}", p.id)
}

fn hit(p: &Entry) -> SearchHit {
    let newest = p.versions.first();
    let first = p.versions.last().map_or(0, |v| day(&v.published));
    let updated = p.updated.as_deref().or(newest.map(|v| v.published.as_str())).map_or(first, day);
    let kind = kind_of(p);
    let impact = if kind == ContentKind::Shaderpack { curated::impact_of(&p.id, &p.categories) } else { (None, None) };
    SearchHit {
        provider: ID.into(),
        project_id: p.id.clone(),
        slug: p.id.clone(),
        kind,
        kinds: vec![kind],
        title: p.name.clone(),
        description: p.summary.clone(),
        author: p.authors.join(", "),
        icon_url: p.icon.clone(),
        banner_url: p.screenshots.first().cloned(),
        color: None,
        categories: p.categories.clone(),
        loaders: vec![ID.into()],
        game_versions: newest.map(|v| v.game.clone()).filter(|g| !g.is_empty()).into_iter().collect(),
        downloads: p.downloads,
        follows: 0,
        created_at: first,
        updated_at: updated,
        open_source: curated::is_open_source(&p.license),
        license: Some(p.license.clone()).filter(|l| !l.is_empty()),
        environment: None,
        performance: impact.0,
        performance_max: impact.1,
        url: Some(page(p)),
        source_url: Some(p.source.clone()).filter(|s| !s.is_empty()),
        downloadable: true,
        latest_version: newest.map(|v| v.version.clone()),
        size: newest.map(|v| v.file.size).filter(|s| *s > 0),
        required_dependencies: None,
        also_on: vec![],
        installed: None,
    }
}

fn version(p: &Entry, v: &Release) -> Version {
    Version {
        provider: ID.into(),
        project_id: p.id.clone(),
        id: v.version.clone(),
        name: format!("{} {}", p.name, v.version),
        number: v.version.clone(),
        channel: match v.version.to_ascii_lowercase() {
            n if n.contains("alpha") => Channel::Alpha,
            n if n.contains("beta") || n.contains("-rc") => Channel::Beta,
            _ => Channel::Release,
        },
        published_at: day(&v.published),
        downloads: 0,
        game_versions: Some(v.game.clone()).filter(|g| !g.is_empty()).into_iter().collect(),
        loaders: vec![ID.into()],
        environment: None,
        files: vec![VersionFile {
            name: v.file.name.clone(),
            size: v.file.size,
            primary: true,
            sha256: Some(v.file.sha256.clone()).filter(|h| !h.is_empty()),
            ..Default::default()
        }],
        dependencies: vec![],
        changelog: Some(v.changelog.clone()),
        url: Some(page(p)),
    }
}

/// The game version of a mod says little: one with full access is checked against the build when it is
/// added, and nothing else can tell before. So an instance sees them all, and its page explains the check.
fn search(i: &Index, q: &SearchQuery) -> SearchPage {
    let words: Vec<String> = q.text.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let mut found: Vec<(u32, SearchHit)> = i
        .projects
        .iter()
        .filter(|p| kind_of(p) == q.kind && p.companion_of.is_none())
        .filter(|p| q.categories.iter().all(|c| p.categories.contains(c)))
        .filter(|p| !q.exclude_categories.iter().any(|c| p.categories.contains(c)))
        .filter_map(|p| Some((catalogue::score(p, &words)?, hit(p))))
        .collect();
    found.sort_by_key(|(score, h)| {
        let key = match q.sort {
            SortBy::Relevance => return std::cmp::Reverse((u64::from(*score), h.downloads as i64)),
            SortBy::Downloads | SortBy::Follows => h.downloads as i64,
            SortBy::Newest => h.created_at,
            SortBy::Updated => h.updated_at,
        };
        std::cmp::Reverse((0, key))
    });
    let mut applied = vec![Filter::Loaders, Filter::Categories, Filter::ExcludeCategories, Filter::ShaderLoaders];
    if q.instance.is_some() {
        applied.push(Filter::GameVersions);
    }
    SearchPage {
        total: found.len() as u64,
        hits: found.into_iter().skip(q.offset as usize).take(q.limit as usize).map(|(_, h)| h).collect(),
        applied,
        note: None,
    }
}

async fn index(ctx: &Ctx) -> Result<Arc<Index>> {
    catalogue::index(ctx, &TaskCtx::silent()).await
}

fn entry<'a>(i: &'a Index, id: &str) -> Result<&'a Entry> {
    i.project(id).ok_or_else(|| Error::not_found("This is not in the catalogue of Rust Edition"))
}

impl Source for Catalogue {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self, _: &Ctx) -> SourceInfo {
        SourceInfo {
            id: ID.into(),
            name: "Horizon".into(),
            website: "https://playhorizon.dev".into(),
            status: SourceStatus::Ready,
            kinds: vec![ContentKind::Mod, ContentKind::Modpack, ContentKind::Resourcepack, ContentKind::Shaderpack],
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
            game: Some(GameKind::Horizon),
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        vec![]
    }

    fn image_hosts(&self) -> Vec<String> {
        ["horizon-rust.github.io", "raw.githubusercontent.com", "github.com", "playhorizon.dev"].map(String::from).to_vec()
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> Fut<'a, SearchPage> {
        Box::pin(async move {
            let i = index(ctx).await?;
            Ok(search(&i, q))
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> Fut<'a, Project> {
        Box::pin(async move {
            let i = index(ctx).await?;
            let p = entry(&i, id)?;
            let link = |kind: &str, label: &str, url: String| Link { kind: kind.into(), label: label.into(), url };
            let mut links = vec![link("website", "Horizon", page(p))];
            if !p.source.is_empty() {
                links.push(link("source", "Source", p.source.clone()));
            }
            Ok(Project {
                hit: hit(p),
                body: if p.description.is_empty() { p.summary.clone() } else { p.description.clone() },
                body_format: BodyFormat::Markdown,
                gallery: p
                    .screenshots
                    .iter()
                    .enumerate()
                    .map(|(n, url)| GalleryImage {
                        url: url.clone(),
                        full_url: url.clone(),
                        title: p.name.clone(),
                        description: String::new(),
                        featured: n == 0,
                    })
                    .collect(),
                links,
                license_name: Some(p.license.clone()).filter(|l| !l.is_empty()),
                license_url: None,
                team: p.authors.iter().map(|a| Member { name: a.clone(), role: String::new(), avatar_url: None, url: None }).collect(),
            })
        })
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> Fut<'a, Vec<SearchHit>> {
        Box::pin(async move {
            let i = index(ctx).await?;
            Ok(ids.iter().filter_map(|id| i.project(id)).map(hit).collect())
        })
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> Fut<'a, Vec<Version>> {
        Box::pin(async move {
            let i = index(ctx).await?;
            let p = entry(&i, project)?;
            Ok(p.versions.iter().map(|v| version(p, v)).filter(|v| q.accepts(v)).collect())
        })
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> Fut<'a, Vec<Version>> {
        Box::pin(async move {
            let i = index(ctx).await?;
            let one = |(id, v): &(String, String)| {
                let p = i.project(id)?;
                p.versions.iter().find(|x| x.version == *v).map(|x| version(p, x))
            };
            Ok(ids.iter().filter_map(one).collect())
        })
    }

    fn changelog<'a>(&'a self, ctx: &'a Ctx, project: &'a str, version: &'a str) -> Fut<'a, String> {
        Box::pin(async move {
            let i = index(ctx).await?;
            let v = entry(&i, project)?.versions.iter().find(|v| v.version == version);
            Ok(v.map(|v| v.changelog.clone()).unwrap_or_default())
        })
    }

    fn categories<'a>(&'a self, ctx: &'a Ctx, kind: ContentKind) -> Fut<'a, Vec<Category>> {
        Box::pin(async move {
            let i = index(ctx).await?;
            let mut count = std::collections::BTreeMap::<&str, usize>::new();
            for c in i.projects.iter().filter(|p| kind_of(p) == kind && p.companion_of.is_none()).flat_map(|p| &p.categories) {
                *count.entry(c).or_default() += 1;
            }
            let one = |id: &str| Category { provider: ID.into(), id: id.into(), name: title(id), group: "categories".into(), icon: None };
            // Words that a single author came up with are not something to choose from.
            Ok(count.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| one(id)).collect())
        })
    }

    /// Mods are updated together with the game, see `horizon.updateMods`.
    fn updates<'a>(&'a self, _: &'a Ctx, items: &'a [UpdateQuery]) -> Fut<'a, Vec<Option<Version>>> {
        Box::pin(async move { Ok(vec![None; items.len()]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_as_a_source() {
        let i = catalogue::tests::sample();
        let ids = |q: SearchQuery| search(&i, &q).hits.into_iter().map(|h| h.project_id).collect::<Vec<_>>();
        assert_eq!(ids(SearchQuery::default()), ["minimap", "zoom", "old"], "the popular ones first");
        let inside = search(&i, &SearchQuery { instance: Some("rusty".into()), ..Default::default() });
        assert_eq!(inside.total, 3, "what is checked when it is added is offered too");
        assert!(inside.applied.contains(&Filter::GameVersions));
        assert_eq!(ids(SearchQuery { text: "zoom".into(), ..Default::default() }), ["zoom", "old"]);
        assert_eq!(ids(SearchQuery { exclude_categories: vec!["utility".into()], ..Default::default() }), ["old"]);
        assert_eq!(ids(SearchQuery { kind: ContentKind::Shaderpack, ..Default::default() }), ["sun"]);
        assert!(ids(SearchQuery { kind: ContentKind::World, ..Default::default() }).is_empty());
        let page = search(&i, &SearchQuery { offset: 1, limit: 1, ..Default::default() });
        assert_eq!((page.total, page.hits[0].project_id.as_str(), page.hits[0].loaders[0].as_str()), (3, "zoom", "horizon"));
        let p = i.project("zoom").unwrap();
        let v = version(p, &p.versions[0]);
        assert!(v.files[0].url.is_none() && v.published_at > 0, "it is added by the tool of the project, not downloaded here");
    }
}
