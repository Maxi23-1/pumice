//! Hangar, PaperMC's catalogue of server plugins.

use crate::curated;
use crate::model::*;
use crate::modrinth::title;
use crate::source::*;
use futures_util::future::BoxFuture;
use pumice_base::content::ContentKind;
use pumice_base::net::{Hash, hash_file};
use pumice_base::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
use url::Url;

pub const ID: &str = "hangar";
const API: &str = "https://hangar.papermc.io/api/v1";
const TTL: Duration = Duration::from_secs(10 * 60);
/// The documented page size; more works today but is not promised.
const PAGE: u32 = 25;
const CATEGORIES: &[&str] =
    &["admin_tools", "chat", "dev_tools", "economy", "gameplay", "games", "protection", "role_playing", "world_management", "misc"];

pub struct Hangar;

fn url(path: &str, params: &[(&str, String)]) -> Result<String> {
    Ok(Url::parse_with_params(&format!("{API}{path}"), params)?.into())
}

fn seg(s: &str) -> Result<&str> {
    let ok =
        !s.is_empty() && s.len() <= 80 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && !s.contains("..");
    if ok { Ok(s) } else { Err(Error::invalid(format!("\"{s}\" is not a valid Hangar id"))) }
}

/// Server software to Hangar's three platforms.
fn platform(loader: &str) -> Option<&'static str> {
    Some(match loader {
        "paper" | "folia" | "purpur" | "spigot" | "bukkit" => "PAPER",
        "velocity" => "VELOCITY",
        "waterfall" | "bungeecord" => "WATERFALL",
        _ => return None,
    })
}

fn platforms(loaders: &[String]) -> Vec<&'static str> {
    let mut v: Vec<_> = loaders.iter().filter_map(|l| platform(l)).collect();
    v.dedup();
    v
}

#[derive(Deserialize)]
struct Page<T> {
    pagination: Pagination,
    result: Vec<T>,
}

#[derive(Deserialize)]
struct Pagination {
    count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProject {
    id: u64,
    name: String,
    namespace: RawNamespace,
    #[serde(default, deserialize_with = "nullable")]
    stats: RawStats,
    #[serde(default, deserialize_with = "nullable")]
    category: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default, deserialize_with = "nullable")]
    created_at: String,
    #[serde(default, deserialize_with = "nullable")]
    last_updated: String,
    #[serde(default)]
    avatar_url: Option<String>,
    #[serde(default)]
    settings: Value,
    #[serde(default, deserialize_with = "nullable")]
    supported_platforms: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct RawNamespace {
    owner: String,
    slug: String,
}

#[derive(Deserialize, Default)]
struct RawStats {
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    stars: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVersion {
    id: u64,
    project_id: u64,
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    created_at: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    channel: Value,
    #[serde(default)]
    stats: Value,
    #[serde(default, deserialize_with = "nullable")]
    downloads: BTreeMap<String, RawDownload>,
    #[serde(default, deserialize_with = "nullable")]
    plugin_dependencies: BTreeMap<String, Vec<RawDependency>>,
    #[serde(default, deserialize_with = "nullable")]
    platform_dependencies: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDownload {
    #[serde(default)]
    file_info: Option<RawFile>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    download_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    name: String,
    #[serde(default)]
    size_bytes: u64,
    #[serde(default)]
    sha256_hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDependency {
    name: String,
    #[serde(default)]
    project_id: Option<u64>,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    external_url: Option<String>,
}

/// The first link that leads to a code host.
fn source_link(settings: &Value) -> Option<String> {
    let groups = settings["links"].as_array().into_iter().flatten();
    let mut links = groups.flat_map(|g| g["links"].as_array().into_iter().flatten()).filter_map(|l| l["url"].as_str());
    links.find(|u| crate::twins::repository(u).is_some()).map(str::to_string)
}

fn hit(p: &RawProject) -> SearchHit {
    let license = p.settings["license"]["type"].as_str().or_else(|| p.settings["license"]["name"].as_str()).map(str::to_string);
    let mut loaders: Vec<String> = p.supported_platforms.keys().map(|k| k.to_ascii_lowercase()).collect();
    if p.settings["tags"].as_array().is_some_and(|t| t.iter().any(|t| t == "SUPPORTS_FOLIA")) {
        loaders.push("folia".into());
    }
    SearchHit {
        provider: ID.into(),
        project_id: p.id.to_string(),
        slug: p.namespace.slug.clone(),
        kind: ContentKind::Plugin,
        kinds: vec![ContentKind::Plugin],
        title: p.name.clone(),
        description: p.description.clone(),
        author: p.namespace.owner.clone(),
        icon_url: p.avatar_url.clone(),
        banner_url: None,
        color: None,
        categories: vec![p.category.clone()],
        loaders,
        // Velocity and Waterfall count their own versions, not the game's.
        game_versions: p.supported_platforms.get("PAPER").cloned().unwrap_or_default(),
        downloads: p.stats.downloads,
        follows: p.stats.stars,
        created_at: parse_date(&p.created_at),
        updated_at: parse_date(&p.last_updated),
        open_source: license.as_deref().and_then(curated::is_open_source),
        license,
        environment: Some(Environment::Server),
        performance: None,
        performance_max: None,
        url: Some(format!("https://hangar.papermc.io/{}/{}", p.namespace.owner, p.namespace.slug)),
        source_url: source_link(&p.settings),
        downloadable: true,
        latest_version: None,
        size: None,
        required_dependencies: None,
        also_on: vec![],
        installed: None,
    }
}

/// `wanted` platforms come first, so that the primary file is the right one.
fn version_of(v: RawVersion, wanted: &[&str]) -> Version {
    let mut names: Vec<&String> = v.downloads.keys().collect();
    names.sort_by_key(|n| (!wanted.contains(&n.as_str()), n.as_str() != "PAPER"));
    let external = v.downloads.values().find_map(|d| d.external_url.clone());
    let mut files: Vec<VersionFile> = Vec::new();
    for d in names.iter().filter_map(|n| v.downloads.get(*n)) {
        let file = match &d.file_info {
            Some(f) => VersionFile {
                name: f.name.clone(),
                url: d.download_url.clone(),
                size: f.size_bytes,
                primary: files.is_empty(),
                sha256: f.sha256_hash.clone(),
                ..Default::default()
            },
            // Hosted somewhere else: only the page can be opened.
            None => VersionFile { name: format!("{}.jar", v.name), primary: files.is_empty(), ..Default::default() },
        };
        if !files.iter().any(|f| f.sha256.is_some() && f.sha256 == file.sha256) {
            files.push(file);
        }
    }
    let platform = names.first().map(|n| n.to_string()).unwrap_or_default();
    Version {
        provider: ID.into(),
        project_id: v.project_id.to_string(),
        id: v.id.to_string(),
        name: v.name.clone(),
        number: v.name,
        channel: match v.channel["name"].as_str().unwrap_or_default().to_ascii_lowercase().as_str() {
            "release" => Channel::Release,
            c if c.contains("alpha") || c.contains("snapshot") || c.contains("dev") => Channel::Alpha,
            _ => Channel::Beta,
        },
        published_at: parse_date(&v.created_at),
        downloads: v.stats["totalDownloads"].as_u64().unwrap_or(0),
        game_versions: v.platform_dependencies.get("PAPER").cloned().unwrap_or_default(),
        loaders: names.iter().map(|n| n.to_ascii_lowercase()).collect(),
        environment: Some(Environment::Server),
        files,
        dependencies: v
            .plugin_dependencies
            .get(&platform)
            .into_iter()
            .flatten()
            .map(|d| Dependency {
                kind: if d.required { DepKind::Required } else { DepKind::Optional },
                project_id: d.project_id.map(|i| i.to_string()),
                version_id: None,
                name: Some(d.name.clone()),
                url: d.external_url.clone(),
            })
            .collect(),
        changelog: v.description,
        url: external,
    }
}

async fn version(ctx: &Ctx, id: &str) -> Result<Version> {
    let v: RawVersion = ctx.net.get_json_cached(&url(&format!("/versions/{}", seg(id)?), &[])?, TTL).await?;
    Ok(version_of(v, &[]))
}

impl Source for Hangar {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self, _: &Ctx) -> SourceInfo {
        SourceInfo {
            id: ID.into(),
            name: "Hangar".into(),
            website: "https://hangar.papermc.io".into(),
            status: SourceStatus::Ready,
            kinds: vec![ContentKind::Plugin],
            search_url: "https://hangar.papermc.io/?query={query}".into(),
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        vec!["hangarcdn.papermc.io".into(), "hangar.papermc.io".into()]
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            // A leading minus sorts from high to low; the default is the other way round.
            let sort = match q.sort {
                SortBy::Relevance if !q.text.is_empty() => None,
                SortBy::Relevance => Some("-recent_downloads"),
                SortBy::Downloads => Some("-downloads"),
                SortBy::Follows => Some("-stars"),
                SortBy::Newest => Some("-newest"),
                SortBy::Updated => Some("-updated"),
            };
            let mut params = vec![("offset", q.offset.to_string()), ("limit", q.limit.clamp(1, PAGE).to_string())];
            params.extend(sort.map(|s| ("sort", s.to_string())));
            if !q.text.is_empty() {
                params.push(("query", q.text.clone()));
            }
            let mut applied = Vec::new();
            let wanted = platforms(&q.loaders);
            if let [one] = wanted[..] {
                params.push(("platform", one.into()));
                applied.push(Filter::Loaders);
                if let ([v], "PAPER") = (&q.game_versions[..], one) {
                    params.push(("version", v.clone()));
                    applied.push(Filter::GameVersions);
                }
            }
            if let [c] = &q.categories[..] {
                params.push(("category", c.clone()));
                applied.push(Filter::Categories);
            }
            if let Some(a) = &q.author {
                params.push(("owner", a.clone()));
                applied.push(Filter::Author);
            }
            // Every plugin runs on the server.
            if q.environment == Some(Environment::Server) {
                applied.push(Filter::Environment);
            }
            let page: Page<RawProject> = ctx.net.get_json_cached(&url("/projects", &params)?, TTL).await?;
            Ok(SearchPage { hits: page.result.iter().map(hit).collect(), total: page.pagination.count, applied, note: None })
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(async move {
            let p: RawProject = ctx.net.get_json_cached(&url(&format!("/projects/{}", seg(id)?), &[])?, TTL).await?;
            let slug = seg(&p.namespace.slug)?;
            let body = ctx.net.get_text_cached(&url(&format!("/pages/main/{slug}"), &[])?, TTL).await.unwrap_or_default();
            let members: Value = ctx
                .net
                .get_json_cached(&url(&format!("/projects/{slug}/members"), &[("limit", "25".into())])?, TTL)
                .await
                .unwrap_or_default();
            let mut links = Vec::new();
            for l in p.settings["links"].as_array().into_iter().flatten().flat_map(|g| g["links"].as_array().into_iter().flatten()) {
                let (Some(name), Some(url)) = (l["name"].as_str(), l["url"].as_str()) else { continue };
                let lower = name.to_ascii_lowercase();
                let kind = ["source", "issues", "wiki", "donate", "discord"]
                    .into_iter()
                    .find(|k| lower.contains(k) || url.contains(&format!("{k}.gg")));
                links.push(Link { kind: kind.unwrap_or("other").into(), label: name.into(), url: url.into() });
            }
            Ok(Project {
                hit: hit(&p),
                body,
                body_format: BodyFormat::Markdown,
                gallery: vec![],
                links,
                license_name: p.settings["license"]["name"].as_str().map(str::to_string),
                license_url: p.settings["license"]["url"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                team: members["result"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| {
                        let name = m["user"].as_str()?;
                        Some(Member {
                            name: name.into(),
                            role: m["title"].as_str().unwrap_or_default().into(),
                            avatar_url: None,
                            url: Some(format!("https://hangar.papermc.io/{name}")),
                        })
                    })
                    .collect(),
            })
        })
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            for id in ids {
                match ctx.net.get_json_cached::<RawProject>(&url(&format!("/projects/{}", seg(id)?), &[])?, TTL).await {
                    Ok(p) => out.push(hit(&p)),
                    Err(e) if e.code == ErrorCode::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(out)
        })
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let wanted = platforms(&q.loaders);
            if !q.loaders.is_empty() && wanted.is_empty() {
                return Ok(vec![]);
            }
            let mut out: Vec<Version> = Vec::new();
            // Development builds can bury the releases, so read those on their own first.
            for channel in [Some("Release"), None] {
                let mut params = vec![("limit", PAGE.to_string()), ("offset", "0".into())];
                params.extend(channel.map(|c| ("channel", c.to_string())));
                if let [one] = wanted[..] {
                    params.push(("platform", one.into()));
                    if let ([v], "PAPER") = (&q.game_versions[..], one) {
                        params.push(("platformVersion", v.clone()));
                    }
                }
                let page: Page<RawVersion> =
                    ctx.net.get_json_cached(&url(&format!("/projects/{}/versions", seg(project)?), &params)?, TTL).await?;
                for v in page.result {
                    let v = version_of(v, &wanted);
                    if !out.iter().any(|o| o.id == v.id) {
                        out.push(Version { changelog: None, ..v });
                    }
                }
            }
            let games = VersionQuery { game_versions: q.game_versions.clone(), loaders: vec![] };
            out.retain(|v| games.accepts(v) || v.game_versions.is_empty());
            out.sort_by_key(|v| std::cmp::Reverse(v.published_at));
            Ok(out)
        })
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            for (_, id) in ids {
                match version(ctx, id).await {
                    Ok(v) => out.push(v),
                    Err(e) if e.code == ErrorCode::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(out)
        })
    }

    fn changelog<'a>(&'a self, ctx: &'a Ctx, _: &'a str, v: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(version(ctx, v).await?.changelog.unwrap_or_default()) })
    }

    fn categories<'a>(&'a self, _: &'a Ctx, kind: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async move {
            if kind != ContentKind::Plugin {
                return Ok(vec![]);
            }
            let one =
                |c: &&str| Category { provider: ID.into(), id: c.to_string(), name: title(c), group: "categories".into(), icon: None };
            Ok(CATEGORIES.iter().map(one).collect())
        })
    }

    /// Hangar can only tell the project of a file, so the version is found by its checksum.
    fn identify<'a>(&'a self, ctx: &'a Ctx, files: &'a [LocalFile]) -> BoxFuture<'a, Result<HashMap<String, Version>>> {
        Box::pin(async move {
            let mut out = HashMap::new();
            for f in files.iter().filter(|f| f.kind == ContentKind::Plugin) {
                let disk = f.disk.clone();
                let sha256 = fsx::blocking(move || hash_file(&disk, &Hash::Sha256(String::new()))).await?;
                let p: RawProject = match ctx.net.get_json_cached(&url(&format!("/versions/hash/{sha256}"), &[])?, TTL).await {
                    Ok(p) => p,
                    Err(e) if e.code == ErrorCode::NotFound => continue,
                    Err(e) => return Err(e),
                };
                let list = self.versions(ctx, &p.id.to_string(), &VersionQuery::default()).await?;
                let same = |v: &Version| v.files.iter().any(|x| x.sha256.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(&sha256)));
                if let Some(v) = list.into_iter().find(same) {
                    out.insert(f.sha1.clone(), v);
                }
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_version() {
        let raw = || -> RawVersion {
            serde_json::from_value(json!({"id":36441,"projectId":31,"name":"5.13.2","channel":{"name":"Release"},"createdAt":"2026-12-26T09:25:05.693836Z",
                "downloads":{"PAPER":{"fileInfo":{"name":"Via.jar","sizeBytes":6,"sha256Hash":"aa"},"externalUrl":null,"downloadUrl":"https://hangarcdn.papermc.io/a"},
                             "VELOCITY":{"fileInfo":{"name":"ViaV.jar","sizeBytes":7,"sha256Hash":"bb"},"externalUrl":null,"downloadUrl":"https://hangarcdn.papermc.io/b"}},
                "pluginDependencies":{"PAPER":[{"name":"ViaBackwards","projectId":12,"required":true,"externalUrl":null,"platform":"PAPER"}]},
                "platformDependencies":{"PAPER":["1.10","26.4"],"VELOCITY":["3.4"]}})).unwrap()
        };
        let v = version_of(raw(), &[]);
        assert_eq!((v.primary().unwrap().name.as_str(), v.game_versions.len(), v.requires().count()), ("Via.jar", 2, 1));
        assert!(v.published_at > 0);
        let v = version_of(raw(), &["VELOCITY"]);
        assert_eq!((v.primary().unwrap().name.as_str(), v.requires().count()), ("ViaV.jar", 0));
        let ext: RawVersion = serde_json::from_value(
            json!({"id":1,"projectId":2,"name":"1","downloads":{"PAPER":{"fileInfo":null,"externalUrl":"https://x.y","downloadUrl":null}}}),
        )
        .unwrap();
        let v = version_of(ext, &[]);
        assert_eq!(v.url.as_deref(), Some("https://x.y"));
        assert!(download_of(&v).is_err());
    }
}
