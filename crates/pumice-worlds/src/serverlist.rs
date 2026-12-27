//! `serverlist.*`: public servers from directories whose terms allow it.
//!
//! Only sources checked in docs/research/content-sources.md are here. Each one is asked for one
//! page, only when the user searches, and always credited.

mod lunar;
mod same;

use crate::servers::Address;
use crate::worlds::backup::settings;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared, join_all, select_all};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use pumice_base::reqwest::Url;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(60);
/// Sources that answer this shortly after the first one are shown together with it.
const TOGETHER: Duration = Duration::from_millis(150);

/// Regions used by the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServerRegion {
    UsEast,
    UsWest,
    Europe,
    Asia,
    Australia,
    SouthAmerica,
    MiddleEast,
    Russia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ServerSort {
    /// Best match for the text, or the source's own ranking.
    #[default]
    Relevance,
    Players,
    Newest,
    /// Votes or followers, whichever the source has.
    Popular,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerQuery {
    pub text: String,
    /// Any of these game versions.
    pub versions: Vec<String>,
    /// All of these tags. See `serverlist.sources` for the known ones.
    pub tags: Vec<String>,
    pub exclude_tags: Vec<String>,
    pub region: Option<ServerRegion>,
    /// ISO 639-1 code such as `es`.
    pub language: Option<String>,
    pub min_players: Option<u32>,
    pub max_players: Option<u32>,
    /// Percent. Servers whose source does not publish uptime are kept.
    pub min_uptime: Option<f32>,
    /// True for servers that need mods, false for the ones that do not.
    pub modded: Option<bool>,
    /// Include servers that are down. Defaults to false.
    pub offline: bool,
    /// Include servers that accept players without a Minecraft account. Defaults to false.
    pub cracked: bool,
    pub sort: ServerSort,
    /// Only these sources. Empty for all that are enabled.
    pub sources: Vec<String>,
    /// From 0.
    pub page: u32,
    /// Per source, at most 25. Defaults to 20.
    pub limit: Option<u32>,
    /// Do not wait for every source: answer as soon as one that is not in this list has. Ask again
    /// with the sources received so far while `pending` is not empty. Null waits for all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub have: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ListedServer {
    /// Unique across sources.
    pub id: String,
    pub name: String,
    pub address: String,
    /// Other addresses of the same server.
    pub aliases: Vec<String>,
    pub description: String,
    /// Game versions the owner declares.
    pub versions: Vec<String>,
    /// What the server answered to a ping, for example `Paper 26.3`.
    pub version_name: Option<String>,
    pub tags: Vec<String>,
    /// Null when unknown.
    pub online: Option<bool>,
    pub players: Option<i64>,
    pub max_players: Option<i64>,
    /// Percent.
    pub uptime: Option<f32>,
    pub votes: Option<u64>,
    pub followers: Option<u64>,
    pub country: Option<String>,
    pub region: Option<String>,
    pub languages: Vec<String>,
    pub motd: Option<String>,
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub website: Option<String>,
    /// Null when the source does not say.
    pub modded: Option<bool>,
    /// Modpack to install before joining.
    pub pack: Option<ServerPack>,
    /// Version the owner recommends for joining.
    pub recommended_version: Option<String>,
    /// When the numbers were measured.
    pub checked_at: Option<i64>,
    /// Source id. The first one wins when several list the same server.
    pub source: String,
    /// Page of the server at the source. Show it: it is the credit the sources ask for.
    pub source_url: String,
    /// Other sources that list the same server.
    pub also_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerPack {
    /// Content provider, for example `modrinth`.
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerSource {
    pub id: String,
    pub name: String,
    pub website: String,
    /// Why Pumice may use it.
    pub terms: String,
    pub terms_url: String,
    pub enabled: bool,
    /// Filters it applies itself. The others are applied to the page it returns, so that page may
    /// come out short.
    pub filters: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SourceReport {
    pub source: String,
    /// Matches at the source, before merging.
    pub total: u64,
    pub error: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ServerSearch {
    pub servers: Vec<ListedServer>,
    /// One entry per source asked. A failing source does not stop the others.
    pub sources: Vec<SourceReport>,
    /// Sources that have not answered yet. Only with `have`.
    pub pending: Vec<String>,
    /// Some source has another page.
    pub more: bool,
}

pub struct ProviderPage {
    pub total: u64,
    pub servers: Vec<ListedServer>,
}

type Page<'a> = Pin<Box<dyn Future<Output = Result<ProviderPage>> + Send + 'a>>;

/// A public server directory.
pub trait Provider: Send + Sync {
    /// Everything but `enabled`.
    fn describe(&self) -> ServerSource;
    fn search<'a>(&'a self, ctx: &'a App, q: &'a ServerQuery) -> Page<'a>;
}

pub fn providers() -> [Box<dyn Provider>; 3] {
    [Box::new(Modrinth), Box::new(NewMinecraftServers), Box::new(lunar::Lunar)]
}

fn limit(q: &ServerQuery) -> u32 {
    q.limit.unwrap_or(20).clamp(1, 25)
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Only https: these end up in the UI.
fn link(v: &Value) -> Option<String> {
    text(v).filter(|u| u.starts_with("https://"))
}

fn when(v: &Value) -> Option<i64> {
    Some(pumice_base::chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok()?.timestamp_millis())
}

/// Values go into a filter expression, so nothing but plain identifiers may pass.
fn word(s: &str) -> Result<&str> {
    let ok = !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if ok { Ok(s) } else { Err(Error::invalid(format!("\"{s}\" cannot be used as a filter"))) }
}

/// Modrinth server projects. Addresses only exist in the experimental v3 API, so everything is
/// read leniently and an unexpected answer is just a failing source.
struct Modrinth;

const MODRINTH_TAGS: &[&str] = &[
    "adventure-mode",
    "anarchy",
    "battle-royale",
    "bedwars",
    "bosses",
    "classes",
    "competitive",
    "creative-mode",
    "creator-community",
    "crossplay",
    "custom-content",
    "dungeons",
    "economy",
    "factions",
    "gens",
    "hardcore-mode",
    "keep-inventory",
    "kitpvp",
    "lifesteal",
    "media",
    "microgames",
    "minigames",
    "mmo",
    "network",
    "offline-mode",
    "oneblock",
    "op",
    "parkour",
    "personal-worlds",
    "plots",
    "pokemon",
    "prison",
    "pve",
    "pvp",
    "questing",
    "racing",
    "recording-smp",
    "roleplay",
    "rpg",
    "skyblock",
    "smp",
    "social",
    "survival-mode",
    "teams",
    "technical",
    "towns",
    "vanilla-like",
    "whitelisted",
    "world-resets",
];

/// The sources name some things differently.
const TAG_ALIASES: &[(&str, &str)] = &[
    ("survival-mode", "survival"),
    ("creative-mode", "creative"),
    ("hardcore-mode", "hardcore"),
    ("battle-royale", "battleroyale"),
    ("towns", "towny"),
    ("vanilla-like", "vanilla"),
    ("pokemon", "cobblemon"),
    ("crossplay", "cross-play"),
];

impl Modrinth {
    fn filter(q: &ServerQuery) -> Result<String> {
        const PING: &str = "minecraft_java_server.ping.data";
        let mut f = vec!["project_types = minecraft_java_server".to_string()];
        if !q.offline {
            f.push(format!("{PING} EXISTS"));
        }
        if !q.versions.is_empty() {
            let v = q.versions.iter().map(|v| word(v)).collect::<Result<Vec<_>>>()?.join(", ");
            f.push(format!("(game_versions IN [{v}] OR minecraft_java_server.content.supported_game_versions IN [{v}])"));
        }
        for t in &q.tags {
            let t = word(t)?;
            let own = TAG_ALIASES.iter().find(|(_, other)| *other == t).map_or(t, |(own, _)| own);
            f.push(format!("categories IN [{own}]"));
        }
        let mut without = q.exclude_tags.iter().map(|t| word(t)).collect::<Result<Vec<_>>>()?;
        if !q.cracked {
            without.push("offline-mode");
        }
        if !without.is_empty() {
            f.push(format!("categories NOT IN [{}]", without.join(", ")));
        }
        if let Some(r) = q.region {
            f.push(format!("minecraft_server.region IN [{}]", serde_json::to_value(r)?.as_str().unwrap_or_default()));
        }
        if let Some(l) = &q.language {
            f.push(format!("minecraft_server.languages IN [{}]", word(l)?));
        }
        if let Some(n) = q.min_players {
            f.push(format!("{PING}.players_online >= {n}"));
        }
        if let Some(n) = q.max_players {
            f.push(format!("{PING}.players_online <= {n}"));
        }
        if let Some(m) = q.modded {
            f.push(format!("minecraft_java_server.content.kind = {}", if m { "modpack" } else { "vanilla" }));
        }
        Ok(f.join(" AND "))
    }

    fn parse(v: &Value) -> ProviderPage {
        let hits = v["hits"].as_array().map(Vec::as_slice).unwrap_or_default();
        ProviderPage { total: v["total_hits"].as_u64().unwrap_or(0), servers: hits.iter().filter_map(Self::server).collect() }
    }

    fn server(h: &Value) -> Option<ListedServer> {
        let java = &h["minecraft_java_server"];
        let (content, ping) = (&java["content"], &java["ping"]["data"]);
        let id = text(&h["project_id"])?;
        let slug = text(&h["slug"]).unwrap_or_else(|| id.clone());
        let modded = match content["kind"].as_str() {
            Some("modpack") => Some(true),
            Some("vanilla") => Some(false),
            _ => None,
        };
        let mut versions = strings(&content["supported_game_versions"]);
        if versions.is_empty() {
            versions = strings(&h["game_versions"]);
        }
        Some(ListedServer {
            id: format!("modrinth:{id}"),
            name: text(&h["name"])?,
            address: text(&java["address"])?,
            description: text(&h["summary"]).unwrap_or_default(),
            versions,
            version_name: text(&ping["version_name"]),
            tags: strings(&h["categories"]),
            online: Some(ping.is_object()),
            players: ping["players_online"].as_i64(),
            max_players: ping["players_max"].as_i64(),
            followers: h["follows"].as_u64(),
            country: text(&h["minecraft_server"]["country"]),
            region: text(&h["minecraft_server"]["region"]),
            languages: strings(&h["minecraft_server"]["languages"]),
            motd: text(&ping["description"]).map(|d| crate::servers::Motd::from_legacy(&d).plain),
            icon: link(&h["icon_url"]),
            banner: link(&h["featured_gallery"]).or_else(|| link(&h["gallery"][0])),
            pack: text(&content["project_id"]).zip(text(&content["version_id"])).map(|(project_id, version_id)| ServerPack {
                provider: "modrinth".into(),
                project_id,
                version_id,
                name: text(&content["project_name"]),
            }),
            modded,
            recommended_version: text(&content["recommended_game_version"]),
            checked_at: when(&java["ping"]["when"]),
            source: "modrinth".into(),
            source_url: format!("https://modrinth.com/server/{slug}"),
            ..Default::default()
        })
    }
}

impl Provider for Modrinth {
    fn describe(&self) -> ServerSource {
        ServerSource {
            id: "modrinth".into(),
            name: "Modrinth".into(),
            website: "https://modrinth.com/discover/servers".into(),
            terms: "Public API. Its terms allow use in applications.".into(),
            terms_url: "https://modrinth.com/legal/terms".into(),
            enabled: true,
            filters: [
                "text",
                "versions",
                "tags",
                "excludeTags",
                "region",
                "language",
                "minPlayers",
                "maxPlayers",
                "modded",
                "offline",
                "cracked",
            ]
            .map(String::from)
            .to_vec(),
            tags: MODRINTH_TAGS.iter().map(|t| t.to_string()).collect(),
        }
    }

    fn search<'a>(&'a self, ctx: &'a App, q: &'a ServerQuery) -> Page<'a> {
        Box::pin(async move {
            let index = match q.sort {
                ServerSort::Relevance => "relevance",
                ServerSort::Players => "minecraft_java_server.ping.data.players_online",
                ServerSort::Newest => "date_created",
                ServerSort::Popular => "follows",
            };
            let n = limit(q);
            let url = Url::parse_with_params(
                "https://api.modrinth.com/v3/search",
                [
                    ("query", q.text.trim()),
                    ("new_filters", &Self::filter(q)?),
                    ("index", index),
                    ("offset", &(q.page.min(1000) * n).to_string()),
                    ("limit", &n.to_string()),
                ],
            )?;
            Ok(Self::parse(&ctx.net.get_json_cached::<Value>(url.as_str(), FRESH).await?))
        })
    }
}

/// newminecraftservers.net. Its terms allow the documented API and forbid bulk copying.
struct NewMinecraftServers;

const NMS_MODES: &[&str] = &[
    "survival",
    "pvp",
    "economy",
    "vanilla",
    "smp",
    "skyblock",
    "roleplay",
    "towny",
    "anarchy",
    "factions",
    "creative",
    "kitpvp",
    "parkour",
    "lifesteal",
    "minigames",
    "bedwars",
    "prison",
    "modded",
    "rpg",
    "earth",
    "oneblock",
    "cobblemon",
    "pixelmon",
    "tycoon",
    "medieval",
    "hungergames",
    "skywars",
    "hardcore",
    "rlcraft",
    "manhunt",
    "zombie",
    "practice",
    "uhc",
    "crystalpvp",
    "buildbattle",
    "battleroyale",
    "ctf",
    "hcf",
];

impl NewMinecraftServers {
    /// `None` when a filter asks for something this source knows nothing about.
    fn url(q: &ServerQuery) -> Result<Option<Url>> {
        if q.region.is_some() || q.language.is_some() {
            return Ok(None);
        }
        let mut p: Vec<(&str, String)> =
            vec![("edition", "java".into()), ("page", (q.page + 1).min(100).to_string()), ("limit", limit(q).to_string())];
        if !q.offline {
            p.push(("outcome", "online".into()));
        }
        let text: String = q.text.trim().chars().take(160).collect();
        let sort = match q.sort {
            ServerSort::Relevance if !text.is_empty() => "relevance",
            ServerSort::Relevance | ServerSort::Players => "ranked",
            ServerSort::Newest => "newest",
            ServerSort::Popular => "votes",
        };
        p.push(("sort", sort.into()));
        if !text.is_empty() {
            p.push(("q", text));
        }
        // It takes one mode; the rest is checked on the results.
        let mode = q.tags.iter().map(|t| Self::own_tag(t)).find(|t| NMS_MODES.contains(t));
        match (mode, q.modded) {
            (Some(m), _) => p.push(("mode", m.to_string())),
            (None, Some(true)) => p.push(("mode", "modded".into())),
            _ => {}
        }
        Ok(Some(Url::parse_with_params("https://newminecraftservers.net/api/v1/servers", p)?))
    }

    fn own_tag(t: &str) -> &str {
        TAG_ALIASES.iter().find(|(m, _)| *m == t).map_or(t, |(_, own)| own)
    }

    fn parse(v: &Value) -> ProviderPage {
        let d = &v["data"];
        let items = d["items"].as_array().map(Vec::as_slice).unwrap_or_default();
        ProviderPage { total: d["total"].as_u64().unwrap_or(0), servers: items.iter().filter_map(Self::server).collect() }
    }

    fn server(h: &Value) -> Option<ListedServer> {
        let conn = &h["primaryConnection"];
        if conn["edition"].as_str() != Some("java") {
            return None;
        }
        let (ping, class) = (&conn["latest"], &h["classification"]);
        let host = text(&conn["host"])?;
        let port = conn["port"].as_u64().unwrap_or(25565);
        let mut tags = strings(&class["genreIds"]);
        tags.extend(strings(&class["tags"]));
        if class["cracked"].as_bool() == Some(true) {
            tags.push("offline-mode".into());
        }
        if class["crossplay"].as_bool() == Some(true) {
            tags.push("crossplay".into());
        }
        // Use one vocabulary for all sources.
        for t in &mut tags {
            if let Some((own, _)) = TAG_ALIASES.iter().find(|(_, other)| other == t) {
                *t = (*own).to_string();
            }
        }
        tags.sort();
        tags.dedup();
        Some(ListedServer {
            id: format!("newminecraftservers:{}", text(&h["id"])?),
            name: text(&h["name"])?,
            address: if port == 25565 { host } else { format!("{host}:{port}") },
            description: text(&h["shortDescription"]).unwrap_or_default(),
            version_name: text(&ping["versionName"]),
            modded: tags.iter().any(|t| t == "modded").then_some(true),
            tags,
            online: match ping["outcome"].as_str() {
                Some("online") => Some(true),
                Some("offline") => Some(false),
                _ => None,
            },
            players: ping["playersOnline"].as_i64(),
            max_players: ping["playersMax"].as_i64(),
            votes: h["votes"]["total"].as_u64(),
            country: text(&h["country"]),
            motd: text(&ping["motdPlain"]),
            icon: link(&h["media"]["iconUrl"]),
            banner: link(&h["media"]["bannerUrl"]),
            checked_at: when(&ping["observedAt"]),
            source: "newminecraftservers".into(),
            source_url: format!("https://newminecraftservers.net/server/{}", text(&h["slug"])?),
            ..Default::default()
        })
    }
}

impl Provider for NewMinecraftServers {
    fn describe(&self) -> ServerSource {
        ServerSource {
            id: "newminecraftservers".into(),
            name: "NewMinecraftServers".into(),
            website: "https://newminecraftservers.net".into(),
            terms: "Public API, allowed for lookups by its terms. Copying the whole list is not.".into(),
            terms_url: "https://newminecraftservers.net/terms".into(),
            enabled: true,
            filters: ["text", "tags", "offline"].map(String::from).to_vec(),
            tags: NMS_MODES.iter().map(|t| TAG_ALIASES.iter().find(|(_, o)| o == t).map_or(*t, |(own, _)| own).to_string()).collect(),
        }
    }

    fn search<'a>(&'a self, ctx: &'a App, q: &'a ServerQuery) -> Page<'a> {
        Box::pin(async move {
            let Some(url) = Self::url(q)? else { return Ok(ProviderPage { total: 0, servers: vec![] }) };
            Ok(Self::parse(&ctx.net.get_json_cached::<Value>(url.as_str(), FRESH).await?))
        })
    }
}

/// Apply every filter again, for sources that cannot do it themselves.
fn matches(s: &ListedServer, q: &ServerQuery) -> bool {
    let has = |t: &String| {
        let own = TAG_ALIASES.iter().find(|(_, o)| o == t).map_or(t.as_str(), |(own, _)| own);
        s.tags.iter().any(|x| x == t || x == own)
    };
    // "Paper 26.3" runs 26.3; "Velocity 1.7.2-26.4.1" accepts from the first to the last.
    let version = |v: &String| {
        s.versions.contains(v)
            || s.versions.is_empty()
                && s.version_name.as_deref().is_some_and(|n| n.split(|c: char| !c.is_ascii_alphanumeric() && c != '.').any(|w| w == v))
    };
    (q.offline || s.online != Some(false))
        && (q.cracked || !s.tags.iter().any(|t| t == "offline-mode"))
        && q.tags.iter().all(has)
        && !q.exclude_tags.iter().any(has)
        && (q.versions.is_empty() || q.versions.iter().any(version))
        && q.min_players.is_none_or(|n| s.players.is_some_and(|p| p >= n.into()))
        && q.max_players.is_none_or(|n| s.players.is_some_and(|p| p <= n.into()))
        && q.min_uptime.is_none_or(|n| s.uptime.is_none_or(|u| u >= n))
        && q.modded.is_none_or(|m| s.modded.unwrap_or(false) == m)
}

/// Join pages of several sources. The same server is listed once, and the copies fill its gaps.
/// `groups` tells which addresses lead to one place, see [`same::groups`].
fn merge(pages: Vec<Vec<ListedServer>>, extra: &[ListedServer], groups: &HashMap<String, String>, q: &ServerQuery) -> Vec<ListedServer> {
    let keys = |s: &ListedServer| -> Vec<String> { same::addresses(s).into_iter().map(|a| groups.get(&a).cloned().unwrap_or(a)).collect() };
    let mut out: Vec<ListedServer> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut lanes: Vec<_> = pages.into_iter().map(|p| p.into_iter()).collect();
    // Take turns, so that "relevance" keeps the order of each source without favouring one.
    loop {
        let round: Vec<_> = lanes.iter_mut().filter_map(Iterator::next).collect();
        if round.is_empty() {
            break;
        }
        for s in round {
            if Address::parse(&s.address).is_err() || !matches(&s, q) {
                continue;
            }
            let keys = keys(&s);
            let at = keys.iter().find_map(|k| seen.get(k).copied()).unwrap_or(out.len());
            for k in keys {
                seen.entry(k).or_insert(at);
            }
            match out.get_mut(at) {
                Some(first) => absorb(first, s),
                None => out.push(s),
            }
        }
    }
    for s in extra {
        if let Some(i) = keys(s).iter().find_map(|k| seen.get(k)) {
            absorb(&mut out[*i], s.clone());
        }
    }
    match q.sort {
        ServerSort::Players => out.sort_by_key(|s| std::cmp::Reverse(s.players.unwrap_or(-1))),
        ServerSort::Popular => out.sort_by_key(|s| std::cmp::Reverse(s.votes.max(s.followers))),
        ServerSort::Relevance | ServerSort::Newest => {}
    }
    out
}

fn absorb(a: &mut ListedServer, b: ListedServer) {
    if a.source == b.source {
        return;
    }
    if !a.also_on.contains(&b.source) {
        a.also_on.push(b.source);
    }
    let own = same::addresses(a);
    let other = std::iter::once(b.address).chain(b.aliases);
    a.aliases.extend(other.filter(|x| Address::parse(x).is_ok_and(|x| !own.contains(&x.public()))));
    macro_rules! fill {
        ($($f:ident),*) => { $(if a.$f.is_none() { a.$f = b.$f; })* };
    }
    fill!(
        version_name,
        players,
        max_players,
        uptime,
        votes,
        followers,
        country,
        region,
        motd,
        icon,
        banner,
        website,
        modded,
        recommended_version
    );
    if a.description.is_empty() {
        a.description = b.description;
    }
    if a.versions.is_empty() {
        a.versions = b.versions;
    }
    if a.languages.is_empty() {
        a.languages = b.languages;
    }
    for t in b.tags {
        if !a.tags.contains(&t) {
            a.tags.push(t);
        }
    }
}

pub fn sources(ctx: &App) -> Vec<ServerSource> {
    let off = settings(ctx).disabled_server_sources;
    providers()
        .iter()
        .map(|p| {
            let mut s = p.describe();
            s.enabled = !off.contains(&s.id);
            s
        })
        .collect()
}

type Answer = Shared<BoxFuture<'static, Result<Arc<ProviderPage>>>>;

/// Answers of the last minute and questions still on their way, so that asking again for the rest of a
/// search does not start anything twice.
#[derive(Default)]
struct Answers(Mutex<HashMap<String, (Instant, Answer)>>);

fn ask(ctx: &Ctx, provider: Box<dyn Provider>, id: &str, q: &ServerQuery) -> Answer {
    let q = ServerQuery { have: None, sources: vec![], ..q.clone() };
    let key = format!("{id} {}", serde_json::to_string(&q).unwrap_or_default());
    let answers = ctx.ext::<Answers>();
    let mut map = answers.0.lock();
    // A failure is worth another try.
    map.retain(|_, (at, a)| at.elapsed() < FRESH && !matches!(a.peek(), Some(Err(_))));
    if let Some((_, a)) = map.get(&key) {
        return a.clone();
    }
    let ctx = ctx.clone();
    // A task of its own goes on when nobody is waiting for it.
    let work = tokio::spawn(async move { provider.search(&ctx, &q).await.map(Arc::new) });
    let answer = async move { work.await.unwrap_or_else(|_| Err(Error::internal("A server list stopped unexpectedly"))) }.boxed().shared();
    map.insert(key, (Instant::now(), answer.clone()));
    answer
}

pub async fn search(ctx: &Ctx, q: &ServerQuery) -> Result<ServerSearch> {
    let enabled = sources(ctx);
    if let Some(bad) = q.sources.iter().find(|id| !enabled.iter().any(|s| s.id == **id)) {
        return Err(Error::not_found(format!("There is no server list called \"{bad}\"")));
    }
    // Asking for a source by name also works when it is switched off for normal searches.
    let picked: Vec<(String, Answer)> = providers()
        .into_iter()
        .zip(enabled)
        .filter(|(_, s)| if q.sources.is_empty() { s.enabled } else { q.sources.contains(&s.id) })
        .map(|(p, s)| (s.id.clone(), ask(ctx, p, &s.id, q)))
        .collect();
    let Some(have) = &q.have else {
        join_all(picked.iter().map(|(_, a)| a.clone())).await;
        return finish(ctx, q, picked).await;
    };
    let new: Vec<Answer> = picked.iter().filter(|(id, _)| !have.contains(id)).map(|(_, a)| a.clone()).collect();
    if !new.is_empty() {
        let (_, _, rest) = select_all(new).await;
        let _ = tokio::time::timeout(TOGETHER, join_all(rest)).await;
    }
    finish(ctx, q, picked).await
}

/// Put together what has arrived.
async fn finish(ctx: &Ctx, q: &ServerQuery, picked: Vec<(String, Answer)>) -> Result<ServerSearch> {
    let (mut reports, mut pages, mut pending, mut more) = (vec![], vec![], vec![], false);
    for (id, answer) in picked {
        let (total, error) = match answer.peek() {
            Some(Ok(page)) => {
                more |= u64::from(q.page + 1) * u64::from(limit(q)) < page.total;
                pages.push(page.servers.clone());
                (page.total, None)
            }
            Some(Err(e)) => {
                tracing::warn!("server list {id} failed: {e}");
                (0, Some(e.clone()))
            }
            None => {
                pending.push(id);
                continue;
            }
        };
        reports.push(SourceReport { source: id, total, error });
    }
    // With nothing to show, the reason matters more than an empty list.
    if pending.is_empty() && !reports.is_empty() && reports.iter().all(|r| r.error.is_some()) {
        return Err(reports.swap_remove(0).error.unwrap_or_else(|| Error::network("The server lists did not answer")));
    }
    // A list that is known completely has more to tell about servers of the others.
    let mut extra: Vec<ListedServer> = vec![];
    let asked = |id: &str| q.sources.is_empty() || q.sources.iter().any(|s| s == id);
    if let Some(all) = lunar::known(ctx).filter(|_| asked("lunarclient") && sources(ctx).iter().any(|s| s.id == "lunarclient" && s.enabled))
    {
        let clues: std::collections::HashSet<String> =
            pages.iter().flatten().filter(|s| s.source != "lunarclient").flat_map(same::clues).collect();
        extra.extend(all.iter().map(|e| &e.server).filter(|s| same::clues(s).iter().any(|c| clues.contains(c))).cloned());
    }
    // The first results are not held up by slow name servers.
    let within = Duration::from_millis(if pending.is_empty() { 1500 } else { 300 });
    let groups = {
        let all: Vec<&ListedServer> = pages.iter().flatten().chain(&extra).collect();
        same::groups(ctx, &all, within).await
    };
    Ok(ServerSearch { servers: merge(pages, &extra, &groups, q), sources: reports, pending, more })
}

pub fn register(r: &mut Registry) {
    r.add(
        "serverlist.sources",
        Scope::ServersRead,
        "Public server lists in use, with their terms, filters and tags.",
        |ctx, _: NoParams| async move { Ok(sources(&ctx)) },
    );
    r.add(
        "serverlist.search",
        Scope::ServersRead,
        "Search public servers in every enabled list. A server that several of them list comes once.",
        |ctx, q: ServerQuery| async move { search(&ctx, &q).await },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modrinth() -> Value {
        json!({"total_hits": 40, "hits": [
            {"project_id": "OgcNPs6n", "slug": "aero-server", "name": "Aero SMP", "summary": "Create", "categories": ["neoforge", "smp"],
             "follows": 149, "icon_url": "https://cdn.modrinth.com/a.webp", "game_versions": ["1.21.1"],
             "minecraft_server": {"country": null, "region": "europe", "languages": ["en"]},
             "minecraft_java_server": {"address": "Play.AeroSMP.com",
               "content": {"kind": "modpack", "version_id": "qUx", "project_id": "OgcNPs6n", "project_name": "Aero SMP"},
               "ping": {"when": "2026-12-27T07:34:01Z", "data": {"version_name": "Gate 26.2", "description": "", "players_online": 19, "players_max": 500}}}},
            {"project_id": "x", "name": "Vanilla one", "categories": ["pvp"],
             "minecraft_java_server": {"address": "v.example:25567", "content": {"kind": "vanilla", "supported_game_versions": ["26.3"], "recommended_game_version": "26.3"}, "ping": null}},
            {"garbage": true}
        ]})
    }

    fn nms() -> Value {
        json!({"data": {"total": 2, "items": [
            {"id": "server_1", "slug": "aero", "name": "Aero", "shortDescription": "x", "country": "US",
             "classification": {"genreIds": ["smp", "survival"], "tags": [], "cracked": false},
             "primaryConnection": {"edition": "java", "host": "play.aerosmp.com", "port": 25565,
               "latest": {"outcome": "online", "playersOnline": 18, "playersMax": 500, "versionName": "Paper 26.3"}},
             "votes": {"total": 50}},
            {"id": "server_2", "slug": "crack", "name": "Cracked", "classification": {"genreIds": ["smp"], "cracked": true},
             "primaryConnection": {"edition": "java", "host": "c.example", "port": 25570, "latest": {"outcome": "online", "playersOnline": 5, "versionName": "Paper 26.3"}}},
            {"id": "server_3", "slug": "b", "name": "Bedrock", "primaryConnection": {"edition": "bedrock", "host": "b.example"}}
        ]}})
    }

    #[test]
    fn parse_and_merge() {
        let (a, b) = (Modrinth::parse(&modrinth()), NewMinecraftServers::parse(&nms()));
        assert_eq!((a.servers.len(), b.servers.len(), a.total), (2, 2, 40));
        assert_eq!(a.servers[0].pack.as_ref().unwrap().version_id, "qUx");
        assert_eq!((a.servers[1].online, a.servers[1].modded), (Some(false), Some(false)));
        let all = || vec![a.servers.clone(), b.servers.clone()];

        let m = merge(all(), &[], &HashMap::new(), &ServerQuery::default());
        assert_eq!(m.len(), 1, "offline and cracked servers are left out: {m:?}");
        assert_eq!(
            (m[0].also_on.as_slice(), m[0].votes, m[0].country.as_deref()),
            (&["newminecraftservers".to_string()][..], Some(50), Some("US"))
        );
        assert!(m[0].tags.contains(&"survival-mode".to_string()));

        // Another address of the same server, and what a complete list knows about it.
        let twin = ListedServer { address: "aerosmp.com".into(), source: "x".into(), languages: vec!["es".into()], ..Default::default() };
        let groups = HashMap::from(["aerosmp.com", "play.aerosmp.com"].map(|a| (a.to_string(), "aerosmp.com".to_string())));
        let m = merge(all(), std::slice::from_ref(&twin), &groups, &ServerQuery::default());
        assert_eq!((m.len(), m[0].aliases.as_slice(), m[0].also_on.len()), (1, &["aerosmp.com".to_string()][..], 2));
        let m = merge(vec![vec![twin.clone()], a.servers.clone()], &[], &groups, &ServerQuery::default());
        assert_eq!((m.len(), m[0].name.as_str()), (1, ""));
        let m = merge(all(), &[twin], &HashMap::new(), &ServerQuery::default());
        assert_eq!(m[0].also_on.len(), 1, "nothing says that they are the same");

        let q = ServerQuery { offline: true, cracked: true, sort: ServerSort::Players, ..Default::default() };
        let names: Vec<_> = merge(all(), &[], &HashMap::new(), &q).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Aero SMP", "Cracked", "Vanilla one"]);
        let q = ServerQuery { versions: vec!["26.3".into()], cracked: true, offline: true, max_players: Some(10), ..Default::default() };
        assert_eq!(merge(all(), &[], &HashMap::new(), &q).len(), 1);
    }

    #[test]
    fn lunar_list() {
        let v = json!([
            {"id": "hy", "name": "Hypixel", "description": "d", "localizedDescriptions": {"es-ES": "El grande"}, "addresses": ["hypixel.net", "hypixel.io"],
             "primaryAddress": "mc.hypixel.net", "minecraftVersions": ["1.8.9", "1.21.1"], "regions": ["NA", "EU"], "primaryRegion": "NA",
             "languages": ["en", "es-EN"], "gameTypes": ["Minigames", "Casual"], "website": "http://hypixel.net", "enriched": true, "images": {"logo-128": "https://a/b.png"}},
            {"id": "x", "name": "Cracked one", "addresses": ["c.example"], "offline": true, "gameTypes": ["Survival"], "description": "like hypixel"},
            {"id": "gone", "name": "Gone", "addresses": ["g.example"], "inactive": true},
            {"id": "broken"}
        ]);
        let list = lunar::parse(&v, "es");
        assert_eq!(list.len(), 2);
        let s = &list[0].server;
        assert_eq!((s.description.as_str(), s.region.as_deref(), s.website.as_deref()), ("El grande", Some("north_america"), None));
        assert_eq!((s.aliases.len(), s.tags.as_slice()), (2, &["minigames".to_string()][..]));
        let find = |q: ServerQuery| lunar::pick(&list, &q, 1).into_iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(find(ServerQuery::default()), ["Hypixel"]);
        assert_eq!(find(ServerQuery { cracked: true, text: "hypixel".into(), ..Default::default() }), ["Hypixel", "Cracked one"]);
        assert_eq!(
            find(ServerQuery {
                region: Some(ServerRegion::UsWest),
                language: Some("es".into()),
                versions: vec!["1.8.9".into()],
                ..Default::default()
            }),
            ["Hypixel"]
        );
        assert!(find(ServerQuery { region: Some(ServerRegion::Asia), ..Default::default() }).is_empty());
        assert!(find(ServerQuery { tags: vec!["survival".into()], ..Default::default() }).is_empty());
    }

    #[test]
    fn queries() {
        let q = ServerQuery {
            versions: vec!["1.21.1".into()],
            tags: vec!["survival".into()],
            region: Some(ServerRegion::SouthAmerica),
            min_players: Some(5),
            ..Default::default()
        };
        let f = Modrinth::filter(&q).unwrap();
        assert!(f.starts_with("project_types = minecraft_java_server AND "));
        for part in [
            "IN [survival-mode]",
            "NOT IN [offline-mode]",
            "region IN [south_america]",
            "players_online >= 5",
            "supported_game_versions IN [1.21.1]",
        ] {
            assert!(f.contains(part), "{part} in {f}");
        }
        assert!(Modrinth::filter(&ServerQuery { tags: vec!["a] OR x".into()], ..Default::default() }).is_err());
        assert!(NewMinecraftServers::url(&q).unwrap().is_none());
        let q = ServerQuery { text: "sky & block".into(), tags: vec!["towns".into()], ..Default::default() };
        let u = NewMinecraftServers::url(&q).unwrap().unwrap();
        assert_eq!(u.query().unwrap(), "edition=java&page=1&limit=20&outcome=online&sort=relevance&q=sky+%26+block&mode=towny");
    }

    #[tokio::test]
    async fn sources_can_be_switched_off() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        ctx.settings.patch(&json!({"modules": {"worlds": {"disabledServerSources": ["modrinth"]}}})).unwrap();
        let s = sources(&ctx);
        assert_eq!((s[0].enabled, s[1].enabled), (false, true));
        let q = ServerQuery { sources: vec!["nope".into()], ..Default::default() };
        assert!(search(&ctx, &q).await.is_err());
    }

    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_search() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        for q in [
            ServerQuery::default(),
            ServerQuery {
                text: "smp".into(),
                sort: ServerSort::Players,
                tags: vec!["economy".into()],
                min_players: Some(1),
                ..Default::default()
            },
            ServerQuery {
                region: Some(ServerRegion::Europe),
                versions: vec!["1.21.1".into()],
                modded: Some(true),
                language: Some("en".into()),
                max_players: Some(500),
                ..Default::default()
            },
        ] {
            let r = search(&ctx, &q).await.unwrap();
            assert!(r.sources.iter().all(|s| s.error.is_none()), "{:?}", r.sources);
            assert!(!r.servers.is_empty(), "{q:?}");
        }
        // Piece by piece, and nobody twice.
        let (mut have, start) = (vec![], Instant::now());
        loop {
            let r = search(&ctx, &ServerQuery { text: "hypixel".into(), have: Some(have.clone()), ..Default::default() }).await.unwrap();
            let names: Vec<_> = r.servers.iter().map(|s| (&s.name, &s.address, &s.source, &s.also_on, s.players)).collect();
            eprintln!("{:?} pending {:?} {names:?}", start.elapsed(), r.pending);
            have = r.sources.iter().map(|s| s.source.clone()).collect();
            if r.pending.is_empty() {
                let known = r.servers.iter().filter(|s| same::addresses(s).iter().any(|a| a == "mc.hypixel.net")).count();
                assert_eq!(known, 1);
                break;
            }
        }
        let t = Instant::now();
        let r = search(&ctx, &ServerQuery::default()).await.unwrap();
        let shared: Vec<_> =
            r.servers.iter().filter(|s| !s.also_on.is_empty()).map(|s| (&s.name, &s.address, &s.aliases, &s.also_on)).collect();
        eprintln!("{} servers, shared {shared:#?} in {:?}", r.servers.len(), t.elapsed());
    }
}
