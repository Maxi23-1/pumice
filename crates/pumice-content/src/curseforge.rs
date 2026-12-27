//! CurseForge, through a public mirror of its API, or the official one with the user's own key.
//!
//! The mirror needs no key and answers the same questions. It is somebody else's favour and may be
//! gone tomorrow, so it gets little time and is left alone for a while when it fails. Files always come
//! from CurseForge's own servers. Answers are kept in memory only, a key goes to CurseForge's two hosts
//! and nowhere else, and files whose author switched off third-party downloads are never fetched.

use crate::curated;
use crate::model::*;
use crate::source::*;
use futures_util::future::{BoxFuture, try_join_all};
use parking_lot::Mutex;
use pumice_base::content::ContentKind;
use pumice_base::net::{Download, Turns};
use pumice_base::prelude::*;
use pumice_base::reqwest::{self, Client, Method, RequestBuilder, header, redirect};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use url::Url;

pub const ID: &str = "curseforge";
/// Name of the key in the keychain.
pub const SECRET: &str = "curseforge-api-key";
const API: &str = "https://api.curseforge.com";
const MIRROR: &str = "https://api.curse.tools";
const GAME: u32 = 432;
const TTL: Duration = Duration::from_secs(5 * 60);
/// The mirror usually answers in half a second. Questions about hundreds of files take longer.
const PATIENCE: Duration = Duration::from_secs(8);
const PATIENCE_BULK: Duration = Duration::from_secs(25);
/// After this many failures in a row nothing is asked for a while.
const STRIKES: u32 = 2;
const REST: Duration = Duration::from_secs(60);
/// Files from this size on are worth a question for their final address, which allows parts.
const BIG: u64 = 8 << 20;
const FILE_HOSTS: &[&str] = &["edge.forgecdn.net", "mediafilez.forgecdn.net", "mediafiles.forgecdn.net", "media.forgecdn.net"];

pub struct CurseForge;

#[derive(Default)]
struct Session {
    client: OnceLock<Client>,
    /// Outer option: asked the keychain already.
    key: Mutex<Option<Option<String>>>,
    /// For this session only, as the terms demand.
    answers: Mutex<HashMap<String, (Instant, Arc<str>)>>,
    asking: Turns<String>,
    breaker: Mutex<Breaker>,
}

/// Stops asking a service that does not answer.
#[derive(Default)]
struct Breaker {
    strikes: u32,
    until: Option<Instant>,
}

impl Breaker {
    fn open(&self) -> bool {
        self.until.is_some_and(|t| t > Instant::now())
    }

    fn note(&mut self, answered: bool) {
        if answered {
            *self = Self::default();
            return;
        }
        self.strikes += 1;
        if self.strikes >= STRIKES {
            // One question after the rest decides whether to go on.
            (self.strikes, self.until) = (STRIKES - 1, Some(Instant::now() + REST));
        }
    }
}

impl Session {
    /// Redirects are not followed: a client would send our key along to wherever they lead.
    fn client(&self) -> Result<&Client> {
        if let Some(c) = self.client.get() {
            return Ok(c);
        }
        let c = Client::builder()
            .user_agent(pumice_base::USER_AGENT)
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4))
            .pool_idle_timeout(Duration::from_secs(90))
            .timeout(Duration::from_secs(40))
            .build()?;
        Ok(self.client.get_or_init(|| c))
    }
}

/// The user's key, or the one this build came with.
fn key(ctx: &Ctx) -> Option<String> {
    let s = ctx.ext::<Session>();
    let mut cached = s.key.lock();
    let own = cached.get_or_insert_with(|| ctx.ext::<SecretStore>().read(SECRET)).clone();
    own.or_else(|| option_env!("PUMICE_CURSEFORGE_KEY").map(str::to_string)).filter(|k| !k.is_empty())
}

pub fn has_key(ctx: &Ctx) -> bool {
    key(ctx).is_some()
}

/// Save the user's own key in the keychain; an empty one removes it.
pub fn set_key(ctx: &Ctx, value: &str) -> Result<()> {
    let value = value.trim();
    if value.len() > 512 || !value.chars().all(|c| c.is_ascii_graphic()) {
        return Err(Error::invalid("That does not look like a CurseForge API key"));
    }
    ctx.ext::<SecretStore>().write(SECRET, (!value.is_empty()).then_some(value))?;
    let s = ctx.ext::<Session>();
    *s.key.lock() = None;
    s.answers.lock().clear();
    Ok(())
}

fn resting() -> Error {
    Error::network("CurseForge is not answering right now")
        .key("error.curseforge.resting")
        .hint("The other sources still work. Try again in a minute.")
}

fn refused() -> Error {
    Error::external("CurseForge does not give out this file at the moment")
        .key("error.curseforge.refused")
        .hint("Open its page and download it there, or look for the project on another site.")
}

/// The official API for people with a key, the mirror for everybody else.
fn request(ctx: &Ctx, method: Method, path: &str) -> Result<(bool, RequestBuilder)> {
    let client = ctx.ext::<Session>();
    let client = client.client()?;
    Ok(match key(ctx) {
        Some(k) => (true, with_key(client.request(method, format!("{API}{path}")), &k)?),
        None => (false, client.request(method, format!("{MIRROR}{path}"))),
    })
}

fn with_key(req: RequestBuilder, key: &str) -> Result<RequestBuilder> {
    let mut value =
        header::HeaderValue::from_str(key).map_err(|_| Error::invalid("The CurseForge API key has characters it cannot have"))?;
    value.set_sensitive(true);
    Ok(req.header("x-api-key", value))
}

async fn call(ctx: &Ctx, cache_key: String, own: bool, patience: Duration, req: RequestBuilder) -> Result<Arc<str>> {
    let session = ctx.ext::<Session>();
    let known = |k: &str| session.answers.lock().get(k).filter(|(at, _)| at.elapsed() < TTL).map(|(_, t)| t.clone());
    if let Some(text) = known(&cache_key) {
        return Ok(text);
    }
    let turn = session.asking.of(cache_key.clone());
    let _turn = turn.lock().await;
    if let Some(text) = known(&cache_key) {
        return Ok(text);
    }
    if session.breaker.lock().open() {
        return Err(resting());
    }
    let ask = async { Ok::<Arc<str>, Error>(ctx.net.send_attempts(req, 2).await?.text().await?.into()) };
    let answer = tokio::time::timeout(patience, ask).await.unwrap_or_else(|_| Err(resting()));
    let text = match answer {
        Ok(t) => t,
        Err(e) if e.code == ErrorCode::AuthRequired && own => {
            return Err(Error::auth("CurseForge did not accept the API key")
                .key("error.curseforge.badKey")
                .hint("Check the key in Settings, or remove it: it is not needed."));
        }
        Err(e) => {
            // "Not found" is an answer too. A mirror that refuses is as good as gone.
            let gone = matches!(e.code, ErrorCode::Network | ErrorCode::AuthRequired);
            session.breaker.lock().note(!gone);
            if gone {
                tracing::info!("CurseForge did not answer: {e}");
            }
            return Err(if gone { resting() } else { e });
        }
    };
    session.breaker.lock().note(true);
    let mut answers = session.answers.lock();
    if answers.len() >= 200 {
        answers.retain(|_, (at, _)| at.elapsed() < TTL);
        if answers.len() >= 200 {
            answers.clear();
        }
    }
    answers.insert(cache_key, (Instant::now(), text.clone()));
    Ok(text)
}

#[derive(Deserialize)]
struct Data<T> {
    data: T,
    #[serde(default)]
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    #[serde(default)]
    total_count: u64,
}

fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<Data<T>> {
    serde_json::from_str(text).ctx("Unexpected answer from CurseForge")
}

async fn get<T: serde::de::DeserializeOwned>(ctx: &Ctx, path: &str, params: &[(&str, String)]) -> Result<Data<T>> {
    let url = Url::parse_with_params(&format!("{API}{path}"), params)?;
    let path = &url[url::Position::BeforePath..];
    let (own, req) = request(ctx, Method::GET, path)?;
    read(&call(ctx, path.to_string(), own, PATIENCE, req).await?)
}

async fn post<T: serde::de::DeserializeOwned>(ctx: &Ctx, path: &str, body: Value) -> Result<Data<T>> {
    let (own, req) = request(ctx, Method::POST, path)?;
    read(&call(ctx, format!("{path} {body}"), own, PATIENCE_BULK, req.json(&body)).await?)
}

// ---------------------------------------------------------------- shapes

fn class_id(kind: ContentKind) -> u32 {
    match kind {
        ContentKind::Mod => 6,
        ContentKind::Modpack => 4471,
        ContentKind::Resourcepack => 12,
        ContentKind::Shaderpack => 6552,
        ContentKind::World => 17,
        ContentKind::Datapack => 6945,
        ContentKind::Plugin => 5,
    }
}

fn kind_of(class: u32) -> ContentKind {
    match class {
        4471 => ContentKind::Modpack,
        12 => ContentKind::Resourcepack,
        6552 => ContentKind::Shaderpack,
        17 => ContentKind::World,
        6945 => ContentKind::Datapack,
        5 => ContentKind::Plugin,
        _ => ContentKind::Mod,
    }
}

const LOADERS: &[(u32, &str, &str)] =
    &[(1, "forge", "Forge"), (3, "liteloader", "LiteLoader"), (4, "fabric", "Fabric"), (5, "quilt", "Quilt"), (6, "neoforge", "NeoForge")];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMod {
    id: u32,
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default, deserialize_with = "nullable")]
    links: RawLinks,
    #[serde(default, deserialize_with = "nullable")]
    summary: String,
    #[serde(default)]
    download_count: f64,
    #[serde(default)]
    thumbs_up_count: u64,
    #[serde(default)]
    class_id: Option<u32>,
    #[serde(default, deserialize_with = "nullable")]
    categories: Vec<RawCategory>,
    #[serde(default, deserialize_with = "nullable")]
    authors: Vec<RawAuthor>,
    #[serde(default)]
    logo: Option<RawImage>,
    #[serde(default, deserialize_with = "nullable")]
    screenshots: Vec<RawImage>,
    #[serde(default, deserialize_with = "nullable")]
    latest_files: Vec<RawFile>,
    #[serde(default, deserialize_with = "nullable")]
    latest_files_indexes: Vec<RawIndex>,
    #[serde(default, deserialize_with = "nullable")]
    date_created: String,
    #[serde(default, deserialize_with = "nullable")]
    date_modified: String,
    #[serde(default)]
    allow_mod_distribution: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawLinks {
    #[serde(default)]
    website_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    source_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCategory {
    id: u32,
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    slug: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    is_class: Option<bool>,
}

#[derive(Deserialize)]
struct RawAuthor {
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawImage {
    #[serde(default, deserialize_with = "nullable")]
    title: String,
    #[serde(default, deserialize_with = "nullable")]
    description: String,
    #[serde(default)]
    thumbnail_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    url: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct RawIndex {
    game_version: String,
    file_id: u32,
    #[serde(default)]
    release_type: u32,
    #[serde(default)]
    mod_loader: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    id: u32,
    mod_id: u32,
    #[serde(default, deserialize_with = "nullable")]
    display_name: String,
    file_name: String,
    #[serde(default)]
    release_type: u32,
    #[serde(default, deserialize_with = "nullable")]
    hashes: Vec<RawHash>,
    #[serde(default, deserialize_with = "nullable")]
    file_date: String,
    #[serde(default)]
    file_length: u64,
    #[serde(default)]
    download_count: f64,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    game_versions: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    dependencies: Vec<RawDependency>,
    #[serde(default)]
    file_fingerprint: Option<u32>,
}

#[derive(Deserialize)]
struct RawHash {
    value: String,
    algo: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDependency {
    mod_id: u32,
    relation_type: u32,
}

/// `1.21.1`, `26.4`, but not `Fabric`, `Client` or `Java 21`.
fn is_game_version(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_digit())
}

fn channel(release_type: u32) -> Channel {
    match release_type {
        2 => Channel::Beta,
        3 => Channel::Alpha,
        _ => Channel::Release,
    }
}

const PLUGIN_LOADERS: [&str; 3] = ["bukkit", "spigot", "paper"];

/// `owner` is the project of the file. One we cannot see is treated as closed.
fn version_of(f: RawFile, owner: Option<&RawMod>) -> Version {
    let site = owner.and_then(|m| m.links.website_url.as_deref());
    let allowed = owner.is_some_and(|m| m.allow_mod_distribution != Some(false));
    let (games, tags): (Vec<String>, Vec<String>) = f.game_versions.into_iter().partition(|v| is_game_version(v));
    let has = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    let hash = |algo| f.hashes.iter().find(|h| h.algo == algo).map(|h| h.value.to_ascii_lowercase());
    Version {
        provider: ID.into(),
        project_id: f.mod_id.to_string(),
        id: f.id.to_string(),
        name: if f.display_name.is_empty() { f.file_name.clone() } else { f.display_name.clone() },
        // CurseForge has no version numbers, only names.
        number: if f.display_name.is_empty() { f.file_name.clone() } else { f.display_name },
        channel: channel(f.release_type),
        published_at: parse_date(&f.file_date),
        downloads: f.download_count as u64,
        game_versions: games,
        environment: match (has("client"), has("server")) {
            (true, true) => Some(Environment::Both),
            (true, false) => Some(Environment::Client),
            (false, true) => Some(Environment::Server),
            _ => None,
        },
        loaders: if owner.is_some_and(|m| m.class_id == Some(class_id(ContentKind::Plugin))) {
            PLUGIN_LOADERS.map(String::from).to_vec()
        } else {
            LOADERS.iter().filter(|(_, id, _)| has(id)).map(|(_, id, _)| id.to_string()).collect()
        },
        files: vec![VersionFile {
            url: f.download_url.filter(|u| allowed && !u.is_empty()),
            name: f.file_name,
            size: f.file_length,
            primary: true,
            sha1: hash(1),
            sha256: None,
            sha512: None,
            fingerprint: f.file_fingerprint,
        }],
        dependencies: f
            .dependencies
            .into_iter()
            .filter_map(|d| {
                Some(Dependency {
                    kind: match d.relation_type {
                        1 | 6 => DepKind::Embedded,
                        2 | 4 => DepKind::Optional,
                        3 => DepKind::Required,
                        5 => DepKind::Incompatible,
                        _ => return None,
                    },
                    project_id: Some(d.mod_id.to_string()),
                    version_id: None,
                    name: None,
                    url: None,
                })
            })
            .collect(),
        changelog: None,
        url: site.map(|s| format!("{s}/files/{}", f.id)),
    }
}

fn hit(m: &RawMod) -> SearchHit {
    let kind = kind_of(m.class_id.unwrap_or(6));
    let categories: Vec<String> = m.categories.iter().filter(|c| c.is_class != Some(true)).map(|c| c.name.clone()).collect();
    let mut games: Vec<String> = Vec::new();
    let mut loaders: Vec<String> = Vec::new();
    for i in &m.latest_files_indexes {
        if is_game_version(&i.game_version) && !games.contains(&i.game_version) {
            games.push(i.game_version.clone());
        }
        if let Some((_, id, _)) = LOADERS.iter().find(|(n, ..)| Some(*n) == i.mod_loader)
            && !loaders.iter().any(|l| l == id)
        {
            loaders.push(id.to_string());
        }
    }
    if kind == ContentKind::Plugin {
        loaders = PLUGIN_LOADERS.map(String::from).to_vec();
    }
    let newest = m.latest_files.iter().max_by_key(|f| parse_date(&f.file_date));
    let slug = if m.slug.is_empty() { m.id.to_string() } else { m.slug.clone() };
    let impact = curated::impact_of(&slug, &categories);
    SearchHit {
        provider: ID.into(),
        project_id: m.id.to_string(),
        performance: impact.0,
        performance_max: impact.1,
        slug,
        kind,
        kinds: vec![kind],
        title: m.name.clone(),
        description: m.summary.clone(),
        author: m.authors.first().map(|a| a.name.clone()).unwrap_or_default(),
        icon_url: m
            .logo
            .as_ref()
            .map(|l| l.thumbnail_url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| l.url.clone()))
            .filter(|u| !u.is_empty()),
        banner_url: m.screenshots.first().map(|s| s.url.clone()).filter(|u| !u.is_empty()),
        color: None,
        categories,
        loaders,
        game_versions: games,
        downloads: m.download_count as u64,
        follows: m.thumbs_up_count,
        created_at: parse_date(&m.date_created),
        updated_at: parse_date(&m.date_modified),
        license: None,
        open_source: None,
        environment: None,
        url: m.links.website_url.clone(),
        source_url: m.links.source_url.clone().filter(|u| !u.is_empty()),
        downloadable: m.allow_mod_distribution != Some(false),
        latest_version: newest.map(|f| f.id.to_string()),
        size: newest.map(|f| f.file_length),
        required_dependencies: newest
            .map(|f| f.dependencies.iter().filter(|d| d.relation_type == 3).map(|d| d.mod_id.to_string()).collect()),
        also_on: vec![],
        installed: None,
    }
}

// ---------------------------------------------------------------- lookups for other crates

fn number(id: &str) -> Result<u32> {
    id.parse().map_err(|_| Error::invalid(format!("\"{id}\" is not a CurseForge id")))
}

async fn mods(ctx: &Ctx, ids: &[u32]) -> Result<Vec<RawMod>> {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for part in ids.chunks(500) {
        out.extend(post::<Vec<RawMod>>(ctx, "/v1/mods", json!({ "modIds": part })).await?.data);
    }
    Ok(out)
}

/// Turn raw files into versions, with each project's page and distribution setting.
async fn finish(ctx: &Ctx, files: Vec<RawFile>) -> Result<Vec<Version>> {
    let ids: Vec<u32> = files.iter().map(|f| f.mod_id).collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let owners: HashMap<u32, RawMod> = mods(ctx, &ids).await?.into_iter().map(|m| (m.id, m)).collect();
    Ok(files
        .into_iter()
        .map(|f| {
            let owner = owners.get(&f.mod_id);
            version_of(f, owner)
        })
        .collect())
}

/// Files by file id, for modpacks. Unknown ids are left out. Check `files[0].url`: it is null when
/// the author does not allow downloads here.
pub async fn files(ctx: &Ctx, file_ids: &[u32]) -> Result<Vec<Version>> {
    let mut raw = Vec::new();
    for part in file_ids.chunks(500) {
        raw.extend(post::<Vec<RawFile>>(ctx, "/v1/mods/files", json!({ "fileIds": part })).await?.data);
    }
    finish(ctx, raw).await
}

pub async fn version(ctx: &Ctx, _project: &str, file: &str) -> Result<Version> {
    files(ctx, &[number(file)?]).await?.pop().ctx("CurseForge does not have this file any more")
}

pub async fn projects(ctx: &Ctx, ids: &[String]) -> Result<Vec<SearchHit>> {
    let ids = ids.iter().map(|i| number(i)).collect::<Result<Vec<_>>>()?;
    Ok(mods(ctx, &ids).await?.iter().map(hit).collect())
}

/// The project with this name in its address. Two sections may use the same name.
pub async fn by_slug(ctx: &Ctx, slug: &str, kind: Option<ContentKind>) -> Result<SearchHit> {
    find_slug(ctx, slug, kind).await.map(|m| hit(&m))
}

async fn find_slug(ctx: &Ctx, slug: &str, kind: Option<ContentKind>) -> Result<RawMod> {
    let mut params = vec![("gameId", GAME.to_string()), ("slug", slug.to_string())];
    params.extend(kind.map(|k| ("classId", class_id(k).to_string())));
    let mut found: Vec<RawMod> = get(ctx, "/v1/mods/search", &params).await?.data;
    // Mods first when nobody said which section.
    found.sort_by_key(|m| m.class_id != Some(6));
    found.into_iter().next().ok_or_else(|| Error::not_found("CurseForge has no project with that name"))
}

/// Accepts an id or a slug.
pub async fn project(ctx: &Ctx, id: &str) -> Result<Project> {
    let text =
        |id: u32| async move { get::<String>(ctx, &format!("/v1/mods/{id}/description"), &[]).await.map(|d| d.data).unwrap_or_default() };
    let (m, body): (RawMod, String) = match number(id) {
        Ok(n) => {
            let path = format!("/v1/mods/{n}");
            let (m, body) = tokio::join!(get::<RawMod>(ctx, &path, &[]), text(n));
            (m?.data, body)
        }
        Err(_) => {
            let m = find_slug(ctx, id, None).await?;
            let body = text(m.id).await;
            (m, body)
        }
    };
    let mut links = Vec::new();
    for (kind, label, link) in [
        ("website", "CurseForge", &m.links.website_url),
        ("source", "Source code", &m.links.source_url),
        ("issues", "Issues", &m.links.issues_url),
        ("wiki", "Wiki", &m.links.wiki_url),
    ] {
        if let Some(url) = link.clone().filter(|u| !u.is_empty()) {
            links.push(Link { kind: kind.into(), label: label.into(), url });
        }
    }
    Ok(Project {
        hit: hit(&m),
        body,
        body_format: BodyFormat::Html,
        gallery: m
            .screenshots
            .iter()
            .filter(|s| !s.url.is_empty())
            .map(|s| GalleryImage {
                url: s.thumbnail_url.clone().filter(|u| !u.is_empty()).unwrap_or_else(|| s.url.clone()),
                full_url: s.url.clone(),
                title: s.title.clone(),
                description: s.description.clone(),
                featured: false,
            })
            .collect(),
        links,
        license_name: None,
        license_url: None,
        team: m
            .authors
            .iter()
            .map(|a| Member { name: a.name.clone(), role: String::new(), avatar_url: None, url: a.url.clone().filter(|u| !u.is_empty()) })
            .collect(),
    })
}

/// Files by fingerprint, see [`murmur2`].
pub async fn by_fingerprint(ctx: &Ctx, prints: &[u32]) -> Result<HashMap<u32, Version>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Matches {
        #[serde(default, deserialize_with = "nullable")]
        exact_matches: Vec<Match>,
    }
    #[derive(Deserialize)]
    struct Match {
        file: RawFile,
    }
    let mut raw = Vec::new();
    for part in prints.chunks(500) {
        let m: Data<Matches> = post(ctx, &format!("/v1/fingerprints/{GAME}"), json!({ "fingerprints": part })).await?;
        raw.extend(m.data.exact_matches.into_iter().map(|m| m.file));
    }
    let found = finish(ctx, raw).await?;
    Ok(found.into_iter().filter_map(|v| Some((v.primary()?.fingerprint?, v))).collect())
}

/// The main file. The destination is only a file name: set `dest` before fetching. When the author
/// does not allow it the address is empty; check `version.files` first. Pass the result through
/// [`resolve`] so that the key is only sent to CurseForge.
pub fn download(v: &Version) -> Download {
    download_of(v).unwrap_or_else(|_| Download::new("", fsx::sanitize_filename(&v.name)))
}

/// `edge.forgecdn.net` may want a key and refuses to send parts, the host it redirects to does the
/// opposite. So a key goes to the first only, and big files are fetched from the second.
pub async fn resolve(ctx: &Ctx, mut d: Download) -> Result<Download> {
    let key = key(ctx);
    if key.is_none() && d.size.is_some_and(|s| s < BIG) {
        return Ok(d);
    }
    let hosts: Vec<String> = FILE_HOSTS.iter().map(|s| s.to_string()).collect();
    for u in &mut d.urls {
        let Ok(parsed) = Url::parse(u) else { continue };
        if parsed.host_str() != Some("edge.forgecdn.net") || parsed.scheme() != "https" {
            continue;
        }
        let session = ctx.ext::<Session>();
        let req = session.client()?.get(u.as_str());
        let req = if let Some(k) = &key { with_key(req, k)? } else { req };
        let r = req.send().await?;
        let status = r.status();
        if status.is_redirection() {
            let next = r.headers().get(header::LOCATION).and_then(|l| l.to_str().ok()).ctx("CurseForge sent an empty redirect")?;
            let next: String = parsed.join(next)?.into();
            if !host_allowed(&next, &hosts) {
                return Err(Error::denied("CurseForge pointed to a file on another site"));
            }
            *u = next;
        } else if matches!(status, reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN) {
            return Err(refused());
        }
    }
    Ok(d)
}

/// CurseForge's fingerprint: 32-bit MurmurHash2, seed 1, over the bytes that are not white space.
pub fn murmur2(bytes: &[u8]) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let keep = |b: &u8| !matches!(b, 9 | 10 | 13 | 32);
    let len = bytes.iter().filter(|b| keep(b)).count() as u32;
    let mut h = 1 ^ len;
    let mut word = 0u32;
    let mut n = 0;
    for b in bytes.iter().filter(|b| keep(b)) {
        word |= (*b as u32) << (8 * n);
        n += 1;
        if n == 4 {
            let mut k = word.wrapping_mul(M);
            k ^= k >> 24;
            h = h.wrapping_mul(M) ^ k.wrapping_mul(M);
            (word, n) = (0, 0);
        }
    }
    if n > 0 {
        h = (h ^ word).wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

/// Categories people pick on Modrinth, and what they are called here.
const SAME_CATEGORY: &[(&str, &str)] = &[
    ("adventure", "adventure-rpg"),
    ("decoration", "cosmetic"),
    ("equipment", "armor-weapons-tools"),
    ("food", "mc-food"),
    ("library", "library-api"),
    ("management", "server-utility"),
    ("mobs", "world-mobs"),
    ("optimization", "performance"),
    ("utility", "utility-qol"),
    ("worldgen", "world-gen"),
];

/// The local name of a category known by its Modrinth name.
pub fn category_name(want: &str) -> &str {
    SAME_CATEGORY.iter().find(|(a, _)| *a == want).map_or(want, |(_, b)| b)
}

impl Source for CurseForge {
    fn id(&self) -> &str {
        ID
    }

    fn info(&self, ctx: &Ctx) -> SourceInfo {
        use ContentKind::*;
        SourceInfo {
            id: ID.into(),
            name: "CurseForge".into(),
            website: "https://www.curseforge.com/minecraft".into(),
            status: SourceStatus::Ready,
            kinds: vec![Mod, Modpack, Resourcepack, Shaderpack, World, Datapack, Plugin],
            reason: None,
            enabled: true,
            own_key: Some(has_key(ctx)),
            plugin: false,
            game: None,
        }
    }

    fn download_hosts(&self) -> Vec<String> {
        FILE_HOSTS.iter().map(|s| s.to_string()).collect()
    }

    fn search<'a>(&'a self, ctx: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            let mut applied = Vec::new();
            let mut params = vec![
                ("gameId", GAME.to_string()),
                ("classId", class_id(q.kind).to_string()),
                ("index", q.offset.to_string()),
                ("pageSize", q.limit.clamp(1, 50).to_string()),
                ("sortOrder", "desc".into()),
                (
                    "sortField",
                    match q.sort {
                        SortBy::Relevance | SortBy::Follows => "2",
                        SortBy::Downloads => "6",
                        SortBy::Newest => "11",
                        SortBy::Updated => "3",
                    }
                    .into(),
                ),
            ];
            if !q.text.is_empty() {
                params.push(("searchFilter", q.text.clone()));
            }
            if (1..=4).contains(&q.game_versions.len()) {
                params.push(("gameVersions", serde_json::to_string(&q.game_versions)?));
                applied.push(Filter::GameVersions);
            }
            let loaders: Vec<&str> = LOADERS.iter().filter(|(_, id, _)| q.loaders.iter().any(|l| l == id)).map(|(_, _, n)| *n).collect();
            // The loader filter only works together with a game version.
            if !loaders.is_empty() && loaders.len() == q.loaders.len() && applied.contains(&Filter::GameVersions) {
                params.push(("modLoaderTypes", format!("[{}]", loaders.join(","))));
                applied.push(Filter::Loaders);
            }
            if !q.categories.is_empty() {
                let known = categories(ctx, q.kind).await?;
                let mut ids = Vec::new();
                for want in &q.categories {
                    let alias = category_name(want);
                    let named = |n: &str| known.iter().find(|c| squash(&c.slug) == squash(n) || squash(&c.name) == squash(n));
                    // The sections have categories of their own: adventure maps are not adventure mods.
                    match known.iter().find(|c| c.id.to_string() == *want).or_else(|| named(alias)).or_else(|| named(want)) {
                        Some(c) => ids.push(c.id),
                        None => {
                            let note = text!("content.search.noSuchCategory", "CurseForge has no category called {name}.", name = want);
                            return Ok(SearchPage { applied: q.active(), note: Some(note), ..Default::default() });
                        }
                    }
                }
                // Several ids mean "any of these" there; narrow with the first and check the rest here.
                params.push(("categoryId", ids[0].to_string()));
                if ids.len() == 1 {
                    applied.push(Filter::Categories);
                }
            }
            let page: Data<Vec<RawMod>> = get(ctx, "/v1/mods/search", &params).await?;
            // Paging stops at 10,000.
            let total = page.pagination.map_or(0, |p| p.total_count.min(10_000));
            Ok(SearchPage { hits: page.data.iter().map(hit).collect(), total, applied, note: None })
        })
    }

    fn project<'a>(&'a self, ctx: &'a Ctx, id: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(project(ctx, id))
    }

    fn cards<'a>(&'a self, ctx: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(projects(ctx, ids))
    }

    fn versions<'a>(&'a self, ctx: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let id = number(project)?;
            const PAGE: u64 = 50;
            // One request per game version when they are given, otherwise the last 200 files.
            let games: Vec<Option<&String>> =
                if q.game_versions.is_empty() { vec![None] } else { q.game_versions.iter().map(Some).collect() };
            // Only when there is one: Quilt runs Fabric mods too, and old files for Forge have no tag.
            let loader = match &q.loaders[..] {
                [one] if one != "forge" => LOADERS.iter().find(|(_, id, _)| id == one).map(|(n, ..)| n.to_string()),
                _ => None,
            };
            let loader = &loader;
            let page = |g: Option<&String>, n: u64| {
                let mut params = vec![("pageSize", PAGE.to_string()), ("index", (n * PAGE).to_string())];
                // It only works together with a game version.
                params.extend(loader.clone().filter(|_| g.is_some()).map(|l| ("modLoaderType", l)));
                params.extend(g.map(|g| ("gameVersion", g.clone())));
                async move { get::<Vec<RawFile>>(ctx, &format!("/v1/mods/{id}/files"), &params).await }
            };
            let page = &page;
            let lists = try_join_all(games.into_iter().map(|g| async move {
                let first = page(g, 0).await?;
                let pages = first.pagination.map_or(1, |p| p.total_count.div_ceil(PAGE)).min(4);
                let rest = try_join_all((1..pages).map(|n| page(g, n))).await?;
                Ok::<_, Error>(first.data.into_iter().chain(rest.into_iter().flat_map(|p| p.data)).collect::<Vec<_>>())
            }));
            // `finish` needs the project too. Asking now saves waiting for it afterwards.
            let ids = [id];
            let (lists, owner) = tokio::join!(lists, mods(ctx, &ids));
            owner?;
            let mut raw: Vec<RawFile> = lists?.into_iter().flatten().collect();
            raw.sort_by_key(|f| std::cmp::Reverse(f.id));
            raw.dedup_by_key(|f| f.id);
            let mut out = finish(ctx, raw).await?;
            // Files without any loader tag predate the tags and are for Forge.
            let old_forge = q.loaders.iter().any(|l| l == "forge");
            out.retain(|v| q.accepts(v) || (old_forge && v.loaders.is_empty()));
            out.sort_by_key(|v| std::cmp::Reverse(v.published_at));
            Ok(out)
        })
    }

    fn exact<'a>(&'a self, ctx: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move { files(ctx, &ids.iter().map(|(_, f)| number(f)).collect::<Result<Vec<_>>>()?).await })
    }

    fn changelog<'a>(&'a self, ctx: &'a Ctx, project: &'a str, version: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let path = format!("/v1/mods/{}/files/{}/changelog", number(project)?, number(version)?);
            Ok(get::<String>(ctx, &path, &[]).await?.data)
        })
    }

    fn categories<'a>(&'a self, ctx: &'a Ctx, kind: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async move {
            let mut out: Vec<Category> = categories(ctx, kind)
                .await?
                .into_iter()
                .map(|c| {
                    // Maps of all sites share one row of types, so theirs go by name and not by number.
                    let id = if kind == ContentKind::World { c.name.to_lowercase().replace(' ', "-") } else { c.id.to_string() };
                    (id, c)
                })
                .map(|(id, c)| Category { provider: ID.into(), id, name: c.name, group: "categories".into(), icon: c.icon_url })
                .collect();
            out.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(out)
        })
    }

    fn identify<'a>(&'a self, ctx: &'a Ctx, files: &'a [LocalFile]) -> BoxFuture<'a, Result<HashMap<String, Version>>> {
        Box::pin(async move {
            if files.is_empty() {
                return Ok(HashMap::new());
            }
            let list = files.to_vec();
            let prints: Vec<(u32, String)> = fsx::blocking(move || {
                Ok(list.iter().filter_map(|f| Some((murmur2(&std::fs::read(&f.disk).ok()?), f.sha1.clone()))).collect())
            })
            .await?;
            let found = by_fingerprint(ctx, &prints.iter().map(|(p, _)| *p).collect::<Vec<_>>()).await?;
            // 32 bits collide now and then; the SHA-1 settles it.
            Ok(prints
                .into_iter()
                .filter_map(|(p, sha1)| {
                    let v = found.get(&p)?;
                    let same = v.primary()?.sha1.as_ref().is_none_or(|s| s.eq_ignore_ascii_case(&sha1));
                    same.then(|| (sha1, v.clone()))
                })
                .collect())
        })
    }

    fn updates<'a>(&'a self, ctx: &'a Ctx, items: &'a [UpdateQuery]) -> BoxFuture<'a, Result<Vec<Option<Version>>>> {
        Box::pin(async move {
            let mut out = vec![None; items.len()];
            let ids: Vec<u32> = items.iter().filter_map(|i| i.origin.as_ref()?.0.parse().ok()).collect();
            if ids.is_empty() {
                return Ok(out);
            }
            let known: HashMap<String, RawMod> = mods(ctx, &ids).await?.into_iter().map(|m| (m.id.to_string(), m)).collect();
            let mut wanted: Vec<(usize, u32)> = Vec::new();
            for (n, i) in items.iter().enumerate() {
                let Some((project, version)) = &i.origin else { continue };
                let (Some(m), Ok(now)) = (known.get(project), version.parse::<u32>()) else { continue };
                if let Some(id) = newest_index(&m.latest_files_indexes, i).filter(|id| *id > now) {
                    wanted.push((n, id));
                }
            }
            let found: HashMap<String, Version> =
                files(ctx, &wanted.iter().map(|(_, f)| *f).collect::<Vec<_>>()).await?.into_iter().map(|v| (v.id.clone(), v)).collect();
            for (n, id) in wanted {
                out[n] = found.get(&id.to_string()).cloned();
            }
            Ok(out)
        })
    }

    fn prepare<'a>(&'a self, ctx: &'a Ctx, v: &'a Version) -> BoxFuture<'a, Result<Download>> {
        Box::pin(async move { resolve(ctx, download_of(v)?).await })
    }
}

/// The newest file listed for the right game version and loader, releases first.
fn newest_index(list: &[RawIndex], q: &UpdateQuery) -> Option<u32> {
    let loader = |i: &RawIndex| match i.mod_loader {
        Some(n) if n != 0 => LOADERS.iter().any(|(x, id, _)| *x == n && q.filter.loaders.iter().any(|l| l == id)),
        _ => true,
    };
    list.iter()
        .filter(|i| q.filter.game_versions.is_empty() || q.filter.game_versions.contains(&i.game_version))
        .filter(|i| q.filter.loaders.is_empty() || loader(i))
        .min_by_key(|i| (channel(i.release_type), std::cmp::Reverse(i.file_id)))
        .map(|i| i.file_id)
}

async fn categories(ctx: &Ctx, kind: ContentKind) -> Result<Vec<RawCategory>> {
    let params = [("gameId", GAME.to_string()), ("classId", class_id(kind).to_string())];
    let mut list = get::<Vec<RawCategory>>(ctx, "/v1/categories", &params).await?.data;
    list.retain(|c| c.is_class != Some(true));
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight from the description in docs/research/content-sources.md.
    fn reference(bytes: &[u8]) -> u32 {
        let d: Vec<u8> = bytes.iter().copied().filter(|b| ![9, 10, 13, 32].contains(b)).collect();
        let m = 0x5bd1e995u32;
        let mut h = 1 ^ d.len() as u32;
        let (words, tail) = d.as_chunks::<4>();
        for w in words {
            let mut k = u32::from_le_bytes(*w).wrapping_mul(m);
            k ^= k >> 24;
            h = h.wrapping_mul(m) ^ k.wrapping_mul(m);
        }
        if !tail.is_empty() {
            for (i, b) in tail.iter().enumerate() {
                h ^= (*b as u32) << (8 * i);
            }
            h = h.wrapping_mul(m);
        }
        h ^= h >> 13;
        h = h.wrapping_mul(m);
        h ^ h >> 15
    }

    #[test]
    fn murmur_matches_the_description() {
        for n in 0..70 {
            let data: Vec<u8> = (0..n).map(|i| (i * 7 + n) as u8).collect();
            assert_eq!(murmur2(&data), reference(&data), "{n} bytes");
        }
        assert_eq!(murmur2(b"a b\tc\r\nd"), murmur2(b"abcd"), "white space does not count");
    }

    #[test]
    fn reads_files() {
        let raw = |url: Value| -> RawFile {
            serde_json::from_value(json!({"id":3040523,"modId":238222,"displayName":"jei.jar","fileName":"jei_1.jar","releaseType":2,
                "hashes":[{"value":"3045E844","algo":1},{"value":"1d","algo":2}],"fileLength":653211,"downloadUrl":url,"fileFingerprint":3089143260u32,
                "gameVersions":["1.21","Client","1.21.1","NeoForge","Server"],"dependencies":[{"modId":5,"relationType":3},{"modId":6,"relationType":5}]}))
            .unwrap()
        };
        let owner = |allowed: Value, class: u32| -> RawMod {
            serde_json::from_value(json!({"id":238222,"name":"JEI","classId":class,"allowModDistribution":allowed,
                "links":{"websiteUrl":"https://www.curseforge.com/minecraft/mc-mods/jei"}}))
            .unwrap()
        };
        let good = || raw(json!("https://edge.forgecdn.net/x"));
        let v = version_of(good(), Some(&owner(Value::Null, 6)));
        assert_eq!(v.game_versions, ["1.21", "1.21.1"]);
        assert_eq!(v.loaders, ["neoforge"]);
        assert_eq!((v.channel, v.environment), (Channel::Beta, Some(Environment::Both)));
        assert_eq!(v.primary().unwrap().sha1.as_deref(), Some("3045e844"));
        assert_eq!(v.url.as_deref(), Some("https://www.curseforge.com/minecraft/mc-mods/jei/files/3040523"));
        assert_eq!(v.dependencies.iter().map(|d| d.kind).collect::<Vec<_>>(), [DepKind::Required, DepKind::Incompatible]);
        // Blocked when either sign says so.
        let (open, closed) = (owner(json!(true), 6), owner(json!(false), 6));
        assert_eq!(version_of(good(), Some(&owner(json!(true), 5))).loaders, PLUGIN_LOADERS);
        for v in [version_of(raw(Value::Null), Some(&open)), version_of(good(), Some(&closed)), version_of(good(), None)] {
            assert_eq!(download_of(&v).unwrap_err().code, ErrorCode::Unsupported);
        }
    }

    #[test]
    fn picks_the_newest_index() {
        let i = |g: &str, id, rt, l| RawIndex { game_version: g.into(), file_id: id, release_type: rt, mod_loader: l };
        let list = [i("1.20.1", 9, 2, Some(1)), i("1.20.1", 7, 1, Some(1)), i("1.20.1", 8, 1, Some(4)), i("1.21", 99, 1, Some(1))];
        let q = UpdateQuery {
            sha1: String::new(),
            kind: ContentKind::Mod,
            origin: None,
            filter: VersionQuery { game_versions: vec!["1.20.1".into()], loaders: vec!["forge".into()] },
        };
        assert_eq!(newest_index(&list, &q), Some(7));
    }

    #[test]
    fn a_service_that_fails_gets_a_rest() {
        let mut b = Breaker::default();
        b.note(false);
        assert!(!b.open(), "once can happen");
        b.note(false);
        assert!(b.open());
        b.until = Some(Instant::now());
        assert!(!b.open());
        b.note(false);
        assert!(b.open(), "after the rest, one failure is enough");
        b.note(true);
        b.note(false);
        assert!(!b.open());
    }

    #[tokio::test]
    async fn key_is_stored_and_never_guessed() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        assert!(set_key(&ctx, "abc").is_err(), "no keychain, no saving");
        if option_env!("PUMICE_CURSEFORGE_KEY").is_none() {
            assert_eq!(CurseForge.info(&ctx).own_key, Some(false));
        }
        let saved = Arc::new(Mutex::new(None::<String>));
        let (a, b) = (saved.clone(), saved.clone());
        ctx.set_ext(SecretStore::new(
            move |_| Ok(a.lock().clone()),
            move |_, v| {
                *b.lock() = v.map(str::to_string);
                Ok(())
            },
        ));
        set_key(&ctx, " abc ").unwrap();
        assert_eq!(saved.lock().as_deref(), Some("abc"));
        let i = CurseForge.info(&ctx);
        assert_eq!((i.status, i.own_key), (SourceStatus::Ready, Some(true)));
        assert!(set_key(&ctx, "two words").is_err());
        set_key(&ctx, "").unwrap();
        assert!(saved.lock().is_none());
    }
}
