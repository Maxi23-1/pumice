//! Modrinth, API v2.

use crate::curated;
use crate::model::*;
use crate::source::*;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use pumice_base::content::ContentKind;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use url::Url;

pub const ID: &str = "modrinth";
const API: &str = "https://api.modrinth.com/v2";
const SEARCH_TTL: Duration = Duration::from_secs(5 * 60);
const PROJECT_TTL: Duration = Duration::from_secs(10 * 60);
const TAG_TTL: Duration = Duration::from_secs(24 * 3600);
/// Largest group of hashes or ids in one request.
const BULK: usize = 400;

const LOADERS: &[&str] = &[
    "fabric",
    "forge",
    "neoforge",
    "quilt",
    "legacy-fabric",
    "ornithe",
    "babric",
    "bta-babric",
    "nilloader",
    "java-agent",
    "liteloader",
    "modloader",
    "rift",
    "paper",
    "purpur",
    "folia",
    "spigot",
    "bukkit",
    "bungeecord",
    "velocity",
    "waterfall",
    "sponge",
    "geyser",
    "iris",
    "optifine",
    "canvas",
    "vanilla",
    "datapack",
    "minecraft",
    "mrpack",
];

pub struct Modrinth;

fn project_type(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Mod => "mod",
        ContentKind::Modpack => "modpack",
        ContentKind::Resourcepack => "resourcepack",
        ContentKind::Shaderpack => "shader",
        ContentKind::Datapack => "datapack",
        ContentKind::Plugin => "plugin",
        // Modrinth has no maps.
        ContentKind::World => "world",
    }
}

fn kind_of(project_type: &str) -> Option<ContentKind> {
    Some(match project_type {
        "mod" => ContentKind::Mod,
        "modpack" => ContentKind::Modpack,
        "resourcepack" => ContentKind::Resourcepack,
        "shader" => ContentKind::Shaderpack,
        "datapack" => ContentKind::Datapack,
        "plugin" => ContentKind::Plugin,
        _ => return None,
    })
}

fn environment(v: &str) -> Option<Environment> {
    Some(match v {
        "client_and_server" => Environment::Both,
        // Called "required on both sides" by the older fields, but useless on a real server.
        "singleplayer_only" | "client_only" | "client_only_server_optional" => Environment::Client,
        "server_only" | "dedicated_server_only" | "server_only_client_optional" => Environment::Server,
        "client_or_server" | "client_or_server_prefers_both" => Environment::Either,
        _ => return None,
    })
}

fn environments(e: Environment) -> &'static [&'static str] {
    match e {
        Environment::Client => {
            &["client_only", "client_only_server_optional", "singleplayer_only", "client_or_server", "client_or_server_prefers_both"]
        }
        Environment::Server => {
            &["server_only", "dedicated_server_only", "server_only_client_optional", "client_or_server", "client_or_server_prefers_both"]
        }
        Environment::Either => &["client_or_server", "client_or_server_prefers_both"],
        Environment::Both => &["client_and_server"],
    }
}

fn url(path: &str, params: &[(&str, String)]) -> Result<String> {
    Ok(Url::parse_with_params(&format!("{API}{path}"), params)?.into())
}

/// One segment of a path, so that an odd id cannot reach another endpoint.
fn seg(s: &str) -> Result<&str> {
    let ok = !s.is_empty() && s.len() <= 80 && s.chars().all(|c| c.is_alphanumeric() || "-_.!@$()`+,'\"".contains(c)) && !s.contains("..");
    if ok { Ok(s) } else { Err(Error::invalid(format!("\"{s}\" is not a valid project or version id"))) }
}

fn or(field: &str, values: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    values.into_iter().map(|v| format!("{field}:{}", v.as_ref())).collect()
}

/// Outer list: all of them. Inner list: any of them.
fn facets(q: &SearchQuery, depends_on: Option<&str>) -> Vec<Vec<String>> {
    let mut f = vec![or("all_project_types", [project_type(q.kind)])];
    if !q.game_versions.is_empty() {
        f.push(or("versions", &q.game_versions));
    }
    if !q.loaders.is_empty() {
        f.push(or("categories", &q.loaders));
    }
    if !q.shader_loaders.is_empty() {
        f.push(or("categories", &q.shader_loaders));
    }
    f.extend(q.categories.iter().map(|c| or("categories", [c])));
    f.extend(q.exclude_categories.iter().map(|c| vec![format!("categories!={c}")]));
    if !q.licenses.is_empty() {
        f.push(or("license", &q.licenses));
    }
    if q.open_source {
        f.push(or("open_source", ["true"]));
    }
    if let Some(e) = q.environment {
        f.push(or("environment", environments(e)));
    }
    if let Some(a) = &q.author {
        f.push(or("author", [a]));
    }
    if q.min_downloads > 0 {
        f.push(vec![format!("downloads>={}", q.min_downloads)]);
    }
    if let Some(n) = q.max_downloads {
        f.push(vec![format!("downloads<={n}")]);
    }
    if let Some(t) = q.created_after {
        f.push(vec![format!("created_timestamp>={}", t / 1000)]);
    }
    if let Some(t) = q.updated_after {
        f.push(vec![format!("modified_timestamp>={}", t / 1000)]);
    }
    if let Some(d) = depends_on {
        // Works, but is missing from the public documentation.
        f.push(or("dependency_project_ids", [d]));
    }
    f
}

#[derive(Deserialize)]
struct RawHit {
    project_id: String,
    #[serde(default)]
    project_type: String,
    #[serde(default, deserialize_with = "nullable")]
    all_project_types: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default, deserialize_with = "nullable")]
    author: String,
    #[serde(default)]
    organization: Option<String>,
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    versions: Vec<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    follows: u64,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    date_created: String,
    #[serde(default, deserialize_with = "nullable")]
    date_modified: String,
    #[serde(default)]
    latest_version: Option<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    environment: Vec<String>,
    #[serde(default)]
    featured_gallery: Option<String>,
    #[serde(default)]
    color: Option<u32>,
}

fn split_loaders(categories: Vec<String>) -> (Vec<String>, Vec<String>) {
    categories.into_iter().partition(|c| LOADERS.contains(&c.as_str()))
}

fn page_url(project_type: &str, slug: &str) -> Option<String> {
    let t = if project_type.is_empty() { "project" } else { project_type };
    Some(format!("https://modrinth.com/{t}/{slug}"))
}

fn hit(h: RawHit, asked: ContentKind) -> SearchHit {
    let (loaders, categories) = split_loaders(h.categories);
    let mut kinds: Vec<ContentKind> = h.all_project_types.iter().filter_map(|t| kind_of(t)).collect();
    if kinds.is_empty() {
        kinds.extend(kind_of(&h.project_type));
    }
    let slug = if h.slug.is_empty() { h.project_id.clone() } else { h.slug };
    let impact = curated::impact_of(&slug, &categories);
    SearchHit {
        provider: ID.into(),
        performance: impact.0,
        performance_max: impact.1,
        url: page_url(&h.project_type, &slug),
        source_url: None,
        kind: if kinds.contains(&asked) { asked } else { kinds.first().copied().unwrap_or(asked) },
        kinds,
        project_id: h.project_id,
        slug,
        title: h.title,
        description: h.description,
        author: h.organization.unwrap_or(h.author),
        icon_url: h.icon_url.filter(|u| !u.is_empty()),
        banner_url: h.featured_gallery,
        color: h.color.map(|c| format!("#{:06x}", c & 0xff_ffff)),
        categories,
        loaders,
        game_versions: h.versions,
        downloads: h.downloads,
        follows: h.follows,
        created_at: parse_date(&h.date_created),
        updated_at: parse_date(&h.date_modified),
        open_source: h.license.as_deref().and_then(curated::is_open_source),
        license: h.license,
        environment: h.environment.iter().find_map(|e| environment(e)),
        downloadable: true,
        latest_version: h.latest_version,
        size: None,
        required_dependencies: None,
        also_on: vec![],
        installed: None,
    }
}

#[derive(Deserialize)]
struct RawProject {
    id: String,
    #[serde(default)]
    organization: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default)]
    project_type: String,
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default, deserialize_with = "nullable")]
    body: String,
    #[serde(default, deserialize_with = "nullable")]
    published: String,
    #[serde(default, deserialize_with = "nullable")]
    updated: String,
    #[serde(default, deserialize_with = "nullable")]
    license: RawLicense,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    followers: u64,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    additional_categories: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    loaders: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    versions: Vec<String>,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    color: Option<u32>,
    #[serde(default, deserialize_with = "nullable")]
    environment: Vec<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    discord_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    donation_urls: Vec<RawDonation>,
    #[serde(default, deserialize_with = "nullable")]
    gallery: Vec<RawImage>,
}

#[derive(Deserialize, Default)]
struct RawLicense {
    #[serde(default, deserialize_with = "nullable")]
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
struct RawDonation {
    #[serde(default, deserialize_with = "nullable")]
    platform: String,
    url: String,
}

#[derive(Deserialize)]
struct RawImage {
    url: String,
    #[serde(default)]
    raw_url: Option<String>,
    #[serde(default)]
    featured: bool,
    #[serde(default, deserialize_with = "nullable")]
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default)]
    ordering: i64,
}

fn card(p: &RawProject) -> SearchHit {
    // Loaders tell what else a project ships as: its own type is only the main one.
    let main = kind_of(&p.project_type).unwrap_or(ContentKind::Mod);
    let mut kinds = vec![main];
    if main == ContentKind::Mod {
        let has = |l: &[&str]| p.loaders.iter().any(|x| l.contains(&x.as_str()));
        if has(&["datapack"]) {
            kinds.push(ContentKind::Datapack);
        }
        if has(&["paper", "spigot", "bukkit", "purpur", "folia", "velocity", "bungeecord", "waterfall", "sponge"]) {
            kinds.push(ContentKind::Plugin);
        }
        if !has(&["fabric", "forge", "neoforge", "quilt", "legacy-fabric", "ornithe", "babric", "liteloader", "modloader", "rift"])
            && kinds.len() > 1
        {
            kinds.remove(0);
        }
    }
    let mut categories = p.categories.clone();
    categories.extend(p.additional_categories.iter().cloned());
    let slug = if p.slug.is_empty() { p.id.clone() } else { p.slug.clone() };
    let impact = curated::impact_of(&slug, &categories);
    SearchHit {
        provider: ID.into(),
        project_id: p.id.clone(),
        performance: impact.0,
        performance_max: impact.1,
        url: page_url(&p.project_type, &slug),
        source_url: p.source_url.clone().filter(|u| !u.is_empty()),
        slug,
        kind: kinds[0],
        kinds,
        title: p.title.clone(),
        description: p.description.clone(),
        author: String::new(),
        icon_url: p.icon_url.clone().filter(|u| !u.is_empty()),
        banner_url: p.gallery.iter().find(|g| g.featured).map(|g| g.url.clone()),
        color: p.color.map(|c| format!("#{:06x}", c & 0xff_ffff)),
        categories,
        loaders: p.loaders.clone(),
        game_versions: p.game_versions.clone(),
        downloads: p.downloads,
        follows: p.followers,
        created_at: parse_date(&p.published),
        updated_at: parse_date(&p.updated),
        license: Some(p.license.id.clone()).filter(|s| !s.is_empty()),
        open_source: curated::is_open_source(&p.license.id),
        environment: p.environment.iter().find_map(|e| environment(e)),
        downloadable: true,
        latest_version: p.versions.last().cloned(),
        size: None,
        required_dependencies: None,
        also_on: vec![],
        installed: None,
    }
}

#[derive(Deserialize)]
struct RawVersion {
    id: String,
    project_id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    version_number: String,
    #[serde(default, deserialize_with = "nullable")]
    version_type: String,
    #[serde(default, deserialize_with = "nullable")]
    date_published: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default, deserialize_with = "nullable")]
    game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    loaders: Vec<String>,
    #[serde(default)]
    environment: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    files: Vec<RawFile>,
    #[serde(default, deserialize_with = "nullable")]
    dependencies: Vec<RawDependency>,
    #[serde(default)]
    changelog: Option<String>,
}

#[derive(Deserialize)]
struct RawFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: HashMap<String, String>,
}

#[derive(Deserialize)]
struct RawDependency {
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

impl From<RawVersion> for Version {
    fn from(v: RawVersion) -> Self {
        Version {
            provider: ID.into(),
            url: Some(format!("https://modrinth.com/project/{}/version/{}", v.project_id, v.id)),
            project_id: v.project_id,
            name: if v.name.is_empty() { v.version_number.clone() } else { v.name },
            id: v.id,
            number: v.version_number,
            channel: match v.version_type.as_str() {
                "beta" => Channel::Beta,
                "alpha" => Channel::Alpha,
                _ => Channel::Release,
            },
            published_at: parse_date(&v.date_published),
            downloads: v.downloads,
            game_versions: v.game_versions,
            loaders: v.loaders,
            environment: v.environment.as_deref().and_then(environment),
            files: v
                .files
                .into_iter()
                .map(|mut f| VersionFile {
                    name: f.filename,
                    url: Some(f.url),
                    size: f.size,
                    primary: f.primary,
                    sha1: f.hashes.remove("sha1"),
                    sha256: None,
                    sha512: f.hashes.remove("sha512"),
                    fingerprint: None,
                })
                .collect(),
            dependencies: v
                .dependencies
                .into_iter()
                .filter_map(|d| {
                    Some(Dependency {
                        kind: match d.dependency_type.as_str() {
                            "required" => DepKind::Required,
                            "optional" => DepKind::Optional,
                            "incompatible" => DepKind::Incompatible,
                            "embedded" => DepKind::Embedded,
                            _ => return None,
                        },
                        project_id: d.project_id,
                        version_id: d.version_id,
                        name: d.file_name,
                        url: None,
                    })
                })
                .collect(),
            changelog: v.changelog,
        }
    }
}

// ---------------------------------------------------------------- lookups for other crates

/// Accepts an id or a slug.
pub async fn project(ctx: &Ctx, id: &str) -> Result<Project> {
    let p: RawProject = ctx.net.get_json_cached(&url(&format!("/project/{}", seg(id)?), &[])?, PROJECT_TTL).await?;
    // The page is complete without the team, so do not fail for it.
    let members: Vec<Value> =
        ctx.net.get_json_cached(&url(&format!("/project/{}/members", seg(id)?), &[])?, PROJECT_TTL).await.unwrap_or_default();
    let team: Vec<Member> = members
        .iter()
        .filter(|m| m["accepted"] != false)
        .filter_map(|m| {
            let name = m["user"]["username"].as_str()?;
            Some(Member {
                name: name.into(),
                role: m["role"].as_str().unwrap_or_default().into(),
                avatar_url: m["user"]["avatar_url"].as_str().map(str::to_string),
                url: Some(format!("https://modrinth.com/user/{name}")),
            })
        })
        .collect();
    let mut hit = card(&p);
    hit.author = match &p.organization {
        Some(o) => {
            ctx.net.get_json_cached::<Value>(&format!("https://api.modrinth.com/v3/organization/{}", seg(o)?), PROJECT_TTL).await.ok()
        }
        None => None,
    }
    .and_then(|o| o["name"].as_str().map(str::to_string))
    .or_else(|| {
        members
            .iter()
            .find(|m| m["is_owner"] == true || m["role"] == "Owner")
            .and_then(|m| m["user"]["username"].as_str().map(str::to_string))
    })
    .or_else(|| team.first().map(|m| m.name.clone()))
    .unwrap_or_default();
    let mut links = Vec::new();
    for (kind, label, link) in [
        ("source", "Source code", p.source_url),
        ("issues", "Issues", p.issues_url),
        ("wiki", "Wiki", p.wiki_url),
        ("discord", "Discord", p.discord_url),
    ] {
        if let Some(url) = link.filter(|u| !u.is_empty()) {
            links.push(Link { kind: kind.into(), label: label.into(), url });
        }
    }
    links.extend(p.donation_urls.into_iter().map(|d| Link { kind: "donate".into(), label: d.platform, url: d.url }));
    let mut gallery = p.gallery;
    gallery.sort_by_key(|g| (!g.featured, g.ordering));
    Ok(Project {
        hit,
        body: p.body,
        body_format: BodyFormat::Markdown,
        gallery: gallery
            .into_iter()
            .map(|g| GalleryImage {
                full_url: g.raw_url.unwrap_or_else(|| g.url.clone()),
                url: g.url,
                title: g.title,
                description: g.description,
                featured: g.featured,
            })
            .collect(),
        links,
        license_name: Some(p.license.name).filter(|s| !s.is_empty()),
        license_url: p.license.url.filter(|s| !s.is_empty()),
        team,
    })
}

/// Cards for several projects at once.
pub async fn projects(ctx: &Ctx, ids: &[String]) -> Result<Vec<SearchHit>> {
    let mut out = Vec::new();
    for part in ids.chunks(100) {
        let list: Vec<RawProject> =
            ctx.net.get_json_cached(&url("/projects", &[("ids", serde_json::to_string(part)?)])?, PROJECT_TTL).await?;
        out.extend(list.iter().map(card));
    }
    Ok(out)
}

pub async fn version(ctx: &Ctx, id: &str) -> Result<Version> {
    let v: RawVersion = ctx.net.get_json_cached(&url(&format!("/version/{}", seg(id)?), &[])?, PROJECT_TTL).await?;
    Ok(v.into())
}

/// Unknown ids are left out. The order is not the one asked for.
pub async fn versions(ctx: &Ctx, ids: &[String]) -> Result<Vec<Version>> {
    let mut out = Vec::new();
    for part in ids.chunks(100) {
        let params = [("ids", serde_json::to_string(part)?), ("include_changelog", "false".to_string())];
        let list: Vec<RawVersion> = ctx.net.get_json_cached(&url("/versions", &params)?, PROJECT_TTL).await?;
        out.extend(list.into_iter().map(Version::from));
    }
    Ok(out)
}

pub async fn project_versions(ctx: &Ctx, project: &str, q: &VersionQuery) -> Result<Vec<Version>> {
    let mut params = vec![("include_changelog", "false".to_string())];
    if !q.loaders.is_empty() {
        params.push(("loaders", serde_json::to_string(&q.loaders)?));
    }
    if !q.game_versions.is_empty() {
        params.push(("game_versions", serde_json::to_string(&q.game_versions)?));
    }
    let list: Vec<RawVersion> = ctx.net.get_json_cached(&url(&format!("/project/{}/version", seg(project)?), &params)?, SEARCH_TTL).await?;
    let mut out: Vec<Version> = list.into_iter().map(Version::from).collect();
    out.sort_by_key(|v| std::cmp::Reverse(v.published_at));
    Ok(out)
}

/// These answers always carry changelogs, which can be longer than everything else together.
fn brief((hash, v): (String, RawVersion)) -> (String, Version) {
    (hash.to_ascii_lowercase(), Version { changelog: None, ..v.into() })
}

/// Answers about hashes, also "unknown". A plan asks, and the install right after it asks again.
#[derive(Default)]
struct Known(Mutex<HashMap<String, (Instant, Option<Version>)>>);
const MAX_KNOWN: usize = 2000;

/// Which versions these files are, by SHA-1. Unknown hashes are left out.
pub async fn by_sha1(ctx: &Ctx, hashes: &[String]) -> Result<HashMap<String, Version>> {
    let mut out = HashMap::new();
    let known = ctx.ext::<Known>();
    let ask: Vec<String> = {
        let known = known.0.lock();
        let mut ask: Vec<String> = Vec::new();
        for h in hashes.iter().map(|h| h.to_ascii_lowercase()) {
            match known.get(&h).filter(|(at, _)| at.elapsed() < SEARCH_TTL) {
                Some((_, v)) => out.extend(v.clone().map(|v| (h, v))),
                None => ask.push(h),
            }
        }
        ask
    };
    for part in ask.chunks(BULK) {
        let found: HashMap<String, RawVersion> =
            ctx.net.post_json(&format!("{API}/version_files"), &json!({ "hashes": part, "algorithm": "sha1" })).await?;
        let found: HashMap<String, Version> = found.into_iter().map(brief).collect();
        let mut known = known.0.lock();
        if known.len() + part.len() > MAX_KNOWN {
            known.clear();
        }
        known.extend(part.iter().map(|h| (h.clone(), (Instant::now(), found.get(h).cloned()))));
        out.extend(found);
    }
    Ok(out)
}

/// The newest matching version for each file, by SHA-1.
pub async fn newest_by_sha1(ctx: &Ctx, hashes: &[String], q: &VersionQuery, channels: &[&str]) -> Result<HashMap<String, Version>> {
    let mut out = HashMap::new();
    for part in hashes.chunks(BULK) {
        let mut body = json!({ "hashes": part, "algorithm": "sha1", "loaders": q.loaders, "game_versions": q.game_versions });
        if !channels.is_empty() {
            body["version_types"] = json!(channels);
        }
        let found: HashMap<String, RawVersion> = ctx.net.post_json(&format!("{API}/version_files/update"), &body).await?;
        out.extend(found.into_iter().map(brief));
    }
    Ok(out)
}

/// The main file of a version. The destination is only a file name: set `dest` before fetching.
pub fn download(v: &Version) -> Download {
    download_of(v).unwrap_or_else(|_| Download::new("", fsx::sanitize_filename(&v.name)))
}

impl Source for Modrinth {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self, _: &Ctx) -> SourceInfo {
        use ContentKind::*;
        SourceInfo {
            id: ID.into(),
            name: "Modrinth".into(),
            website: "https://modrinth.com".into(),
            status: SourceStatus::Ready,
            kinds: vec![Mod, Modpack, Resourcepack, Shaderpack, Datapack, Plugin],
            search_url: "https://modrinth.com/discover/mods?q={query}".into(),
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        vec!["cdn.modrinth.com".into()]
    }

    fn image_hosts(&self) -> Vec<String> {
        // Accounts made with GitHub keep their picture there.
        ["cdn.modrinth.com", "cdn-raw.modrinth.com"]
            .into_iter()
            .map(String::from)
            .chain((0..4).map(|i| format!("avatars{i}.githubusercontent.com")))
            .chain(["avatars.githubusercontent.com".into()])
            .collect()
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            // The filter needs an id; people type names.
            let depends_on = match &q.depends_on {
                Some(d) => Some(match project(ctx, d).await {
                    Ok(p) => p.hit.project_id,
                    Err(e) if e.code == ErrorCode::NotFound => {
                        let note = text!("content.search.noSuchDependency", "Modrinth has no project called {name}.", name = d);
                        return Ok(SearchPage { applied: q.active(), note: Some(note), ..Default::default() });
                    }
                    Err(e) => return Err(e),
                }),
                None => None,
            };
            let index = match q.sort {
                SortBy::Relevance => "relevance",
                SortBy::Downloads => "downloads",
                SortBy::Follows => "follows",
                SortBy::Newest => "newest",
                SortBy::Updated => "updated",
            };
            let params = [
                ("query", q.text.chars().take(256).collect::<String>()),
                ("facets", serde_json::to_string(&facets(q, depends_on.as_deref()))?),
                ("index", index.into()),
                ("offset", q.offset.to_string()),
                ("limit", q.limit.clamp(1, 100).to_string()),
            ];
            #[derive(Deserialize)]
            struct Page {
                hits: Vec<RawHit>,
                total_hits: u64,
            }
            let page: Page = ctx.net.get_json_cached(&url("/search", &params)?, SEARCH_TTL).await?;
            let mut applied = q.active();
            applied.retain(|f| !matches!(f, Filter::MaxSize | Filter::NoDependencies | Filter::Performance | Filter::Language));
            Ok(SearchPage { hits: page.hits.into_iter().map(|h| hit(h, q.kind)).collect(), total: page.total_hits, applied, note: None })
        })
    }

    fn enrich<'a>(&'a self, ctx: &'a Ctx, mut hits: Vec<SearchHit>) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(async move {
            let ids: Vec<String> = hits.iter().filter_map(|h| h.latest_version.clone()).collect();
            let found: HashMap<String, Version> = versions(ctx, &ids).await?.into_iter().map(|v| (v.id.clone(), v)).collect();
            for h in &mut hits {
                if let Some(v) = h.latest_version.as_ref().and_then(|id| found.get(id)) {
                    h.size = v.primary().map(|f| f.size);
                    h.required_dependencies = Some(v.requires().filter_map(|d| d.project_id.clone().or(d.name.clone())).collect());
                }
            }
            Ok(hits)
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(project(ctx, id))
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(projects(ctx, ids))
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(project_versions(ctx, project, q))
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move { versions(ctx, &ids.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>()).await })
    }

    fn changelog<'a>(&'a self, ctx: &'a Ctx, _: &'a str, v: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move { Ok(version(ctx, v).await?.changelog.unwrap_or_default()) })
    }

    fn categories<'a>(&'a self, ctx: &'a Ctx, kind: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async move {
            #[derive(Deserialize)]
            struct Tag {
                #[serde(default)]
                icon: Option<String>,
                name: String,
                project_type: String,
                header: String,
            }
            let tags: Vec<Tag> = ctx.net.get_json_cached(&url("/tag/category", &[])?, TAG_TTL).await?;
            // Plugins and data packs share the categories of mods.
            let wanted = match kind {
                ContentKind::Plugin | ContentKind::Datapack => "mod",
                k => project_type(k),
            };
            Ok(tags
                .into_iter()
                .filter(|t| t.project_type == wanted)
                .map(|t| Category { provider: ID.into(), id: t.name.clone(), name: title(&t.name), group: t.header, icon: t.icon })
                .collect())
        })
    }

    fn identify<'a>(&'a self, ctx: &'a Ctx, files: &'a [LocalFile]) -> BoxFuture<'a, Result<HashMap<String, Version>>> {
        Box::pin(async move { by_sha1(ctx, &files.iter().map(|f| f.sha1.clone()).collect::<Vec<_>>()).await })
    }

    fn updates<'a>(&'a self, ctx: &'a Ctx, items: &'a [UpdateQuery]) -> BoxFuture<'a, Result<Vec<Option<Version>>>> {
        Box::pin(async move {
            let hashes: Vec<String> = items.iter().filter(|i| !i.sha1.is_empty()).map(|i| i.sha1.clone()).collect();
            if hashes.is_empty() {
                return Ok(vec![None; items.len()]);
            }
            let current = by_sha1(ctx, &hashes).await?;
            // One request per combination of loader and game version: normally one or two.
            type Group<'x> = (&'x [String], &'x [String], Channel);
            let mut groups: HashMap<Group, Vec<usize>> = HashMap::new();
            for (n, i) in items.iter().enumerate() {
                if let Some(c) = current.get(&i.sha1) {
                    groups.entry((&i.filter.loaders, &i.filter.game_versions, c.channel)).or_default().push(n);
                }
            }
            let mut out = vec![None; items.len()];
            for ((loaders, games, channel), members) in groups {
                let q = VersionQuery { loaders: loaders.to_vec(), game_versions: games.to_vec() };
                // Someone on a beta wants newer betas; someone on a release does not.
                let channels: &[&str] = match channel {
                    Channel::Release => &["release"],
                    Channel::Beta => &["release", "beta"],
                    Channel::Alpha => &[],
                };
                let hashes: Vec<String> = members.iter().map(|n| items[*n].sha1.clone()).collect();
                let found = newest_by_sha1(ctx, &hashes, &q, channels).await?;
                for n in members {
                    let (sha1, now) = (&items[n].sha1, &current[&items[n].sha1]);
                    out[n] = found.get(sha1).filter(|v| v.id != now.id && v.published_at > now.published_at).cloned();
                }
            }
            Ok(out)
        })
    }
}

/// `game-mechanics` to `Game mechanics`.
pub fn title(id: &str) -> String {
    let s = id.replace(['-', '_'], " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_facets() {
        let q = SearchQuery {
            game_versions: vec!["1.21.1".into(), "1.21".into()],
            loaders: vec!["quilt".into(), "fabric".into()],
            categories: vec!["magic".into(), "mobs".into()],
            exclude_categories: vec!["library".into()],
            open_source: true,
            min_downloads: 100,
            updated_after: Some(1_700_000_000_000),
            environment: Some(Environment::Both),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&facets(&q, Some("P7dR8mSH"))).unwrap(),
            r#"[["all_project_types:mod"],["versions:1.21.1","versions:1.21"],["categories:quilt","categories:fabric"],["categories:magic"],["categories:mobs"],["categories!=library"],["open_source:true"],["environment:client_and_server"],["downloads>=100"],["modified_timestamp>=1700000000"],["dependency_project_ids:P7dR8mSH"]]"#
        );
        assert!(seg("../user").is_err() && seg("a/b").is_err() && seg("fabric-api").is_ok());
        assert_eq!(title("game-mechanics"), "Game mechanics");
    }

    #[test]
    fn reads_versions_and_hits() {
        let v: RawVersion = serde_json::from_value(json!({
            "id":"P6SEPTir","project_id":"AANobbMI","name":"Sodium","version_number":"0.8","game_versions":["1.21.1"],"loaders":["fabric"],
            "environment":"client_only","version_type":"beta","date_published":"2026-12-08T16:07:21Z","changelog":null,
            "files":[{"primary":false,"size":1,"filename":"src.jar","url":"https://cdn.modrinth.com/s","hashes":{}},
                     {"primary":true,"size":5,"filename":"s.jar","url":"https://cdn.modrinth.com/a%2Bb.jar","hashes":{"sha1":"ab","sha512":"cd"}}],
            "dependencies":[{"project_id":"x","dependency_type":"required"},{"project_id":"y","dependency_type":"new_thing"}]
        })).unwrap();
        let v = Version::from(v);
        assert_eq!(v.primary().unwrap().name, "s.jar");
        assert_eq!((v.channel, v.environment, v.dependencies.len()), (Channel::Beta, Some(Environment::Client), 1));
        assert_eq!(download(&v).urls, ["https://cdn.modrinth.com/a%2Bb.jar"]);

        let h: RawHit =
            serde_json::from_value(json!({"project_id":"a","project_type":"mod","all_project_types":["mod","datapack"],"title":"T",
            "slug":null,"categories":["fabric","optimization"],"environment":["unknown_new_value"],"color":255,"license":"MIT"}))
            .unwrap();
        let h = hit(h, ContentKind::Datapack);
        assert_eq!((h.kind, h.loaders.len(), h.slug.as_str()), (ContentKind::Datapack, 1, "a"));
        assert_eq!((h.color.as_deref(), h.performance, h.open_source), (Some("#0000ff"), Some(PerformanceImpact::Improves), Some(true)));
    }
}
