//! What a catalogue has to offer, and the list of the ones we know.

use crate::model::*;
use crate::{curseforge, hangar, modrinth, spigot};
use futures_util::future::BoxFuture;
use parking_lot::RwLock;
use pumice_base::content::ContentKind;
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use std::collections::HashMap;
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Relevance,
    Downloads,
    Follows,
    Newest,
    Updated,
}

/// One criterion of a search, named in answers that explain who applied it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Filter {
    GameVersions,
    Loaders,
    Categories,
    ExcludeCategories,
    Licenses,
    OpenSource,
    Environment,
    Author,
    MinDownloads,
    MaxDownloads,
    UpdatedWithin,
    CreatedWithin,
    MaxSize,
    Language,
    ShaderLoaders,
    Performance,
    DependsOn,
    NoDependencies,
}

/// A search as one catalogue receives it.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: String,
    pub kind: ContentKind,
    /// Any of these.
    pub game_versions: Vec<String>,
    /// Any of these.
    pub loaders: Vec<String>,
    /// All of these.
    pub categories: Vec<String>,
    pub exclude_categories: Vec<String>,
    pub sort: SortBy,
    pub licenses: Vec<String>,
    pub open_source: bool,
    pub environment: Option<Environment>,
    pub author: Option<String>,
    pub min_downloads: u64,
    /// Milliseconds since the epoch.
    pub updated_after: Option<i64>,
    pub created_after: Option<i64>,
    pub max_downloads: Option<u64>,
    pub max_size: Option<u64>,
    /// Any of `iris`, `optifine`, `vanilla`, `canvas`.
    pub shader_loaders: Vec<String>,
    pub performance: Vec<PerformanceImpact>,
    /// Project id or slug.
    pub depends_on: Option<String>,
    pub no_dependencies: bool,
    pub language: Option<String>,
    pub offset: u32,
    pub limit: u32,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            text: String::new(),
            kind: ContentKind::Mod,
            game_versions: vec![],
            loaders: vec![],
            categories: vec![],
            exclude_categories: vec![],
            sort: SortBy::Relevance,
            licenses: vec![],
            open_source: false,
            environment: None,
            author: None,
            min_downloads: 0,
            updated_after: None,
            created_after: None,
            max_downloads: None,
            max_size: None,
            shader_loaders: vec![],
            performance: vec![],
            depends_on: None,
            no_dependencies: false,
            language: None,
            offset: 0,
            limit: 20,
        }
    }
}

impl SearchQuery {
    /// The criteria this search uses.
    pub fn active(&self) -> Vec<Filter> {
        [
            (Filter::GameVersions, !self.game_versions.is_empty()),
            (Filter::Loaders, !self.loaders.is_empty()),
            (Filter::Categories, !self.categories.is_empty()),
            (Filter::ExcludeCategories, !self.exclude_categories.is_empty()),
            (Filter::Licenses, !self.licenses.is_empty()),
            (Filter::OpenSource, self.open_source),
            (Filter::Environment, self.environment.is_some()),
            (Filter::Author, self.author.is_some()),
            (Filter::MinDownloads, self.min_downloads > 0),
            (Filter::MaxDownloads, self.max_downloads.is_some()),
            (Filter::UpdatedWithin, self.updated_after.is_some()),
            (Filter::CreatedWithin, self.created_after.is_some()),
            (Filter::MaxSize, self.max_size.is_some()),
            (Filter::Language, self.language.is_some()),
            (Filter::ShaderLoaders, !self.shader_loaders.is_empty()),
            (Filter::Performance, !self.performance.is_empty()),
            (Filter::DependsOn, self.depends_on.is_some()),
            (Filter::NoDependencies, self.no_dependencies),
        ]
        .into_iter()
        .filter_map(|(f, on)| on.then_some(f))
        .collect()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total: u64,
    /// Criteria the catalogue applied itself. The caller takes care of the others.
    pub applied: Vec<Filter>,
    /// Something the user should know, such as a category that does not exist here.
    pub note: Option<Text>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub provider: String,
    /// Value for the `categories` filter.
    pub id: String,
    pub name: String,
    /// Heading it belongs to, such as `resolutions`.
    pub group: String,
    /// SVG source or image address, when the provider has one.
    pub icon: Option<String>,
}

/// Criteria for a project's versions. Empty lists accept everything.
#[derive(Debug, Clone, Default)]
pub struct VersionQuery {
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

impl VersionQuery {
    pub fn accepts(&self, v: &Version) -> bool {
        let any = |want: &[String], have: &[String]| want.is_empty() || have.iter().any(|h| want.contains(h));
        any(&self.game_versions, &v.game_versions) && any(&self.loaders, &v.loaders)
    }
}

/// A file on disk to be recognised.
#[derive(Debug, Clone)]
pub struct LocalFile {
    pub disk: PathBuf,
    pub sha1: String,
    pub kind: ContentKind,
}

/// An installed file to look for updates for.
#[derive(Debug, Clone)]
pub struct UpdateQuery {
    pub sha1: String,
    pub kind: ContentKind,
    /// Project and version, when it came from this provider.
    pub origin: Option<(String, String)>,
    pub filter: VersionQuery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SourceStatus {
    Ready,
    /// Works after the user adds an API key.
    NeedsKey,
    /// Can only be opened in the browser.
    LinkOut,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub website: String,
    pub status: SourceStatus,
    pub kinds: Vec<ContentKind>,
    /// Address of a search on the website, with `{query}` where the text goes.
    pub search_url: String,
    /// Why it needs a key or cannot be integrated.
    pub reason: Option<Text>,
    /// False when the user switched it off: it is then left out unless it is asked for by name.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Whether the user's own API key is in use. Null for sources that have none.
    #[serde(default)]
    pub own_key: Option<bool>,
    /// Added by a launcher plugin.
    pub plugin: bool,
}

fn yes() -> bool {
    true
}

/// Stored in `settings.modules.content`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ContentSettings {
    /// Sources the user switched off, by id.
    pub disabled_sources: Vec<String>,
    /// The source to take when a project is on several. Empty to be asked every time.
    pub store: String,
}

pub fn settings(ctx: &App) -> ContentSettings {
    ctx.settings.module("content")
}

type Fut<'a, T> = BoxFuture<'a, Result<T>>;

/// A catalogue of content. Launcher plugins add their own with [`add`].
pub trait Source: Send + Sync {
    fn id(&self) -> &str;
    fn info(&self, ctx: &Ctx) -> SourceInfo;
    /// Hosts that files of this source may come from. Anything else is refused.
    fn download_hosts(&self) -> Vec<String>;
    /// Hosts that pictures may come from.
    fn image_hosts(&self) -> Vec<String> {
        self.download_hosts()
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> Fut<'a, SearchPage>;
    /// Fill `size` and `required_dependencies` of hits, when that takes another request.
    fn enrich<'a>(&'a self, _ctx: &'a Ctx, hits: Vec<SearchHit>) -> Fut<'a, Vec<SearchHit>> {
        Box::pin(async move { Ok(hits) })
    }
    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> Fut<'a, Project>;
    /// Cards for several projects. Unknown ids are left out; the order is free.
    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> Fut<'a, Vec<SearchHit>>;
    /// Newest first.
    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> Fut<'a, Vec<Version>>;
    /// Exact versions by `(project, version)`. Unknown ones are left out.
    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> Fut<'a, Vec<Version>>;
    fn changelog<'a>(&'a self, ctx: &'a Ctx, project: &'a str, version: &'a str) -> Fut<'a, String>;
    fn categories<'a>(&'a self, ctx: &'a Ctx, kind: ContentKind) -> Fut<'a, Vec<Category>>;

    /// The source publishes no checksums, and its files are taken all the same: over https from its own
    /// host, read before they are used, and written down with a checksum of our own.
    fn unsigned(&self) -> bool {
        false
    }

    /// Recognise files. Keys are SHA-1 hashes.
    fn identify<'a>(&'a self, _ctx: &'a Ctx, _files: &'a [LocalFile]) -> Fut<'a, HashMap<String, Version>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    /// Newer versions, in the order of the questions.
    fn updates<'a>(&'a self, ctx: &'a Ctx, items: &'a [UpdateQuery]) -> Fut<'a, Vec<Option<Version>>> {
        Box::pin(async move {
            let mut out = Vec::with_capacity(items.len());
            for i in items {
                out.push(match &i.origin {
                    Some((project, version)) => newer(self.versions(ctx, project, &i.filter).await?, version),
                    None => None,
                });
            }
            Ok(out)
        })
    }

    /// Address and checksum of the file to install. The destination is only a file name.
    fn prepare<'a>(&'a self, _ctx: &'a Ctx, v: &'a Version) -> Fut<'a, Download> {
        Box::pin(async move { download_of(v) })
    }
}

/// The best version if it is newer than `current`; nothing when `current` is unknown and could be
/// newer than everything listed.
pub fn newer(list: Vec<Version>, current: &str) -> Option<Version> {
    let date = list.iter().find(|v| v.id == current).map(|v| v.published_at)?;
    best(list).filter(|v| v.id != current && v.published_at > date)
}

/// The version to install when any will do: the most stable channel that exists, then the newest.
pub fn best(list: Vec<Version>) -> Option<Version> {
    list.into_iter().filter(|v| !v.files.is_empty()).min_by_key(|v| (v.channel, std::cmp::Reverse(v.published_at)))
}

pub fn blocked(v: &Version) -> Error {
    Error::unsupported(format!("The author of {} only allows downloads from the website", v.name))
        .key("error.content.blocked")
        .hint("Download the file in your browser, then drop it on the instance.")
        .details(json!({ "url": v.url, "provider": v.provider, "projectId": v.project_id, "versionId": v.id }))
}

pub fn download_of(v: &Version) -> Result<Download> {
    let f = v.primary().ctx("This version has no files")?;
    let url = f.url.as_deref().ok_or_else(|| blocked(v))?;
    Ok(Download::new(url, fsx::sanitize_filename(&f.name)).size((f.size > 0).then_some(f.size)).hash(hash_of(f)))
}

/// SHA-1 first: it names the file in the object store.
pub fn hash_of(f: &VersionFile) -> Option<Hash> {
    let sha1 = f.sha1.clone().map(Hash::Sha1);
    sha1.or_else(|| f.sha512.clone().map(Hash::Sha512)).or_else(|| f.sha256.clone().map(Hash::Sha256))
}

/// Refuse addresses outside the source's own hosts, whatever its answers say.
pub fn check_hosts(d: &Download, hosts: &[String]) -> Result<()> {
    for u in &d.urls {
        if !host_allowed(u, hosts) {
            let host = Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
            return Err(Error::denied(format!("Refused to download from {host}: it does not belong to the provider")));
        }
    }
    Ok(())
}

/// HTTPS on one of the hosts. Plain HTTP only on this computer, which plugins under development use.
pub fn host_allowed(url: &str, hosts: &[String]) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    let Some(host) = u.host_str() else { return false };
    let safe = u.scheme() == "https" || (u.scheme() == "http" && host == "127.0.0.1");
    safe && u.username().is_empty() && hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
}

// ---------------------------------------------------------------- registry

/// Every source, in order of preference.
pub struct Sources {
    list: RwLock<Vec<Arc<dyn Source>>>,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            list: RwLock::new(vec![
                Arc::new(modrinth::Modrinth),
                Arc::new(curseforge::CurseForge),
                Arc::new(hangar::Hangar),
                Arc::new(spigot::Spigot),
            ]),
        }
    }
}

/// Add a source, replacing one with the same id.
pub fn add(ctx: &App, source: Arc<dyn Source>) {
    let sources = ctx.ext::<Sources>();
    let mut list = sources.list.write();
    match list.iter_mut().find(|s| s.id() == source.id()) {
        Some(s) => *s = source,
        None => list.push(source),
    }
}

pub fn remove(ctx: &App, id: &str) {
    ctx.ext::<Sources>().list.write().retain(|s| s.id() != id);
}

pub fn all(ctx: &App) -> Vec<Arc<dyn Source>> {
    ctx.ext::<Sources>().list.read().clone()
}

/// The ones that work and that the user did not switch off.
pub fn active(ctx: &Ctx) -> Vec<Arc<dyn Source>> {
    let off = settings(ctx).disabled_sources;
    all(ctx).into_iter().filter(|s| !off.iter().any(|o| o == s.id()) && s.info(ctx).status == SourceStatus::Ready).collect()
}

/// Every source with its state, link-outs last.
pub fn list(ctx: &Ctx) -> Vec<SourceInfo> {
    let off = settings(ctx).disabled_sources;
    let known = all(ctx).into_iter().map(|s| s.info(ctx)).map(|i| SourceInfo { enabled: !off.contains(&i.id), ..i });
    known.chain(link_outs()).collect()
}

pub fn get(ctx: &App, id: &str) -> Result<Arc<dyn Source>> {
    all(ctx).into_iter().find(|s| s.id() == id).ok_or_else(|| Error::not_found(format!("There is no content source called \"{id}\"")))
}

/// Keeps secrets in the keychain of the system. The app registers one at start-up with
/// `ctx.set_ext(SecretStore::new(get, set))`; without it, keys cannot be saved.
#[derive(Default, Clone)]
pub struct SecretStore {
    get: Option<SecretGet>,
    set: Option<SecretSet>,
}

type SecretGet = Arc<dyn Fn(&str) -> Result<Option<String>> + Send + Sync>;
type SecretSet = Arc<dyn Fn(&str, Option<&str>) -> Result<()> + Send + Sync>;

impl SecretStore {
    /// `get(name)` and `set(name, value)`, where no value deletes the secret.
    pub fn new(
        get: impl Fn(&str) -> Result<Option<String>> + Send + Sync + 'static,
        set: impl Fn(&str, Option<&str>) -> Result<()> + Send + Sync + 'static,
    ) -> Self {
        Self { get: Some(Arc::new(get)), set: Some(Arc::new(set)) }
    }

    pub fn read(&self, name: &str) -> Option<String> {
        let found = self.get.as_ref()?(name).unwrap_or_else(|e| {
            tracing::warn!("the keychain did not answer: {e}");
            None
        });
        found.filter(|s| !s.is_empty())
    }

    pub fn write(&self, name: &str, value: Option<&str>) -> Result<()> {
        match &self.set {
            Some(f) => f(name, value),
            None => Err(Error::unsupported("Keys cannot be stored safely here").hint("Set the key in the desktop app.")),
        }
    }
}

/// Sites that are only linked to, with the reason. See docs/research/content-sources.md.
pub fn link_outs() -> Vec<SourceInfo> {
    use ContentKind::*;
    let site = |id: &str, name: &str, website: &str, search: &str, kinds: &[ContentKind], reason: Text| SourceInfo {
        id: id.into(),
        name: name.into(),
        website: website.into(),
        status: SourceStatus::LinkOut,
        kinds: kinds.to_vec(),
        search_url: search.into(),
        reason: Some(reason),
        enabled: true,
        own_key: None,
        plugin: false,
    };
    vec![
        site(
            "planetminecraft",
            "Planet Minecraft",
            "https://www.planetminecraft.com",
            "https://www.planetminecraft.com/projects/?keywords={query}",
            &[World, Resourcepack, Datapack, Mod],
            text!("source.planetminecraft.reason", "It has no public API and blocks automated access."),
        ),
        site(
            "shaderlabs",
            "shaderLABS",
            "https://shaderlabs.org/wiki/Main_Page",
            "https://shaderlabs.org/wiki/Main_Page",
            &[Shaderpack],
            text!("source.shaderlabs.reason", "It is a wiki about shaders, not a place to download them."),
        ),
        site(
            "findmcserver",
            "Find Minecraft Servers",
            "https://findmcserver.com",
            "https://findmcserver.com/servers?searchTerm={query}",
            &[],
            text!("source.findmcserver.reason", "Its terms do not allow other apps to read its list."),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        let hosts = vec!["cdn.modrinth.com".to_string(), "127.0.0.1".into()];
        assert!(host_allowed("https://cdn.modrinth.com/x.jar", &hosts));
        assert!(host_allowed("http://127.0.0.1:8080/x.jar", &hosts));
        for bad in [
            "http://cdn.modrinth.com/x.jar",
            "https://cdn.modrinth.com.evil.org/x.jar",
            "https://cdn.modrinth.com@evil.org/x.jar",
            "https://user@cdn.modrinth.com/x.jar",
            "file:///etc/passwd",
            "nonsense",
        ] {
            assert!(!host_allowed(bad, &hosts), "{bad}");
        }
    }
}
