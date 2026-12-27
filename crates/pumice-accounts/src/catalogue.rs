//! Skins that other people share, from several galleries at once.
//!
//! Only sites that offer a public API for this take part (docs/research/content-sources.md, section 11).
//! One that is down is left out of that page. Pictures are checked and written again before anybody
//! sees them, and texts are cut to plain short lines.

use crate::http;
use crate::pixels;
use crate::records::SkinVariant;
use crate::skins::{player_uuid, public_skin, texture};
use crate::state::state;
use crate::wiring::Wiring;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD as BASE64;
use futures_util::StreamExt;
use pumice_base::net::Turns;
use pumice_base::prelude::*;
use pumice_base::reqwest::Method;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Skins one site adds to a page.
const SHARE: usize = 16;
/// Of these, several fail the look at the picture.
const MINESKIN_SHARE: usize = 28;
const PATIENCE: Duration = Duration::from_secs(9);
/// Once there is something to show, the others get this much more time.
const GRACE: Duration = Duration::from_millis(1200);
const FRESH: Duration = Duration::from_secs(30 * 60);
/// The biggest true skin has 16 KiB of pixels.
const MAX_PICTURE: usize = 256 * 1024;

/// Where a skin comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SkinSite {
    Photo2skin,
    McSkinsFree,
    Mineskin,
    /// What the player with that name wears now.
    Player,
}

impl SkinSite {
    fn id(self) -> &'static str {
        match self {
            Self::Photo2skin => "photo2skin",
            Self::McSkinsFree => "mcSkinsFree",
            Self::Mineskin => "mineskin",
            Self::Player => "player",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SkinCategory {
    Girls,
    Boys,
    Anime,
    Fantasy,
    Knights,
    Heroes,
    Gaming,
    Animals,
    Cute,
    Hoodies,
    Horror,
    Robots,
    Mobs,
    Christmas,
}

impl SkinCategory {
    /// A tag of Photo2Skin or a word to search there, a tag of MC Skins Free, and a word for MineSkin.
    fn words(self) -> (std::result::Result<&'static str, &'static str>, &'static str, &'static str) {
        match self {
            Self::Girls => (Ok("girl"), "girl", "girl"),
            Self::Boys => (Ok("boy"), "boy", "boy"),
            Self::Anime => (Ok("anime"), "anime", "anime"),
            Self::Fantasy => (Ok("fantasy"), "fantasy", "wizard"),
            Self::Knights => (Err("knight"), "knight", "knight"),
            Self::Heroes => (Ok("superhero"), "superhero", "superhero"),
            Self::Gaming => (Ok("gaming"), "gaming", "mario"),
            Self::Animals => (Ok("animal"), "animals", "animal"),
            Self::Cute => (Ok("cute"), "cute", "cute"),
            Self::Hoodies => (Err("hoodie"), "hoodie", "hoodie"),
            Self::Horror => (Ok("horror"), "spooky", "monster"),
            Self::Robots => (Ok("robot"), "robot", "robot"),
            Self::Mobs => (Ok("mobs"), "minecraft", "creeper"),
            Self::Christmas => (Ok("christmas"), "christmas", "christmas"),
        }
    }
}

/// MineSkin has no list of good skins, only a search. The front page goes through these.
const THEMES: [&str; 20] = [
    "hoodie",
    "knight",
    "wizard",
    "astronaut",
    "pirate",
    "princess",
    "ninja",
    "samurai",
    "detective",
    "cowboy",
    "farmer",
    "elf",
    "robot",
    "suit",
    "viking",
    "explorer",
    "fox",
    "king",
    "sweater",
    "soldier",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SkinSort {
    #[default]
    Popular,
    New,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
struct CatalogueParams {
    /// Words to look for. The skin of the player with that name comes first.
    query: String,
    category: Option<SkinCategory>,
    sort: SkinSort,
    /// Only this site.
    site: Option<SkinSite>,
    /// `next` of the page before.
    cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueSkin {
    /// For `skins.add`. The picture is `assetUrl("/skin/catalogue/<id>.png")`.
    pub id: String,
    pub site: SkinSite,
    /// Many skins have no name.
    pub name: Option<String>,
    pub author: Option<String>,
    pub variant: SkinVariant,
    /// Its page on the site, where the author gets the credit.
    pub page: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CataloguePage {
    pub skins: Vec<CatalogueSkin>,
    /// For the next page. Empty at the end.
    pub next: Option<String>,
    /// Sites that did not answer.
    pub unavailable: Vec<SkinSite>,
}

// ---------------------------------------------------------------------------------------------
// Being polite

/// Photo2Skin asks for less than one request a second. That holds on average here: what was not used
/// before can be used at once, so that a page of pictures does not trickle in.
#[derive(Default)]
struct Pace(parking_lot::Mutex<Option<Instant>>);

impl Pace {
    const GAP: Duration = Duration::from_millis(1050);
    const SAVED: Duration = Duration::from_secs(63);

    /// How long to wait. `None` when the queue is so long that asking again later is better.
    fn book(&self, now: Instant) -> Option<Duration> {
        let mut next = self.0.lock();
        let at = next.map_or(now, |n| n.max(now));
        let wait = (at - now).saturating_sub(Self::SAVED);
        if wait > Duration::from_secs(20) {
            return None;
        }
        *next = Some(at + Self::GAP);
        Some(wait)
    }

    async fn wait(&self) -> Result<()> {
        let wait = self.book(Instant::now()).ok_or_else(|| Error::network("This site needs a short break").key("error.skins.busy"))?;
        tokio::time::sleep(wait).await;
        Ok(())
    }
}

#[derive(Default)]
pub struct Catalogue {
    photo2skin: Pace,
    /// The same picture is only fetched once, however many places show it.
    fetching: Turns<String>,
}

// ---------------------------------------------------------------------------------------------
// Texts of strangers

/// One short line without anything invisible.
fn line(s: &str) -> Option<String> {
    let visible = |c: &char| {
        !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let clean: String = s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(visible).collect();
    let words: Vec<_> = clean.split(' ').filter(|w| !w.is_empty()).collect();
    let short: String = words.join(" ").chars().take(60).collect();
    (!short.is_empty()).then_some(short)
}

/// Names that programs make up say nothing.
fn told(name: &str) -> Option<String> {
    let name = line(name)?;
    let coded = name.rsplit(['-', '_']).next().is_some_and(|w| w.len() >= 6 && w.bytes().all(|b| b.is_ascii_hexdigit()));
    (!coded && name != "GeneratedSkin" && name.chars().count() > 2).then_some(name)
}

/// MineSkin finds unnamed skins by what is on them, so one of our themes says what it is.
/// Not so the words of a person: it also answers to nonsense.
fn capital(word: &str) -> Option<String> {
    let mut letters = word.chars();
    Some(letters.next()?.to_uppercase().chain(letters).collect())
}

/// None of the galleries marks adult content, they remove it. This catches what they have not seen yet.
fn is_adult<'a>(texts: impl IntoIterator<Item = &'a str>) -> bool {
    const ANYWHERE: [&str; 14] =
        ["porn", "hentai", "nsfw", "nude", "naked", "lewd", "penis", "vagina", "boobs", "fetish", "onlyfans", "bdsm", "futanari", "hitler"];
    const WORDS: [&str; 12] = ["sex", "sexy", "xxx", "18+", "dick", "cock", "tits", "slut", "whore", "thong", "nazi", "lingerie"];
    texts.into_iter().any(|t| {
        let t = t.to_lowercase();
        ANYWHERE.iter().any(|w| t.contains(w)) || t.split(|c: char| !c.is_alphanumeric() && c != '+').any(|w| WORDS.contains(&w))
    })
}

fn plain(s: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// ---------------------------------------------------------------------------------------------
// The sites

/// Where to go on in each site. `None` once it has nothing more.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cursor {
    /// Page and how many of it were used.
    photo2skin: Option<(u32, usize)>,
    mc_skins_free: Option<String>,
    /// Theme of the front page, and the last skin seen.
    mineskin: Option<(usize, String)>,
}

impl Cursor {
    fn start() -> Self {
        Self { photo2skin: Some((1, 0)), mc_skins_free: Some(String::new()), mineskin: Some((0, String::new())) }
    }
    fn read(s: &str) -> Result<Self> {
        let bytes = BASE64.decode(s).ok();
        let c = bytes.and_then(|b| serde_json::from_slice::<Self>(&b).ok());
        c.filter(|c| c.mc_skins_free.as_ref().is_none_or(|s| s.is_empty() || plain(s, 1..=400)))
            .filter(|c| c.mineskin.as_ref().is_none_or(|(_, s)| s.is_empty() || plain(s, 1..=64)))
            .ok_or_else(|| Error::invalid("This is not a page of the skin catalogue"))
    }
    fn write(&self) -> Option<String> {
        let more = self.photo2skin.is_some() || self.mc_skins_free.is_some() || self.mineskin.is_some();
        more.then(|| BASE64.encode(serde_json::to_vec(self).unwrap_or_default()))
    }
}

fn address(base: &str, path: &str, params: &[(&str, &str)]) -> Result<String> {
    let mut u = url::Url::parse(&format!("{base}/{path}"))?;
    u.query_pairs_mut().extend_pairs(params.iter().filter(|(_, v)| !v.is_empty()));
    Ok(u.into())
}

async fn photo2skin(ctx: &Ctx, p: &CatalogueParams, (page, used): (u32, usize)) -> Result<(Vec<CatalogueSkin>, Option<(u32, usize)>)> {
    #[derive(Deserialize)]
    struct Answer {
        skins: Vec<Skin>,
        #[serde(default)]
        pages: u32,
    }
    #[derive(Deserialize)]
    struct Skin {
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        model: String,
        #[serde(default)]
        hd: bool,
        author: Option<Author>,
        page_url: Option<String>,
    }
    #[derive(Deserialize)]
    struct Author {
        username: Option<String>,
        display_name: Option<String>,
    }
    let (tag, word) = match p.category.map(|c| c.words().0) {
        Some(Ok(tag)) => (tag, ""),
        Some(Err(word)) => ("", word),
        None => ("", ""),
    };
    let q = format!("{word} {}", p.query);
    let sort = match p.sort {
        SkinSort::New => "newest",
        SkinSort::Popular if p.query.is_empty() && p.category.is_none() => "trending",
        SkinSort::Popular => "downloads",
    };
    let params = [("sort", sort), ("tag", tag), ("q", q.trim()), ("page", &page.to_string())];
    let url = address(&ctx.ext::<Wiring>().endpoints.photo2skin, "library/skins", &params)?;
    if used == 0 {
        // The rest of the page comes from the cache.
        state(ctx).catalogue.photo2skin.wait().await?;
    }
    let a: Answer = ctx.net.get_json_cached(&url, FRESH).await?;
    let good: Vec<_> = a
        .skins
        .into_iter()
        // The game refuses bigger pictures.
        .filter(|s| !s.hd && plain(&s.id, 4..=32) && !is_adult([s.name.as_str()]))
        .map(|s| CatalogueSkin {
            id: format!("photo2skin/{}", s.id),
            site: SkinSite::Photo2skin,
            name: line(&s.name),
            author: s.author.and_then(|a| a.display_name.or(a.username)).and_then(|n| line(&n)),
            variant: SkinVariant::from_api(&s.model),
            page: s.page_url.filter(|u| u.starts_with("https://app.photo2skin.com/")),
        })
        .collect();
    let next = if used + SHARE < good.len() { Some((page, used + SHARE)) } else { (page < a.pages.min(500)).then_some((page + 1, 0)) };
    Ok((good.into_iter().skip(used).take(SHARE).collect(), next))
}

async fn mc_skins_free(ctx: &Ctx, p: &CatalogueParams, cursor: &str) -> Result<(Vec<CatalogueSkin>, Option<String>)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        items: Vec<Skin>,
        next_cursor: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Skin {
        slug: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        model: String,
        #[serde(default)]
        tags: Vec<String>,
        texture_url: Option<String>,
        author: Option<Author>,
    }
    #[derive(Deserialize)]
    struct Author {
        handle: String,
    }
    let e = &ctx.ext::<Wiring>().endpoints;
    let params = [
        // Only skins of 64 pixels.
        ("sd", "1"),
        ("sort", if p.sort == SkinSort::New { "newest" } else { "top" }),
        ("tag", p.category.map_or("", |c| c.words().1)),
        ("q", p.query.as_str()),
        ("limit", &SHARE.to_string()),
        ("cursor", cursor),
    ];
    let a: Answer = ctx.net.get_json_cached(&address(&e.mc_skins_free, "skins", &params)?, FRESH).await?;
    let skin = |s: Skin| {
        let file = s.texture_url.as_deref()?.strip_prefix(&e.mc_skins_free_files)?.strip_prefix('/')?.strip_suffix(".png")?.to_owned();
        if !plain(&file, 8..=64) || is_adult(s.tags.iter().map(String::as_str).chain([s.name.as_str()])) {
            return None;
        }
        Some(CatalogueSkin {
            id: format!("mcSkinsFree/{file}"),
            site: SkinSite::McSkinsFree,
            name: line(&s.name),
            author: s.author.and_then(|a| line(&a.handle)),
            variant: SkinVariant::from_api(&s.model),
            page: plain(&s.slug, 1..=80).then(|| format!("https://mcskinsfree.com/en/skin/{}", s.slug)),
        })
    };
    Ok((a.items.into_iter().filter_map(skin).collect(), a.next_cursor.filter(|c| plain(c, 1..=400))))
}

/// MineSkin keeps every public skin that somebody made with it, so each picture is looked at first.
/// They are on Mojang's own server.
async fn mineskin(ctx: &Ctx, p: &CatalogueParams, (theme, after): (usize, &str)) -> Result<(Vec<CatalogueSkin>, Option<(usize, String)>)> {
    #[derive(Deserialize)]
    struct Answer {
        skins: Vec<Skin>,
        #[serde(default)]
        pagination: Pagination,
    }
    #[derive(Deserialize)]
    struct Skin {
        uuid: String,
        name: Option<String>,
        texture: String,
    }
    #[derive(Default, Deserialize)]
    struct Pagination {
        next: Option<Next>,
    }
    #[derive(Deserialize)]
    struct Next {
        after: Option<String>,
    }
    let front = p.query.is_empty() && p.category.is_none();
    let word = match p.category {
        _ if !p.query.is_empty() => p.query.as_str(),
        Some(c) => c.words().2,
        None => match THEMES.get(theme) {
            Some(w) => w,
            None => return Ok((vec![], None)),
        },
    };
    let params = [("size", MINESKIN_SHARE.to_string()), ("filter", word.to_owned()), ("after", after.to_owned())];
    let params: Vec<_> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let a: Answer = ctx.net.get_json_cached(&address(&ctx.ext::<Wiring>().endpoints.mineskin, "skins", &params)?, FRESH).await?;
    let mut seen = HashSet::new();
    let found: Vec<_> = a
        .skins
        .into_iter()
        .filter(|s| crate::chain::valid_texture_id(&s.texture) && !is_adult(s.name.as_deref()) && seen.insert(s.texture.clone()))
        .collect();
    let until = tokio::time::Instant::now() + Duration::from_secs(4);
    let looked = futures_util::stream::iter(found).map(|s| async move {
        let bytes = tokio::time::timeout_at(until, texture(ctx, &s.texture, 1)).await.ok()?.ok()?;
        let image = pixels::decode(&bytes).ok().filter(pixels::is_dressed)?;
        Some(CatalogueSkin {
            id: format!("mineskin/{}", s.texture),
            site: SkinSite::Mineskin,
            name: s.name.as_deref().and_then(told).or_else(|| if p.query.is_empty() { capital(word) } else { None }),
            author: None,
            variant: pixels::detect_variant(&image),
            page: plain(&s.uuid, 32..=36).then(|| format!("https://minesk.in/{}", s.uuid)),
        })
    });
    let skins = looked.buffered(12).filter_map(|s| async move { s }).collect().await;
    let after = a.pagination.next.and_then(|n| n.after).filter(|c| plain(c, 1..=64));
    let next = if front { (theme + 1 < THEMES.len()).then(|| (theme + 1, String::new())) } else { after.map(|a| (0, a)) };
    Ok((skins, next))
}

/// What the player with exactly that name wears.
async fn player(ctx: &Ctx, name: &str) -> Option<CatalogueSkin> {
    if !(3..=16).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let s = public_skin(ctx, &player_uuid(ctx, name).await.ok()?).await.ok()??;
    Some(CatalogueSkin {
        id: format!("player/{}", s.texture),
        site: SkinSite::Player,
        name: Some(s.name),
        author: None,
        variant: s.variant,
        page: None,
    })
}

// ---------------------------------------------------------------------------------------------
// All together

/// One of each site in turn, so that none hides the others.
fn mix(lists: Vec<Vec<CatalogueSkin>>) -> Vec<CatalogueSkin> {
    let mut seen = HashSet::new();
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut out = Vec::new();
    loop {
        let before = out.len();
        for l in &mut lists {
            out.extend(l.next());
        }
        if out.len() == before {
            break;
        }
    }
    out.retain(|s| seen.insert(s.id.split('/').next_back().unwrap_or_default().to_owned()));
    out
}

/// What one site has for a page, and where it goes on.
type Answer = Result<(Vec<CatalogueSkin>, Next)>;

enum Next {
    Photo2skin(Option<(u32, usize)>),
    McSkinsFree(Option<String>),
    Mineskin(Option<(usize, String)>),
}

async fn ask(ctx: Ctx, site: SkinSite, p: Arc<CatalogueParams>, at: Cursor) -> Answer {
    let answer = async {
        Ok(match site {
            SkinSite::Photo2skin => {
                let (skins, next) = photo2skin(&ctx, &p, at.photo2skin.unwrap_or_default()).await?;
                (skins, Next::Photo2skin(next))
            }
            SkinSite::McSkinsFree => {
                let (skins, next) = mc_skins_free(&ctx, &p, &at.mc_skins_free.unwrap_or_default()).await?;
                (skins, Next::McSkinsFree(next))
            }
            _ => {
                let (theme, after) = at.mineskin.unwrap_or_default();
                let (skins, next) = mineskin(&ctx, &p, (theme, &after)).await?;
                (skins, Next::Mineskin(next))
            }
        })
    };
    // i18n-texts
    let late = || Err(Error::network("This site took too long to answer").key("error.accounts.offline"));
    tokio::time::timeout(PATIENCE, answer).await.unwrap_or_else(|_| late())
}

async fn catalogue(ctx: Ctx, mut p: CatalogueParams) -> Result<CataloguePage> {
    p.query = line(&p.query).unwrap_or_default();
    if is_adult([p.query.as_str()]) {
        return Ok(CataloguePage::default());
    }
    let mut next = p.cursor.as_deref().map_or_else(|| Ok(Cursor::start()), Cursor::read)?;
    let first = p.cursor.is_none();
    let on = |s: SkinSite| p.site.is_none_or(|only| only == s);
    // Its newest skins are made by programs of servers, minute after minute.
    let only_noise = p.sort == SkinSort::New && p.query.is_empty() && p.category.is_none() && p.site.is_none();
    if !on(SkinSite::Photo2skin) {
        next.photo2skin = None;
    }
    if !on(SkinSite::McSkinsFree) {
        next.mc_skins_free = None;
    }
    if !on(SkinSite::Mineskin) || only_noise {
        next.mineskin = None;
    }
    let who = async {
        if !first || !on(SkinSite::Player) {
            return None;
        }
        tokio::time::timeout(Duration::from_secs(5), player(&ctx, &p.query)).await.ok().flatten()
    };

    let shared = Arc::new(CatalogueParams { query: p.query.clone(), cursor: None, ..p });
    let wanted = [
        (SkinSite::Photo2skin, next.photo2skin.is_some()),
        (SkinSite::McSkinsFree, next.mc_skins_free.is_some()),
        (SkinSite::Mineskin, next.mineskin.is_some()),
    ];
    let mut asked = tokio::task::JoinSet::new();
    for (site, _) in wanted.iter().filter(|(_, yes)| *yes) {
        let answer = ask(ctx.clone(), *site, shared.clone(), next.clone());
        let site = *site;
        asked.spawn(async move { (site, answer.await) });
    }
    let answers = async {
        let mut got = Vec::new();
        let mut until = None;
        loop {
            let one = match until {
                None => asked.join_next().await,
                Some(at) => match tokio::time::timeout_at(at, asked.join_next()).await {
                    Ok(one) => one,
                    Err(_) => {
                        // Whoever is late keeps its place, finishes on its own and is there for the next page.
                        asked.detach_all();
                        break;
                    }
                },
            };
            let Some(one) = one else { break };
            let Ok(one) = one else { continue };
            if one.1.as_ref().is_ok_and(|(skins, _)| !skins.is_empty()) {
                until.get_or_insert_with(|| tokio::time::Instant::now() + GRACE);
            }
            got.push(one);
        }
        got
    };
    let (mut answers, who) = tokio::join!(answers, who);
    answers.sort_by_key(|(site, _)| wanted.iter().position(|(s, _)| s == site));

    let mut out = CataloguePage { skins: who.into_iter().collect(), ..Default::default() };
    let (mut lists, mut failure) = (Vec::new(), None);
    for (site, answer) in answers {
        match answer {
            Ok((skins, more)) => {
                lists.push(skins);
                match more {
                    Next::Photo2skin(n) => next.photo2skin = n,
                    Next::McSkinsFree(n) => next.mc_skins_free = n,
                    Next::Mineskin(n) => next.mineskin = n,
                }
            }
            Err(e) => {
                tracing::info!("no skins from {}: {e}", site.id());
                out.unavailable.push(site);
                failure = Some(e);
                match site {
                    SkinSite::Photo2skin => next.photo2skin = None,
                    SkinSite::McSkinsFree => next.mc_skins_free = None,
                    _ => next.mineskin = None,
                }
            }
        }
    }
    if let Some(e) = failure.filter(|_| lists.is_empty() && out.skins.is_empty()) {
        return Err(e);
    }
    out.skins.extend(mix(lists));
    out.next = next.write();
    Ok(out)
}

/// The picture behind an id, checked and in the 64x64 format.
pub async fn picture(ctx: &Ctx, id: &str) -> Result<Vec<u8>> {
    let unknown = || Error::not_found("This skin is not in the catalogue").key("error.skins.unknown");
    let (site, key) = id.split_once('/').ok_or_else(unknown)?;
    if !plain(key, 4..=64) {
        return Err(unknown());
    }
    let ready = |bytes: Vec<u8>| fsx::blocking(move || pixels::encode(&pixels::decode(&bytes)?));
    let e = &ctx.ext::<Wiring>().endpoints;
    let url = match site {
        "mineskin" | "player" => return ready(texture(ctx, key, 2).await?).await,
        "photo2skin" => format!("{}/library/skins/{key}/skin.png", e.photo2skin),
        "mcSkinsFree" => format!("{}/{key}.png", e.mc_skins_free_files),
        _ => return Err(unknown()),
    };
    let turn = state(ctx).catalogue.fetching.of(id.to_owned());
    let _turn = turn.lock().await;
    let path = ctx.paths.cache().join("skins").join(format!("{site}-{key}.png"));
    let kept = path.clone();
    if let Ok(bytes) = fsx::blocking(move || Ok(std::fs::read(&kept)?)).await {
        return Ok(bytes);
    }
    if site == "photo2skin" {
        state(ctx).catalogue.photo2skin.wait().await?;
    }
    // i18n-texts
    let who = "The skin gallery";
    let r = http::send(ctx.net.request(Method::GET, &url), who, 2).await?;
    if r.status == 404 {
        return Err(unknown());
    }
    if !r.ok() {
        return Err(r.failure(who));
    }
    let bytes = r.into_body();
    if bytes.len() > MAX_PICTURE {
        return Err(Error::invalid("This picture is far too big to be a skin").key("error.skins.size"));
    }
    let bytes = ready(bytes).await?;
    fsx::blocking(move || {
        fsx::write_atomic(&path, &bytes)?;
        Ok(bytes)
    })
    .await
}

pub fn register(r: &mut Registry) {
    r.add(
        "skins.catalogue",
        Scope::AccountsRead,
        "Skins that people share on Photo2Skin, MC Skins Free and MineSkin, and the skins of players by name. Page through it with `cursor`; keep one with `skins.add`.",
        catalogue,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_become_plain_lines() {
        assert_eq!(line("  Red\n\u{202e}Knight\t2 ").as_deref(), Some("Red Knight 2"));
        assert_eq!(line("\u{200b} \n"), None);
        assert_eq!(line(&"ñ".repeat(200)).unwrap().chars().count(), 60);
        assert_eq!(told("archmc-3039d04"), None);
        assert_eq!(told("Dark Knight").as_deref(), Some("Dark Knight"));
        assert_eq!(told("knight-facade").as_deref(), None, "looks like a code, and losing it does no harm");
    }

    #[test]
    fn adult_names_are_left_out() {
        for bad in ["NSFW girl", "sexy elf", "my_nude_skin", "Slut", "18+ skin"] {
            assert!(is_adult([bad]), "{bad}");
        }
        for good in ["Essex knight", "Peacock", "Dr. Dickens", "Cockatoo", "Girl in pink"] {
            assert!(!is_adult([good]), "{good}");
        }
    }

    #[test]
    fn cursors_survive_and_reject_nonsense() {
        let c = Cursor { photo2skin: Some((3, 16)), mc_skins_free: None, mineskin: Some((0, "abc".into())) };
        assert_eq!(Cursor::read(&c.write().unwrap()).unwrap(), c);
        assert_eq!(Cursor { photo2skin: None, mc_skins_free: None, mineskin: None }.write(), None);
        let bad = Cursor { mc_skins_free: Some("a&owner=x".into()), ..c };
        assert!(Cursor::read(&bad.write().unwrap()).is_err());
        assert!(Cursor::read("%%%").is_err());
    }

    #[test]
    fn the_pace_allows_a_page_at_once_and_a_request_a_second_after_that() {
        let (p, now) = (Pace::default(), Instant::now());
        let waits: Vec<_> = (0..70).map(|_| p.book(now).unwrap()).collect();
        assert!(waits[..60].iter().all(Duration::is_zero));
        assert!(waits[69] > Duration::from_secs(8) && waits[69] < Duration::from_secs(11), "{:?}", waits[69]);
        assert!((0..60).any(|_| p.book(now).is_none()), "nobody waits for minutes");
        assert_eq!(p.book(now + Duration::from_secs(600)), Some(Duration::ZERO));
    }
}
