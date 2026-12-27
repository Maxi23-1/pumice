//! SpigotMC, through Spiget, which offers its catalogue and copies of its free files without a key.
//!
//! Paid plugins are only linked. Neither site publishes checksums, so a file is read before it is used.
//! Many authors keep their files on GitHub, Modrinth or Hangar; those are fetched from there, with the
//! checksums of those sites. Only the newest version of a file hosted here can be downloaded.

use crate::model::*;
use crate::modrinth;
use crate::source::*;
use base64::Engine;
use futures_util::future::{BoxFuture, join_all};
use pumice_base::content::ContentKind;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use pumice_base::reqwest::Method;
use std::collections::HashMap;
use std::time::Duration;
use url::Url;

pub const ID: &str = "spigot";
const API: &str = "https://api.spiget.org/v2";
const SITE: &str = "https://www.spigotmc.org";
const FILES: &str = "https://cdn.spiget.org/file/spiget-resources";
const TTL: Duration = Duration::from_secs(10 * 60);
const RELEASE_TTL: Duration = Duration::from_secs(3600);
/// Names of authors hardly ever change, and every card needs one.
const NAME_TTL: Duration = Duration::from_secs(30 * 24 * 3600);
/// Cards are shown without names rather than late.
const NAMES_WITHIN: Duration = Duration::from_millis(900);
/// Without this the answers carry every icon as text.
const CARD: &str = "id,name,tag,author,external,file,premium,icon.url,downloads,testedVersions,likes,category,version,releaseDate,updateDate,sourceCodeLink,links";

pub struct Spigot;

/// Sections people search in. The others repeat these names for proxies, or are too small.
const CATEGORIES: &[(u32, &str)] = &[
    (14, "Chat"),
    (23, "Economy"),
    (17, "Fun"),
    (24, "Game mode"),
    (26, "Libraries and APIs"),
    (22, "Mechanics"),
    (16, "Miscellaneous"),
    (15, "Tools and utilities"),
    (21, "Universal"),
    (18, "World management"),
];
/// Plugins for proxies only.
const PROXY: &[u32] = &[3, 10, 11, 12, 13];
/// For a proxy, for a server, or for both together.
const BOTH: &[u32] = &[2, 5, 6, 7, 8, 9, 21];

const SERVER_LOADERS: [&str; 4] = ["spigot", "paper", "purpur", "bukkit"];
const PROXY_LOADERS: [&str; 2] = ["bungeecord", "waterfall"];

#[derive(Deserialize, Default)]
struct Ref {
    #[serde(default)]
    id: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Raw {
    id: u64,
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    tag: String,
    #[serde(default, deserialize_with = "nullable")]
    author: Ref,
    #[serde(default)]
    external: bool,
    #[serde(default)]
    premium: bool,
    #[serde(default, deserialize_with = "nullable")]
    file: RawFile,
    #[serde(default, deserialize_with = "nullable")]
    icon: RawIcon,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default, deserialize_with = "nullable")]
    tested_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    category: Ref,
    #[serde(default, deserialize_with = "nullable")]
    version: Ref,
    /// Seconds.
    #[serde(default)]
    release_date: i64,
    #[serde(default)]
    update_date: i64,
    #[serde(default)]
    source_code_link: Option<String>,
    #[serde(default)]
    donation_link: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    /// Names in base64, except for the discussion.
    #[serde(default, deserialize_with = "nullable")]
    links: HashMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    #[serde(default, rename = "type", deserialize_with = "nullable")]
    kind: String,
    #[serde(default)]
    size: f64,
    #[serde(default, deserialize_with = "nullable")]
    size_unit: String,
    #[serde(default)]
    external_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct RawIcon {
    #[serde(default, deserialize_with = "nullable")]
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVersion {
    id: u64,
    name: String,
    /// Seconds.
    #[serde(default)]
    release_date: i64,
    #[serde(default)]
    downloads: u64,
    #[serde(default, deserialize_with = "nullable")]
    resource: u64,
}

impl RawFile {
    /// Rounded by the site, so good for showing and nothing else.
    fn bytes(&self) -> u64 {
        let unit = match self.size_unit.as_str() {
            "KB" => 1024.0,
            "MB" => 1024.0 * 1024.0,
            "GB" => 1024.0 * 1024.0 * 1024.0,
            _ => 1.0,
        };
        (self.size * unit) as u64
    }
}

impl Raw {
    fn page(&self) -> String {
        format!("{SITE}/resources/{}/", self.id)
    }

    /// The name in the address, made the way the site does it.
    fn slug(&self) -> String {
        let mut s = String::new();
        for c in self.name.chars() {
            if c.is_alphanumeric() {
                s.extend(c.to_lowercase());
            } else if !s.ends_with('-') && !s.is_empty() {
                s.push('-');
            }
        }
        s.trim_end_matches('-').to_string()
    }

    fn loaders(&self) -> Vec<String> {
        let c = self.category.id as u32;
        let mut l: Vec<&str> = vec![];
        if !PROXY.contains(&c) {
            l.extend(SERVER_LOADERS);
        }
        if PROXY.contains(&c) || BOTH.contains(&c) {
            l.extend(PROXY_LOADERS);
        }
        l.into_iter().map(String::from).collect()
    }

    fn source(&self) -> Option<String> {
        self.source_code_link.clone().filter(|u| u.starts_with("https://") || u.starts_with("http://"))
    }

    fn hit(&self, author: String) -> SearchHit {
        let category = CATEGORIES.iter().find(|(id, _)| *id == self.category.id as u32);
        SearchHit {
            provider: ID.into(),
            project_id: self.id.to_string(),
            slug: self.slug(),
            kind: ContentKind::Plugin,
            kinds: vec![ContentKind::Plugin],
            title: self.name.clone(),
            description: self.tag.clone(),
            author,
            icon_url: (!self.icon.url.is_empty()).then(|| format!("{SITE}/{}", self.icon.url.trim_start_matches('/'))),
            banner_url: None,
            color: None,
            categories: category.map(|(_, name)| name.to_string()).into_iter().collect(),
            loaders: self.loaders(),
            game_versions: self.tested_versions.clone(),
            downloads: self.downloads,
            follows: self.likes,
            created_at: self.release_date * 1000,
            updated_at: self.update_date * 1000,
            license: None,
            open_source: self.source().and_then(|u| crate::twins::repository(&u)).map(|_| true),
            environment: Some(Environment::Server),
            performance: None,
            performance_max: None,
            url: Some(self.page()),
            source_url: self.source(),
            downloadable: !self.premium && (!self.external || self.file.external_url.as_deref().and_then(elsewhere).is_some()),
            latest_version: Some(self.version.id).filter(|v| *v > 0).map(|v| v.to_string()),
            size: Some(self.file.bytes()).filter(|s| *s > 0),
            required_dependencies: None,
            also_on: vec![],
            installed: None,
        }
    }
}

/// The site only knows versions like `1.21`, tested by the author. A plugin that ran there runs on
/// `1.21.4` too. Versions named by year are told apart by their second number.
fn tested_on(tested: &[String], game: &str) -> bool {
    tested.iter().any(|t| game == t || game.strip_prefix(t.as_str()).is_some_and(|r| r.starts_with('.')))
}

fn url(path: &str, params: &[(&str, String)]) -> Result<String> {
    Ok(Url::parse_with_params(&format!("{API}{path}"), params)?.into())
}

fn number(id: &str) -> Result<u64> {
    id.parse().map_err(|_| Error::invalid(format!("\"{id}\" is not a SpigotMC id")))
}

fn text(base64: &str) -> String {
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64).unwrap_or_default();
    let html = String::from_utf8_lossy(&bytes);
    // Addresses without a protocol or a host mean the site itself.
    let html = html.replace("src=\"//", "src=\"https://").replace("href=\"//", "href=\"https://");
    ["src", "href"].iter().fold(html, |h, a| {
        ["resources/", "attachments/", "threads/", "members/", "data/", "styles/"]
            .iter()
            .fold(h, |h, p| h.replace(&format!("{a}=\"{p}"), &format!("{a}=\"{SITE}/{p}")))
    })
}

/// A page of a list, with how many pages there are. The number is only in a header.
async fn page(ctx: &Ctx, url: &str) -> Result<(Vec<Raw>, u64)> {
    #[derive(Serialize, Deserialize)]
    struct Kept {
        pages: u64,
        list: Value,
    }
    let key = format!("pages {url}");
    let kept: Kept = match ctx.db.cache_get(&key)? {
        Some((text, _, true)) => serde_json::from_str(&text)?,
        old => {
            let ask = async {
                let r = ctx.net.send_attempts(ctx.net.request(Method::GET, url).timeout(Duration::from_secs(12)), 2).await?;
                let pages = r.headers().get("x-page-count").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(1);
                Ok::<_, Error>(Kept { pages, list: serde_json::from_slice(&r.bytes().await?).ctx("Unexpected answer from Spiget")? })
            };
            match (ask.await, old) {
                (Ok(k), _) => {
                    ctx.db.cache_put(&key, &serde_json::to_string(&k)?, None, TTL.as_millis() as i64)?;
                    k
                }
                // Nothing found is a 404 here.
                (Err(e), _) if e.code == ErrorCode::NotFound => Kept { pages: 0, list: json!([]) },
                (Err(e), Some((text, ..))) if e.code == ErrorCode::Network => serde_json::from_str(&text)?,
                (Err(e), _) => return Err(e),
            }
        }
    };
    Ok((serde_json::from_value(kept.list).ctx("Unexpected answer from Spiget")?, kept.pages))
}

async fn resource(ctx: &Ctx, id: &str) -> Result<Raw> {
    // A card leaves out the description, which can be long.
    ctx.net.get_json_cached(&url(&format!("/resources/{}", number(id)?), &[("fields", CARD.into())])?, TTL).await
}

async fn author(ctx: &Ctx, id: u64) -> Option<String> {
    #[derive(Deserialize)]
    struct Author {
        name: String,
    }
    let url = url(&format!("/authors/{id}"), &[("fields", "id,name".into())]).ok()?;
    ctx.net.get_json_cached::<Author>(&url, NAME_TTL).await.ok().map(|a| a.name)
}

/// The site names authors by number only.
async fn cards_of(ctx: &Ctx, list: Vec<Raw>) -> Vec<SearchHit> {
    let one = |r: Raw| async move {
        let name = tokio::time::timeout(NAMES_WITHIN, author(ctx, r.author.id)).await.ok().flatten();
        r.hit(name.unwrap_or_default())
    };
    join_all(list.into_iter().map(one)).await
}

// ---------------------------------------------------------------- files that live elsewhere

#[derive(Debug, PartialEq)]
enum Elsewhere {
    /// Owner, name, and a tag when the link names one.
    Github(String, String, Option<String>),
    /// A file inside a release, by its address.
    GithubFile(String),
    Modrinth(String),
    Hangar(String),
}

fn elsewhere(link: &str) -> Option<Elsewhere> {
    let u = Url::parse(link).ok()?;
    let parts: Vec<&str> = u.path_segments()?.filter(|p| !p.is_empty()).collect();
    match (u.host_str()?.trim_start_matches("www."), &parts[..]) {
        ("github.com", [_, _, "releases", "download", _, file]) if file.to_ascii_lowercase().ends_with(".jar") => {
            Some(Elsewhere::GithubFile(format!("https://github.com{}", u.path())))
        }
        ("github.com", [owner, name, "releases", "tag", tag, ..]) => {
            Some(Elsewhere::Github(owner.to_string(), name.to_string(), Some(tag.to_string())))
        }
        ("github.com", [owner, name] | [owner, name, "releases"] | [owner, name, "releases", "latest"]) => {
            Some(Elsewhere::Github(owner.to_string(), name.to_string(), None))
        }
        ("modrinth.com", ["plugin" | "mod" | "project", slug, ..]) => Some(Elsewhere::Modrinth(slug.to_string())),
        ("hangar.papermc.io", [_, slug, ..]) => Some(Elsewhere::Hangar(slug.to_string())),
        _ => None,
    }
}

/// The file behind a link to another site. None when it cannot be told which one it is.
async fn fetchable(ctx: &Ctx, link: &str, q: &VersionQuery) -> Result<Option<VersionFile>> {
    let pick = |list: Vec<Version>| best(list).and_then(|v| v.primary().cloned()).filter(|f| f.url.is_some());
    Ok(match elsewhere(link) {
        Some(Elsewhere::Modrinth(slug)) => {
            let q = VersionQuery { loaders: SERVER_LOADERS.map(String::from).to_vec(), game_versions: q.game_versions.clone() };
            pick(modrinth::project_versions(ctx, &slug, &q).await?)
        }
        Some(Elsewhere::Hangar(slug)) => pick(crate::hangar::Hangar.versions(ctx, &slug, q).await?),
        Some(Elsewhere::GithubFile(url)) => {
            let name = url.rsplit('/').next().unwrap_or("plugin.jar").to_string();
            Some(VersionFile { name, url: Some(url), primary: true, ..Default::default() })
        }
        Some(Elsewhere::Github(owner, name, tag)) => release(ctx, &owner, &name, tag.as_deref()).await?,
        None => None,
    })
}

async fn release(ctx: &Ctx, owner: &str, name: &str, tag: Option<&str>) -> Result<Option<VersionFile>> {
    #[derive(Deserialize)]
    struct Release {
        #[serde(default)]
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        size: u64,
        #[serde(default)]
        digest: Option<String>,
        browser_download_url: String,
    }
    let mut u = Url::parse("https://api.github.com/repos/")?;
    if let Ok(mut p) = u.path_segments_mut() {
        p.pop_if_empty().extend([owner, name, "releases"]);
        match tag {
            Some(t) => p.extend(["tags", t]),
            None => p.push("latest"),
        };
    }
    let r: Release = ctx.net.get_json_cached(u.as_str(), RELEASE_TTL).await?;
    let names: Vec<&str> = r.assets.iter().map(|a| a.name.as_str()).collect();
    let Some(a) = plugin_jar(&names).and_then(|i| r.assets.into_iter().nth(i)) else { return Ok(None) };
    Ok(Some(VersionFile {
        name: a.name,
        url: Some(a.browser_download_url),
        size: a.size,
        primary: true,
        sha256: a.digest.and_then(|d| d.strip_prefix("sha256:").map(str::to_string)),
        ..Default::default()
    }))
}

/// The jar for a server among the files of a release. None when several could be it.
fn plugin_jar(names: &[&str]) -> Option<usize> {
    const NOT: &[&str] = &["sources", "javadoc", "-api", "fabric", "forge", "velocity", "bungee", "sponge", "quilt", "standalone", "cli"];
    const YES: &[&str] = &["spigot", "paper", "bukkit"];
    let jars: Vec<(usize, String)> =
        names.iter().enumerate().map(|(i, n)| (i, n.to_ascii_lowercase())).filter(|(_, n)| n.ends_with(".jar")).collect();
    let named: Vec<_> = jars.iter().filter(|(_, n)| YES.iter().any(|y| n.contains(y)) && !n.contains("sources")).collect();
    let plain: Vec<_> = jars.iter().filter(|(_, n)| !NOT.iter().any(|x| n.contains(x))).collect();
    match (&named[..], &plain[..]) {
        ([one], _) | ([], [one]) => Some(one.0),
        _ => None,
    }
}

// ---------------------------------------------------------------- versions

async fn versions(ctx: &Ctx, id: &str, q: &VersionQuery, want: Option<&str>) -> Result<Vec<Version>> {
    let list_url = url(&format!("/resources/{}/versions", number(id)?), &[("size", "50".into()), ("sort", "-releaseDate".into())])?;
    let (r, list) = tokio::join!(resource(ctx, id), ctx.net.get_json_cached::<Vec<RawVersion>>(&list_url, TTL));
    let (r, mut list) = (r?, list?);
    if let Some(w) = want {
        list.retain(|v| v.id.to_string() == w);
    }
    let link = r.file.external_url.as_deref().filter(|_| r.external && !r.premium);
    // Without an answer from the other site its page can still be opened.
    let outside = match link {
        Some(l) => fetchable(ctx, l, q).await.unwrap_or_else(|e| {
            tracing::info!(resource = id, "the file of a SpigotMC plugin was not found: {e}");
            None
        }),
        None => None,
    };
    let loaders = r.loaders();
    let mut games = r.tested_versions.clone();
    // Whoever asks for 1.21.4 compares names.
    games.extend(q.game_versions.iter().filter(|g| !r.tested_versions.contains(g) && tested_on(&r.tested_versions, g)).cloned());
    let slug = r.slug();
    let newest = r.version.id;
    let one = |v: RawVersion| {
        let latest = v.id == newest;
        let here = latest && !r.external && !r.premium && r.file.kind.eq_ignore_ascii_case(".jar");
        let name = fsx::sanitize_filename(&format!("{}-{}.jar", slug.chars().take(60).collect::<String>().trim_end_matches('-'), v.name));
        let file = match &outside {
            Some(f) if latest => VersionFile { primary: true, ..f.clone() },
            _ => VersionFile {
                name,
                url: here.then(|| format!("{FILES}/{}.jar", r.id)),
                size: if latest { r.file.bytes() } else { 0 },
                primary: true,
                ..Default::default()
            },
        };
        let lower = v.name.to_ascii_lowercase();
        Version {
            provider: ID.into(),
            project_id: r.id.to_string(),
            id: v.id.to_string(),
            name: v.name.clone(),
            number: v.name,
            channel: if lower.contains("alpha") || lower.contains("snapshot") {
                Channel::Alpha
            } else if lower.contains("beta") || lower.contains("-rc") {
                Channel::Beta
            } else {
                Channel::Release
            },
            published_at: v.release_date * 1000,
            downloads: v.downloads,
            game_versions: games.clone(),
            loaders: loaders.clone(),
            environment: Some(Environment::Server),
            files: vec![file],
            dependencies: vec![],
            changelog: None,
            url: Some(if latest && r.external { link.map_or_else(|| r.page(), str::to_string) } else { r.page() }),
        }
    };
    let out: Vec<Version> = list.into_iter().map(one).collect();
    let runs = q.loaders.is_empty() || loaders.iter().any(|l| q.loaders.contains(l));
    Ok(if runs { out } else { vec![] })
}

impl Source for Spigot {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self, _: &Ctx) -> SourceInfo {
        SourceInfo {
            id: ID.into(),
            name: "SpigotMC".into(),
            website: format!("{SITE}/resources/"),
            status: SourceStatus::Ready,
            kinds: vec![ContentKind::Plugin],
            search_url: "https://www.google.com/search?q=site%3Aspigotmc.org%2Fresources+{query}".into(),
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        ["cdn.spiget.org", "github.com", "cdn.modrinth.com", "hangarcdn.papermc.io"].map(String::from).to_vec()
    }

    fn image_hosts(&self) -> Vec<String> {
        vec!["www.spigotmc.org".into(), "proxy.spigotmc.org".into(), "api.spiget.org".into()]
    }

    fn unsigned(&self) -> bool {
        true
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            let sort = match q.sort {
                SortBy::Relevance | SortBy::Downloads => "-downloads",
                SortBy::Follows => "-likes",
                SortBy::Newest => "-releaseDate",
                SortBy::Updated => "-updateDate",
            };
            let size = q.limit.clamp(1, 50);
            let params = [
                ("size", size.to_string()),
                ("page", (q.offset / size + 1).to_string()),
                ("sort", sort.to_string()),
                ("fields", CARD.to_string()),
            ];
            let mut applied = vec![Filter::Environment];
            let words: String = q.text.chars().filter(|c| c.is_alphanumeric() || " -_.".contains(*c)).take(80).collect();
            let words = words.trim();
            let mut u = Url::parse(API)?;
            if let Ok(mut p) = u.path_segments_mut() {
                match (words.is_empty(), &q.categories[..]) {
                    (false, _) => p.extend(["search", "resources", words]),
                    (true, [c]) if CATEGORIES.iter().any(|(id, _)| id.to_string() == *c) => {
                        applied.push(Filter::Categories);
                        p.extend(["categories", c, "resources"])
                    }
                    (true, _) => p.extend(["resources", "free"]),
                };
            }
            u.query_pairs_mut().extend_pairs(params);
            if !words.is_empty() {
                u.query_pairs_mut().append_pair("field", "name");
            }
            let (mut list, pages) = page(ctx, u.as_str()).await?;
            // The start of a page only when the caller counts in other steps.
            list.drain(..((q.offset % size) as usize).min(list.len()));
            let mut hits = cards_of(ctx, list).await;
            // What was tested says little about what works. Somebody who looks for a name gets it.
            if words.is_empty() {
                for h in &mut hits {
                    let more = q.game_versions.iter().filter(|g| tested_on(&h.game_versions, g) && !h.game_versions.contains(g));
                    let more: Vec<String> = more.cloned().collect();
                    h.game_versions.extend(more);
                }
            } else {
                applied.push(Filter::GameVersions);
            }
            Ok(SearchPage { hits, total: pages * size as u64, applied, note: None })
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(async move {
            let u = url(&format!("/resources/{}", number(id)?), &[("fields", format!("{CARD},description,donationLink"))])?;
            let r: Raw = ctx.net.get_json_cached(&u, TTL).await?;
            let name = author(ctx, r.author.id).await.unwrap_or_default();
            let mut links = vec![Link { kind: "website".into(), label: "SpigotMC".into(), url: r.page() }];
            let mut add = |kind: &str, label: &str, url: Option<String>| {
                if let Some(url) = url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
                    links.push(Link { kind: kind.into(), label: label.into(), url });
                }
            };
            add("source", "Source code", r.source());
            add("donate", "Donate", r.donation_link.clone());
            let talk = r.links.get("discussion").and_then(|v| v.as_str()).map(|p| format!("{SITE}/{p}"));
            add("other", "Discussion", talk);
            Ok(Project {
                body: text(&r.description),
                body_format: BodyFormat::Html,
                gallery: vec![],
                links,
                license_name: None,
                license_url: None,
                team: vec![Member {
                    name: name.clone(),
                    role: "Author".into(),
                    avatar_url: None,
                    url: Some(format!("{SITE}/members/{}/", r.author.id)),
                }],
                hit: r.hit(name),
            })
        })
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(async move {
            let mut found = Vec::new();
            for r in join_all(ids.iter().map(|id| resource(ctx, id))).await {
                match r {
                    Ok(r) => found.push(r),
                    Err(e) if e.code == ErrorCode::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(cards_of(ctx, found).await)
        })
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(versions(ctx, project, q, None))
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let mut out = Vec::new();
            for (project, version) in ids {
                match versions(ctx, project, &VersionQuery::default(), Some(version)).await {
                    Ok(v) => out.extend(v),
                    Err(e) if e.code == ErrorCode::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(out)
        })
    }

    /// Updates are posts of their own; the one written on the day of a version is about it.
    fn changelog<'a>(&'a self, ctx: &'a Ctx, project: &'a str, version: &'a str) -> BoxFuture<'a, Result<String>> {
        #[derive(Deserialize)]
        struct Update {
            #[serde(default)]
            date: i64,
            #[serde(default, deserialize_with = "nullable")]
            description: String,
        }
        Box::pin(async move {
            let id = number(project)?;
            let v: RawVersion = ctx.net.get_json_cached(&url(&format!("/resources/{id}/versions/{}", number(version)?), &[])?, TTL).await?;
            if v.resource != 0 && v.resource != id {
                return Err(Error::invalid("That version belongs to another project"));
            }
            let u = url(&format!("/resources/{id}/updates"), &[("size", "20".into()), ("sort", "-date".into())])?;
            let list: Vec<Update> = ctx.net.get_json_cached(&u, TTL).await?;
            let near =
                list.into_iter().min_by_key(|u| (u.date - v.release_date).abs()).filter(|u| (u.date - v.release_date).abs() < 86_400);
            Ok(near.map(|u| text(&u.description)).unwrap_or_default())
        })
    }

    fn categories<'a>(&'a self, _: &'a Ctx, kind: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async move {
            if kind != ContentKind::Plugin {
                return Ok(vec![]);
            }
            let one = |(id, name): &(u32, &str)| Category {
                provider: ID.into(),
                id: id.to_string(),
                name: name.to_string(),
                group: "categories".into(),
                icon: None,
            };
            Ok(CATEGORIES.iter().map(one).collect())
        })
    }

    fn prepare<'a>(&'a self, _: &'a Ctx, v: &'a Version) -> BoxFuture<'a, Result<Download>> {
        Box::pin(async move {
            let d = download_of(v)?;
            // The size of a file from here is rounded and would never match.
            Ok(if d.hash.is_none() { d.size(None) } else { d })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(v: Value) -> Raw {
        let mut base = json!({"id": 34315, "name": "Vault - Economy!", "author": {"id": 1}, "category": {"id": 26}, "version": {"id": 9},
            "file": {"type": ".jar", "size": 265.9, "sizeUnit": "KB"}, "icon": {"url": "data/resource_icons/34/34315.jpg?1"},
            "testedVersions": ["1.21", "26.4"], "releaseDate": 1483591800, "sourceCodeLink": "https://github.com/milkbowl/Vault"});
        base.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn reads_a_resource() {
        let h = raw(json!({})).hit("Sleaker".into());
        assert_eq!((h.slug.as_str(), h.size, h.downloadable), ("vault-economy", Some(272_281), true));
        assert_eq!(h.icon_url.as_deref(), Some("https://www.spigotmc.org/data/resource_icons/34/34315.jpg?1"));
        assert!(h.loaders.contains(&"paper".to_string()) && h.created_at > 1_400_000_000_000);
        assert!(!raw(json!({"premium": true})).hit(String::new()).downloadable, "paid plugins are only linked");
        let ext = |u: &str| raw(json!({"external": true, "file": {"type": "external", "externalUrl": u}})).hit(String::new()).downloadable;
        assert!(ext("https://github.com/a/b/releases") && !ext("https://geysermc.org/download"));
        assert_eq!(raw(json!({"category": {"id": 11}})).loaders(), PROXY_LOADERS);
    }

    #[test]
    fn tested_versions_cover_the_small_ones() {
        let t = ["1.2".to_string(), "1.21".into(), "26.4".into()];
        for (v, ok) in
            [("1.21.4", true), ("1.21", true), ("1.20.1", false), ("26.4.1", true), ("26.3", false), ("1.2.5", true), ("1.210", false)]
        {
            assert_eq!(tested_on(&t, v), ok, "{v}");
        }
    }

    #[test]
    fn links_to_other_sites() {
        let gh = |t: Option<&str>| Some(Elsewhere::Github("a".into(), "b".into(), t.map(String::from)));
        assert_eq!(elsewhere("https://github.com/a/b/releases/latest"), gh(None));
        assert_eq!(elsewhere("https://github.com/a/b/releases/tag/1.7"), gh(Some("1.7")));
        assert!(matches!(elsewhere("https://github.com/a/b/releases/download/1/x.jar"), Some(Elsewhere::GithubFile(_))));
        assert_eq!(elsewhere("https://modrinth.com/plugin/viaversion"), Some(Elsewhere::Modrinth("viaversion".into())));
        assert_eq!(elsewhere("https://hangar.papermc.io/Via/ViaVersion"), Some(Elsewhere::Hangar("ViaVersion".into())));
        assert_eq!(elsewhere("https://example.org/a/b/releases"), None);
    }

    #[test]
    fn picks_the_server_jar_or_nothing() {
        assert_eq!(plugin_jar(&["x-1.jar", "x-1-sources.jar", "notes.txt"]), Some(0));
        assert_eq!(plugin_jar(&["x-fabric.jar", "x-paper.jar", "x-velocity.jar"]), Some(1));
        assert_eq!(plugin_jar(&["x-core.jar", "x-extra.jar"]), None);
    }

    #[test]
    fn descriptions() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(r#"<img src="//proxy.spigotmc.org/x"><a href="resources/1/">"#);
        assert_eq!(text(&b64), r#"<img src="https://proxy.spigotmc.org/x"><a href="https://www.spigotmc.org/resources/1/">"#);
        assert_eq!(text("%%%"), "");
    }
}
