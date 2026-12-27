//! Maps published by the people who made them, outside the big catalogues.
//!
//! There is no site with a public interface for these, so `makers.json` names them one by one. Each was
//! looked at: it is published by its author, it may be downloaded, and it holds a world. What changes
//! with time (files, sizes, checksums, versions) is asked for when it is needed.

use crate::curated;
use crate::model::*;
use crate::modrinth::title;
use crate::source::*;
use futures_util::future::{BoxFuture, join_all};
use parking_lot::Mutex;
use pumice_base::content::ContentKind;
use pumice_base::prelude::*;
use pumice_base::reqwest::{Method, header};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use url::Url;

/// GitHub answers 60 questions an hour, and maps change rarely.
const TTL: Duration = Duration::from_secs(6 * 60 * 60);
const RAW: &str = "https://raw.githubusercontent.com";
const HIELKE_SITE: &str = "https://hielkemaps.com";

/// A place where makers publish their maps.
pub struct Makers {
    id: &'static str,
    name: &'static str,
    website: &'static str,
    maps: fn() -> &'static [Map],
}

pub const GITHUB: Makers = Makers { id: "github", name: "GitHub", website: "https://github.com", maps: || &TABLE.github };
pub const HIELKE: Makers = Makers { id: "hielkemaps", name: "Hielke Maps", website: HIELKE_SITE, maps: || &TABLE.hielkemaps };

#[derive(Deserialize)]
struct Table {
    github: Vec<Map>,
    hielkemaps: Vec<Map>,
}

#[derive(Deserialize, Clone)]
struct Map {
    id: String,
    title: String,
    #[serde(default)]
    author: String,
    summary: String,
    #[serde(default)]
    categories: Vec<String>,
    /// Day it was first published.
    created: String,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    repo: String,
    /// Branch and path of the text for its page.
    #[serde(default)]
    readme: Option<String>,
    #[serde(default)]
    files: Vec<Pattern>,
    /// Releases to leave out, by a part of their tag.
    #[serde(default)]
    skip: Vec<String>,
    /// Addresses, or paths in the repository.
    #[serde(default)]
    pictures: Vec<String>,
}

/// Which files of a release are the map, and for which game.
#[derive(Deserialize, Clone)]
struct Pattern {
    start: String,
    end: String,
    minecraft: String,
    #[serde(default)]
    not: Vec<String>,
}

impl Pattern {
    fn is(&self, name: &str) -> bool {
        name.starts_with(&self.start) && name.ends_with(&self.end) && !self.not.iter().any(|n| name.contains(n.as_str()))
    }
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut t: Table = serde_json::from_str(include_str!("makers.json")).expect("makers.json is part of the program");
    for m in &mut t.hielkemaps {
        m.author = "Hielke".into();
        m.categories = vec!["parkour".into()];
        m.pictures = (0..5).map(|i| format!("{HIELKE_SITE}/media/maps/{}/pic_{i}.jpg", m.id)).collect();
    }
    t
});

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    #[serde(default, deserialize_with = "nullable")]
    published_at: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default, deserialize_with = "nullable")]
    body: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    download_count: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

/// The files of the newest release, and of the newest finished one when that is another.
fn of_releases(m: &Map, list: &[RawRelease]) -> Vec<Version> {
    let fit = |r: &&RawRelease| {
        !r.draft
            && !m.skip.iter().any(|s| r.tag_name.contains(s.as_str()))
            && r.assets.iter().any(|a| m.files.iter().any(|p| p.is(&a.name)))
    };
    let newest = list.iter().find(fit);
    let stable = list.iter().filter(fit).find(|r| !r.prerelease && newest.is_none_or(|n| n.tag_name != r.tag_name));
    let done = newest.is_some_and(|n| !n.prerelease);
    let mut out = vec![];
    for r in newest.into_iter().chain(stable.filter(|_| !done)) {
        for a in &r.assets {
            let Some(p) = m.files.iter().find(|p| p.is(&a.name)) else { continue };
            out.push(Version {
                provider: GITHUB.id.into(),
                project_id: m.id.clone(),
                id: format!("{}/{}", r.tag_name, a.name),
                name: format!("{} {}", m.title, r.tag_name),
                number: r.tag_name.clone(),
                channel: if r.prerelease { Channel::Beta } else { Channel::Release },
                published_at: parse_date(&r.published_at),
                downloads: a.download_count,
                game_versions: vec![p.minecraft.clone()],
                loaders: vec![],
                environment: None,
                files: vec![VersionFile {
                    name: a.name.clone(),
                    url: Some(a.browser_download_url.clone()),
                    size: a.size,
                    primary: true,
                    sha256: a.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string),
                    ..Default::default()
                }],
                dependencies: vec![],
                changelog: Some(r.body.clone()),
                url: r.html_url.clone(),
            });
        }
    }
    out
}

/// What a page of the site says after a label, such as `Map version v3.0.5`.
fn after<'a>(page: &'a str, label: &str) -> Option<&'a str> {
    let rest = &page[page.find(label)? + label.len()..];
    let rest = rest.trim_start_matches(|c: char| !c.is_ascii_digit());
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    Some(rest[..end].trim_end_matches('.')).filter(|s| !s.is_empty())
}

/// The words of a page, without its marks.
fn words(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 4);
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                out.push(' ');
            }
            c if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn hielke_file(m: &Map) -> String {
    format!("{HIELKE_SITE}/downloads/{}.zip", m.title.replace(' ', "%20"))
}

/// Size and day of a file.
type Facts = (u64, Option<i64>);

/// What the site said about its files, and when.
#[derive(Default)]
struct Asked(Mutex<HashMap<String, (Instant, Facts)>>);

/// The page of a map tells neither the size nor the day of its file. Without them it can be installed
/// all the same.
async fn facts(ctx: &Ctx, url: &str) -> Facts {
    let asked = ctx.ext::<Asked>();
    if let Some((at, f)) = asked.0.lock().get(url)
        && at.elapsed() < TTL
    {
        return *f;
    }
    let answer = ctx.net.send_attempts(ctx.net.request(Method::HEAD, url), 1).await;
    let Ok(h) = answer.map(|r| r.headers().clone()) else { return (0, None) };
    let read = |n| h.get(n).and_then(|v| v.to_str().ok());
    let day = read(header::LAST_MODIFIED).and_then(|d| pumice_base::chrono::DateTime::parse_from_rfc2822(d).ok());
    let f = (read(header::CONTENT_LENGTH).and_then(|v| v.parse().ok()).unwrap_or(0), day.map(|d| d.timestamp_millis()));
    asked.0.lock().insert(url.to_string(), (Instant::now(), f));
    f
}

/// The site has one file per map, always the newest, and publishes no checksum.
async fn of_site(ctx: &Ctx, m: &Map) -> Result<Version> {
    let (site, file) = (format!("{HIELKE_SITE}/maps/{}", m.id), hielke_file(m));
    let (page, (size, day)) = tokio::join!(ctx.net.get_text_cached(&site, TTL), facts(ctx, &file));
    let page = words(&page?);
    let number = after(&page, "Map version").unwrap_or("latest").to_string();
    let game = after(&page, "Java Minecraft").map(str::to_string);
    Ok(Version {
        provider: HIELKE.id.into(),
        project_id: m.id.clone(),
        id: number.clone(),
        name: format!("{} {number}", m.title),
        number,
        channel: Channel::Release,
        published_at: day.unwrap_or_else(|| parse_date(&format!("{}T00:00:00Z", m.created))),
        downloads: 0,
        game_versions: game.into_iter().collect(),
        loaders: vec![],
        environment: None,
        files: vec![VersionFile { name: format!("{}.zip", m.title), url: Some(file), size, primary: true, ..Default::default() }],
        dependencies: vec![],
        changelog: None,
        url: Some(site),
    })
}

impl Makers {
    fn github(&self) -> bool {
        self.id == GITHUB.id
    }

    fn map(&self, id: &str) -> Option<&'static Map> {
        (self.maps)().iter().find(|m| m.id.eq_ignore_ascii_case(id))
    }

    async fn files(&self, ctx: &Ctx, m: &Map) -> Result<Vec<Version>> {
        if !self.github() {
            return Ok(vec![of_site(ctx, m).await?]);
        }
        let url = format!("https://api.github.com/repos/{}/releases?per_page=30", m.repo);
        Ok(of_releases(m, &ctx.net.get_json_cached::<Vec<RawRelease>>(&url, TTL).await?))
    }

    fn picture(&self, m: &Map, p: &str) -> String {
        match (p.starts_with("https://"), &m.readme) {
            (false, Some(r)) => format!("{RAW}/{}/{}/{p}", m.repo, r.split('/').next().unwrap_or("main")),
            _ => p.to_string(),
        }
    }

    /// A card is worth showing when the place does not answer, with what the table knows.
    async fn hit(&self, ctx: &Ctx, m: &Map) -> SearchHit {
        let files = self.files(ctx, m).await.unwrap_or_else(|e| {
            tracing::info!(map = m.id, "no news about this map: {e}");
            vec![]
        });
        let newest = files.first();
        let mut games: Vec<String> = files.iter().flat_map(|v| v.game_versions.clone()).collect();
        if games.is_empty() {
            games = m.files.iter().map(|p| p.minecraft.clone()).collect();
        }
        games.dedup();
        let created_at = parse_date(&format!("{}T00:00:00Z", m.created));
        let owner = m.repo.split('/').next().unwrap_or_default();
        let picture = m.pictures.first().map(|p| self.picture(m, p));
        SearchHit {
            provider: self.id.into(),
            project_id: m.id.clone(),
            slug: m.id.clone(),
            kind: ContentKind::World,
            kinds: vec![ContentKind::World],
            title: m.title.clone(),
            description: m.summary.clone(),
            author: m.author.clone(),
            icon_url: Some(if self.github() {
                format!("https://avatars.githubusercontent.com/{owner}?s=128")
            } else {
                format!("{HIELKE_SITE}/media/maps/{}/thumbnail.jpg", m.id)
            }),
            banner_url: picture,
            color: None,
            categories: m.categories.clone(),
            loaders: vec![],
            game_versions: games,
            downloads: files.iter().map(|v| v.downloads).sum(),
            follows: 0,
            created_at,
            updated_at: newest.map_or(created_at, |v| v.published_at),
            open_source: m.license.as_deref().and_then(curated::is_open_source),
            license: m.license.clone(),
            environment: None,
            performance: None,
            performance_max: None,
            url: Some(if self.github() { format!("https://github.com/{}", m.repo) } else { format!("{HIELKE_SITE}/maps/{}", m.id) }),
            // Left out: it would make the map a twin of any other thing with the same code.
            source_url: None,
            downloadable: true,
            latest_version: newest.map(|v| v.id.clone()),
            size: newest.and_then(Version::primary).map(|f| f.size).filter(|s| *s > 0),
            required_dependencies: Some(vec![]),
            also_on: vec![],
            installed: None,
        }
    }

    /// Without a text of the author, the pictures say more than we could.
    fn pictured(&self, m: &Map) -> String {
        let pictures = m.pictures.iter().take(3).map(|p| format!("\n\n![{}]({})", m.title, self.picture(m, p)));
        std::iter::once(m.summary.clone()).chain(pictures).collect()
    }

    /// The text of its page, with pictures that work from anywhere.
    async fn body(&self, ctx: &Ctx, m: &Map) -> Option<String> {
        let readme = format!("{RAW}/{}/{}", m.repo, m.readme.as_ref()?);
        let text = ctx.net.get_text_cached(&readme, TTL).await.ok()?;
        Some(absolute(&text, &readme))
    }
}

/// Markdown pictures with an address inside the repository get a complete one.
fn absolute(text: &str, base: &str) -> String {
    let Ok(base) = Url::parse(base) else { return text.to_string() };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("](") {
        out.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let Some(end) = rest.find(')') else { break };
        let to = &rest[..end];
        let inside = !to.contains("://") && !to.starts_with('#') && !to.starts_with("mailto:");
        match base.join(to).ok().filter(|_| inside && !to.contains(char::is_whitespace)) {
            Some(u) => out.push_str(u.as_str()),
            None => out.push_str(to),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn found(q: &SearchQuery, m: &Map) -> bool {
    let all = squash(&format!("{} {} {} {}", m.title, m.author, m.summary, m.categories.join(" ")));
    q.text.split_whitespace().map(squash).all(|w| all.contains(&w))
}

impl Source for Makers {
    fn id(&self) -> &str {
        self.id
    }

    fn info(&self, _: &Ctx) -> SourceInfo {
        SourceInfo {
            id: self.id.into(),
            name: self.name.into(),
            website: self.website.into(),
            status: SourceStatus::Ready,
            kinds: vec![ContentKind::World],
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
            game: None,
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        vec![if self.github() { "github.com" } else { "hielkemaps.com" }.into()]
    }

    fn image_hosts(&self) -> Vec<String> {
        let list: &[&str] = if self.github() {
            &["avatars.githubusercontent.com", "raw.githubusercontent.com", "simondmc.com"]
        } else {
            &["hielkemaps.com"]
        };
        list.iter().map(|s| s.to_string()).collect()
    }

    fn unsigned(&self) -> bool {
        // Files that were published before GitHub began to write checksums have none.
        true
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            let list = (self.maps)().iter().filter(|m| q.kind == ContentKind::World && found(q, m));
            let mut hits = join_all(list.map(|m| self.hit(ctx, m))).await;
            match q.sort {
                SortBy::Relevance => {}
                SortBy::Downloads | SortBy::Follows => hits.sort_by_key(|h| std::cmp::Reverse(h.downloads)),
                SortBy::Newest => hits.sort_by_key(|h| std::cmp::Reverse(h.created_at)),
                SortBy::Updated => hits.sort_by_key(|h| std::cmp::Reverse(h.updated_at)),
            }
            let total = hits.len() as u64;
            let hits = hits.into_iter().skip(q.offset as usize).take(q.limit as usize).collect();
            Ok(SearchPage { hits, total, applied: vec![], note: None })
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(async move {
            let m = self.map(id).ok_or_else(|| Error::not_found(format!("{} has no map called {id}", self.name)))?;
            let (hit, body) = tokio::join!(self.hit(ctx, m), self.body(ctx, m));
            let page = hit.url.clone().unwrap_or_default();
            let mut links = vec![Link { kind: "website".into(), label: self.name.into(), url: page.clone() }];
            if self.github() {
                links.push(Link { kind: "issues".into(), label: "Issues".into(), url: format!("{page}/issues") });
            }
            let picture = |(i, p): (usize, &String)| {
                let url = self.picture(m, p);
                GalleryImage { full_url: url.clone(), url, title: m.title.clone(), description: String::new(), featured: i == 0 }
            };
            Ok(Project {
                body: body.unwrap_or_else(|| self.pictured(m)),
                body_format: BodyFormat::Markdown,
                gallery: m.pictures.iter().enumerate().map(picture).collect(),
                links,
                license_name: m.license.clone(),
                license_url: None,
                team: vec![],
                hit,
            })
        })
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(async move { Ok(join_all(ids.iter().filter_map(|i| self.map(i)).map(|m| self.hit(ctx, m))).await) })
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let m = self.map(project).ok_or_else(|| Error::not_found(format!("{} has no map called {project}", self.name)))?;
            Ok(self.files(ctx, m).await?.into_iter().filter(|v| q.accepts(v)).collect())
        })
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let mut out = vec![];
            for (project, id) in ids {
                if self.map(project).is_some() {
                    out.extend(self.versions(ctx, project, &VersionQuery::default()).await?.into_iter().find(|v| v.id == *id));
                }
            }
            Ok(out)
        })
    }

    fn changelog<'a>(&'a self, ctx: &'a Ctx, project: &'a str, version: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let found = self.exact(ctx, &[(project.to_string(), version.to_string())]).await?.pop();
            Ok(found.and_then(|v| v.changelog).unwrap_or_default())
        })
    }

    fn categories<'a>(&'a self, _: &'a Ctx, kind: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async move {
            let mut ids: Vec<&String> = vec![];
            for c in (self.maps)().iter().filter(|_| kind == ContentKind::World).flat_map(|m| &m.categories) {
                if !ids.contains(&c) {
                    ids.push(c);
                }
            }
            let one =
                |c: &String| Category { provider: self.id.into(), id: c.clone(), name: title(c), group: "categories".into(), icon: None };
            Ok(ids.into_iter().map(one).collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_complete() {
        for m in &TABLE.github {
            assert!(m.repo.contains('/') && !m.files.is_empty() && !m.author.is_empty() && m.license.is_some(), "{}", m.id);
        }
        for m in TABLE.github.iter().chain(&TABLE.hielkemaps) {
            assert!(parse_date(&format!("{}T00:00:00Z", m.created)) > 0 && !m.categories.is_empty() && m.summary.len() > 20, "{}", m.id);
        }
        assert_eq!(hielke_file(HIELKE.map("parkour-spiral-2").unwrap()), "https://hielkemaps.com/downloads/Parkour%20Spiral%202.zip");
    }

    #[test]
    fn the_right_files_of_the_right_releases() {
        let asset = |n: &str| json!({ "name": n, "size": 5, "download_count": 2, "digest": "sha256:ab", "browser_download_url": format!("https://github.com/{n}") });
        let release = |tag: &str, pre: bool, names: &[&str]| json!({ "tag_name": tag, "prerelease": pre, "published_at": "2026-09-04T20:49:37Z", "assets": names.iter().map(|n| asset(n)).collect::<Vec<_>>() });
        let read = |v: Value| -> Vec<RawRelease> { serde_json::from_value(v).unwrap() };
        let bingo = GITHUB.map("fetchr").unwrap();
        let list = read(json!([
            release("5.4", true, &["Fetchr-5.4-26.x.zip", "Fetchr-5.4-datapack.zip", "Fetchr-5.4.zip", "server.properties"]),
            release("5.3", true, &["Fetchr-5.3.zip"]),
            release("5.2", false, &["Fetchr-5.2.zip", "Fetchr-5.2-resourcepack.zip"]),
            release("5.1", false, &["Fetchr-5.1.zip"]),
        ]));
        let got = of_releases(bingo, &list);
        let ids: Vec<_> = got.iter().map(|v| (v.id.as_str(), v.game_versions[0].as_str())).collect();
        assert_eq!(ids, [("5.4/Fetchr-5.4-26.x.zip", "26.1"), ("5.4/Fetchr-5.4.zip", "1.21"), ("5.2/Fetchr-5.2.zip", "1.21")]);
        assert_eq!(got[0].files[0].sha256.as_deref(), Some("ab"));

        let sky = GITHUB.map("the-sky-blessing").unwrap();
        let list =
            read(json!([release("v1.0.6-afd26sheep", false, &["TheSkyBlessing.zip"]), release("v1.0.6", false, &["TheSkyBlessing.zip"])]));
        assert_eq!(of_releases(sky, &list).iter().map(|v| v.number.as_str()).collect::<Vec<_>>(), ["v1.0.6"]);
    }

    #[test]
    fn reads_the_page_of_a_map() {
        let page = words("<b>Map version</b> <i>v3.0.5</i><p>Java Minecraft 26.3.</p> Bedrock 1.21");
        assert_eq!(
            (after(&page, "Map version"), after(&page, "Java Minecraft"), after(&page, "nothing")),
            (Some("3.0.5"), Some("26.3"), None)
        );
    }

    #[test]
    fn pictures_get_a_complete_address() {
        let base = "https://raw.githubusercontent.com/a/b/main/README.md";
        let got = absolute("![x](images/a.png) [y](https://z.org/q) [t](#top) (no)", base);
        assert_eq!(got, "![x](https://raw.githubusercontent.com/a/b/main/images/a.png) [y](https://z.org/q) [t](#top) (no)");
    }
}
