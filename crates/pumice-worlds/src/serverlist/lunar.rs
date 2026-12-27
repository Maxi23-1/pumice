//! ServerMappings, the open server directory of Lunar Client. It is one file with every server and
//! without live numbers, so filters are applied here and the servers on a page are pinged.

use super::*;
use crate::servers;
use futures_util::StreamExt;
use parking_lot::Mutex;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

const URL: &str = "https://servermappings.lunarclientcdn.com/servers.json";
/// The list changes a few times a week.
const KEEP: Duration = Duration::from_secs(6 * 3600);
/// A page does not wait for the slowest server. Healthy ones answer in a few hundred milliseconds.
const PING_WITHIN: Duration = Duration::from_millis(2000);
/// A whole page at once, or the slow ones would add up.
const PINGS: usize = 25;

/// Its game types in the words of the other sources. The ones left out say nothing useful.
const GAME_TYPES: &[(&str, &str)] = &[
    ("PvP", "pvp"),
    ("Survival", "survival-mode"),
    ("Minigames", "minigames"),
    ("Skyblock", "skyblock"),
    ("Prison", "prison"),
    ("PvE", "pve"),
    ("Practice", "practice"),
    ("Factions", "factions"),
    ("Competitive", "competitive"),
    ("UHC", "uhc"),
    ("Creative", "creative-mode"),
    ("KitPvP", "kitpvp"),
    ("Roleplay", "roleplay"),
    ("Adventure", "adventure-mode"),
    ("Parkour", "parkour"),
    ("HCF", "hcf"),
    ("Crystal PvP", "crystalpvp"),
    ("BoxPvP", "pvp"),
    ("Soup PvP", "pvp"),
    ("Lifesteal", "lifesteal"),
    ("Hardcore", "hardcore-mode"),
    ("Anarchy", "anarchy"),
    ("OneBlock", "oneblock"),
    ("Tycoon", "tycoon"),
    ("Vanilla", "vanilla-like"),
    ("MMORPG", "mmo"),
    ("Towny", "towns"),
    ("Cobblemon", "pokemon"),
    ("Earth", "earth"),
    ("Modded", "modded"),
];

pub struct Lunar;

pub struct Entry {
    pub server: ListedServer,
    regions: Vec<String>,
    /// The people who keep the list checked that the data is complete.
    enriched: bool,
}

#[derive(Default)]
struct Loaded(Mutex<Option<(Instant, Arc<Vec<Entry>>)>>);

/// The list if it was already read. Never waits.
pub fn known(ctx: &App) -> Option<Arc<Vec<Entry>>> {
    ctx.ext::<Loaded>().0.lock().as_ref().map(|(_, l)| l.clone())
}

async fn list(ctx: &App) -> Result<Arc<Vec<Entry>>> {
    let loaded = ctx.ext::<Loaded>();
    if let Some((_, l)) = loaded.0.lock().as_ref().filter(|(at, _)| at.elapsed() < KEEP) {
        return Ok(l.clone());
    }
    let language = ctx.settings.get().language.clone();
    let l = Arc::new(parse(&ctx.net.get_json_cached::<Value>(URL, KEEP).await?, &language));
    *loaded.0.lock() = Some((Instant::now(), l.clone()));
    Ok(l)
}

pub fn parse(v: &Value, language: &str) -> Vec<Entry> {
    v.as_array().into_iter().flatten().filter(|s| s["inactive"] != true).filter_map(|s| entry(s, language)).collect()
}

fn entry(s: &Value, language: &str) -> Option<Entry> {
    let id = text(&s["id"])?;
    let addresses = strings(&s["addresses"]);
    let address = text(&s["primaryAddress"]).or_else(|| addresses.first().cloned())?;
    let mut tags: Vec<String> = strings(&s["gameTypes"])
        .iter()
        .filter_map(|g| GAME_TYPES.iter().find(|(theirs, _)| theirs == g).map(|(_, own)| (*own).to_string()))
        .collect();
    // They mean "without a Minecraft account".
    if s["offline"] == true {
        tags.push("offline-mode".into());
    }
    if s["crossplay"] == true {
        tags.push("crossplay".into());
    }
    tags.sort();
    tags.dedup();
    let short = language.get(..2).unwrap_or("en");
    let translated = s["localizedDescriptions"].as_object().and_then(|m| m.iter().find(|(l, _)| l.starts_with(short)));
    let mut languages: Vec<String> = strings(&s["languages"]).iter().filter_map(|l| l.get(..2).map(str::to_string)).collect();
    languages.dedup();
    let region = match s["primaryRegion"].as_str().unwrap_or_default() {
        "NA" => Some("north_america"),
        "SA" => Some("south_america"),
        "EU" => Some("europe"),
        "AS" => Some("asia"),
        "OC" => Some("australia"),
        "AF" => Some("africa"),
        _ => None,
    };
    let modded = tags.iter().any(|t| t == "modded") || s["modpack"]["required"] == true;
    Some(Entry {
        regions: strings(&s["regions"]),
        enriched: s["enriched"] == true,
        server: ListedServer {
            id: format!("lunarclient:{id}"),
            name: text(&s["name"])?,
            aliases: addresses.into_iter().filter(|a| !a.eq_ignore_ascii_case(&address)).collect(),
            address,
            description: translated.and_then(|(_, d)| text(d)).or_else(|| text(&s["description"])).unwrap_or_default(),
            versions: strings(&s["minecraftVersions"]),
            recommended_version: text(&s["primaryMinecraftVersion"]),
            tags,
            region: region.map(str::to_string),
            languages,
            icon: link(&s["images"]["logo-128"]),
            banner: link(&s["images"]["background-480"]),
            website: link(&s["website"]),
            modded: modded.then_some(true),
            source: "lunarclient".into(),
            source_url: format!("https://github.com/LunarClient/ServerMappings/tree/master/servers/{id}"),
            ..Default::default()
        },
    })
}

/// Servers that pass the filters that need no ping, best first.
pub fn pick<'a>(list: &'a [Entry], q: &ServerQuery, week: i64) -> Vec<&'a ListedServer> {
    let region: &[&str] = match q.region {
        None => &[],
        // It does not tell the two coasts apart.
        Some(ServerRegion::UsEast | ServerRegion::UsWest) => &["NA"],
        Some(ServerRegion::Europe) => &["EU"],
        Some(ServerRegion::Asia) => &["AS"],
        Some(ServerRegion::Australia) => &["OC"],
        Some(ServerRegion::SouthAmerica) => &["SA"],
        Some(ServerRegion::MiddleEast | ServerRegion::Russia) => return vec![],
    };
    let still = ServerQuery { min_players: None, max_players: None, ..q.clone() };
    let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
    let whole = words.join(" ");
    let mut found: Vec<_> = list
        .iter()
        .filter(|e| region.is_empty() || e.regions.iter().any(|r| region.contains(&r.as_str())))
        .filter(|e| q.language.as_ref().is_none_or(|l| e.server.languages.contains(l)))
        .filter(|e| matches(&e.server, &still))
        .filter_map(|e| {
            let s = &e.server;
            let name = s.name.to_lowercase();
            let rank = if whole.is_empty() || name == whole {
                0
            } else if name.starts_with(&whole) {
                1
            } else {
                let hosts = format!("{} {}", s.address, s.aliases.join(" ")).to_lowercase();
                if name.contains(&whole) || hosts.contains(&whole) {
                    2
                } else {
                    let all = format!("{name} {hosts} {}", s.description.to_lowercase());
                    words.iter().all(|w| all.contains(w)).then_some(3)?
                }
            };
            // There is no ranking in the data, so everybody gets a turn at the top.
            let mut h = DefaultHasher::new();
            (&s.id, week).hash(&mut h);
            Some(((rank, !e.enriched, h.finish()), s))
        })
        .collect();
    found.sort_by_key(|(k, _)| *k);
    found.into_iter().map(|(_, s)| s).collect()
}

impl Provider for Lunar {
    fn describe(&self) -> ServerSource {
        let mut tags: Vec<String> = GAME_TYPES.iter().map(|(_, own)| (*own).to_string()).collect();
        tags.sort();
        tags.dedup();
        ServerSource {
            id: "lunarclient".into(),
            name: "Lunar Client ServerMappings".into(),
            website: "https://github.com/LunarClient/ServerMappings".into(),
            terms: "Open data under the MIT licence, free to use for anything.".into(),
            terms_url: "https://github.com/LunarClient/ServerMappings#readme".into(),
            enabled: true,
            filters: ["text", "versions", "tags", "excludeTags", "region", "language", "modded", "cracked"].map(String::from).to_vec(),
            tags,
        }
    }

    fn search<'a>(&'a self, ctx: &'a App, q: &'a ServerQuery) -> Page<'a> {
        Box::pin(async move {
            // It knows neither dates nor votes.
            if matches!(q.sort, ServerSort::Newest | ServerSort::Popular) {
                return Ok(ProviderPage { total: 0, servers: vec![] });
            }
            let list = list(ctx).await?;
            let now = pumice_base::now_ms();
            let found = pick(&list, q, now / (7 * 86_400_000));
            let total = found.len() as u64;
            let n = limit(q) as usize;
            let page: Vec<ListedServer> = found.into_iter().skip(q.page.min(1000) as usize * n).take(n).cloned().collect();
            let ask = |mut s: ListedServer| async move {
                let status = tokio::time::timeout(PING_WITHIN, servers::ping(ctx, &s.address, None)).await.ok().and_then(Result::ok);
                s.online = Some(status.as_ref().is_some_and(|p| p.online));
                if let Some(p) = status.filter(|p| p.online) {
                    s.players = p.players.as_ref().map(|c| c.online.into());
                    s.max_players = p.players.as_ref().map(|c| c.max.into());
                    s.version_name = p.version;
                    s.motd = Some(p.motd.plain).filter(|m| !m.trim().is_empty());
                }
                s.checked_at = Some(now);
                s
            };
            let mut servers: Vec<_> = futures_util::stream::iter(page.into_iter().map(ask)).buffered(PINGS).collect().await;
            if q.text.trim().is_empty() {
                servers.sort_by_key(|s| std::cmp::Reverse(s.players));
            }
            Ok(ProviderPage { total, servers })
        })
    }
}
