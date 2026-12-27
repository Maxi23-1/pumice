//! One project, several stores: what each of them has for an instance, and which one to take.

use crate::model::*;
use crate::resolve::{self, InstallItem};
use crate::search::{Target, suits_kind};
use crate::source::{self, SearchQuery, Source, VersionQuery};
use crate::twins::{Match, bare, compare, repository};
use futures_util::future::join_all;
use pumice_base::content::ContentKind;
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

/// Looking for the project in another store may not hold up somebody who pressed a button.
const LOOK_WITHIN: Duration = Duration::from_millis(2500);
/// A store that does not tell its versions in this time is shown without them.
const ANSWER_WITHIN: Duration = Duration::from_secs(8);
/// Two stores get the same release within hours. A bigger gap means that one of them is behind.
const BEHIND: i64 = 3 * 86_400_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoreRef {
    pub provider: String,
    pub project_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoresParams {
    pub provider: String,
    /// Id or slug.
    pub project_id: String,
    /// Compare the files for this instance. Without it, the newest of each store.
    #[serde(default)]
    pub instance: Option<String>,
    #[serde(default)]
    pub kind: Option<ContentKind>,
    /// Other stores that are known to have it, `alsoOn` of a search result.
    #[serde(default)]
    pub also_on: Vec<StoreRef>,
    /// Look for the project in the stores that are not named.
    #[serde(default)]
    pub look: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoreOption {
    pub provider: String,
    pub name: String,
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub author: String,
    pub icon_url: Option<String>,
    pub url: Option<String>,
    /// Of the whole project.
    pub downloads: u64,
    /// The file to take. Null when the store has none that suits.
    pub version: Option<Version>,
    /// False when the file has to be downloaded on the website.
    pub downloadable: bool,
    /// The one to preselect.
    pub recommended: bool,
    /// Exactly the file of the recommended one.
    pub same_file: bool,
    /// The store did not answer.
    pub error: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StoreList {
    /// Best first.
    pub options: Vec<StoreOption>,
    /// The store the user always wants. Null to ask.
    pub always: Option<String>,
    /// More than one store has a file that can be downloaded, and the user wants to be asked.
    pub ask: bool,
}

async fn card(ctx: &Ctx, provider: &str, id: &str) -> Result<SearchHit> {
    let s = source::get(ctx, provider)?;
    let list = s.cards(ctx, &[id.to_string()]).await?;
    let one = list.into_iter().find(|c| c.project_id == id || c.slug.eq_ignore_ascii_case(id));
    one.ok_or_else(|| Error::not_found(format!("{id} is not on {provider}")))
}

/// The same project in the other stores. Best effort: a store that does not answer has nothing.
pub async fn twins(ctx: &Ctx, of: &SearchHit, except: &[String]) -> Vec<SearchHit> {
    // Lists of projects come without their authors on some sites, and those are what tells twins apart.
    let full = async {
        match source::get(ctx, &of.provider) {
            Ok(s) if of.author.is_empty() => s.project(ctx, &of.project_id).await.map_or_else(|_| of.clone(), |p| p.hit),
            _ => of.clone(),
        }
    };
    let q = SearchQuery { text: name_to_search(&of.title), kind: of.kind, limit: 10, ..Default::default() };
    let stores = source::active(ctx)
        .into_iter()
        .filter(|s| s.id() != of.provider && !except.iter().any(|e| e == s.id()) && s.info(ctx).kinds.contains(&of.kind));
    let q = &q;
    let ask = |s: Arc<dyn Source>| async move {
        let hits = s.search(ctx, q).await.map(|p| p.hits).unwrap_or_default();
        (s, hits)
    };
    let (of, answers) = tokio::join!(full, join_all(stores.map(ask)));
    let of = &of;
    let find = |(s, mut hits): (Arc<dyn Source>, Vec<SearchHit>)| async move {
        // Authors keep abandoned copies under similar names.
        let other = |a: &str, b: &str| !a.eq_ignore_ascii_case(b);
        hits.sort_by_key(|h| (other(&h.slug, &of.slug), other(&h.title, &of.title), std::cmp::Reverse(h.downloads)));
        for h in &hits {
            if compare(of, h) == Match::Same || moved(ctx, of, h).await {
                return Some(h.clone());
            }
        }
        // The full record may name the place of the code.
        let i = hits.iter().position(|h| compare(of, h) == Match::Unsure)?;
        let full = s.project(ctx, &hits[i].project_id).await.ok()?.hit;
        (compare(of, &full) == Match::Same || moved(ctx, of, &full).await).then_some(full)
    };
    join_all(answers.into_iter().map(find)).await.into_iter().flatten().collect()
}

/// Repositories change hands (`Prospector/ModMenu` is `TerraformersMC/ModMenu` now) and one site keeps the
/// old address. The code host sends its visitors to the new one; a copy by somebody else stays where it is.
async fn moved(ctx: &Ctx, a: &SearchHit, b: &SearchHit) -> bool {
    let code = |h: &SearchHit| h.source_url.as_deref().and_then(repository);
    let (Some(x), Some(y)) = (code(a), code(b)) else { return false };
    // Moved or renamed, not both.
    let related = x.split('/').zip(y.split('/')).skip(1).any(|(a, b)| a == b);
    let same_name = bare(&a.title) == bare(&b.title) && a.slug.eq_ignore_ascii_case(&b.slug);
    if x == y || !related || !same_name {
        return false;
    }
    let now = |r: String| async move {
        let ask = ctx.net.client().head(format!("https://{r}")).timeout(LOOK_WITHIN).send().await.ok()?;
        ask.status().is_success().then(|| repository(ask.url().as_str())).flatten()
    };
    let (x, y) = tokio::join!(now(x), now(y));
    x.is_some() && x == y
}

/// Catalogues look for every word, so the advertising in a title would find nothing.
fn name_to_search(title: &str) -> String {
    let end = ["[", "(", "|", " - ", " – ", ": "].iter().filter_map(|m| title.find(m)).filter(|i| *i > 1).min();
    title[..end.unwrap_or(title.len())].trim().to_string()
}

pub async fn stores(ctx: &Ctx, p: StoresParams) -> Result<StoreList> {
    let inst = p.instance.as_deref().map(|i| ctx.instances.find(i)).transpose()?;
    let target = inst.as_deref().map(Target::of);
    let main = card(ctx, &p.provider, &p.project_id).await?;
    let kind = p.kind.filter(|k| main.kinds.contains(k)).unwrap_or(main.kind);
    let main = SearchHit { kind, ..main };

    let known: Vec<String> = p.also_on.iter().map(|r| r.provider.clone()).collect();
    let named = join_all(p.also_on.iter().filter(|r| r.provider != main.provider).map(|r| card(ctx, &r.provider, &r.project_id)));
    let found = async {
        if !p.look {
            return vec![];
        }
        tokio::time::timeout(LOOK_WITHIN, twins(ctx, &main, &known)).await.unwrap_or_default()
    };
    // People who switched a store off do not want it offered.
    let active: Vec<String> = source::active(ctx).iter().map(|s| s.id().to_string()).collect();

    let query = target.as_ref().map(|t| t.query(kind)).unwrap_or_default();
    // A mod without any loader to run it fits nowhere.
    let hopeless = target.is_some() && kind == ContentKind::Mod && query.loaders.is_empty();
    let (query, target) = (&query, target.as_ref());
    let one = |c: SearchHit| async move {
        let answer = async { if hopeless { Ok(None) } else { suitable(ctx, target, &c, kind, query).await } };
        let answer = tokio::time::timeout(ANSWER_WITHIN, answer).await;
        let (version, error) = match answer.unwrap_or_else(|_| Err(Error::network(format!("{} did not answer in time", c.provider)))) {
            Ok(v) => (v, None),
            Err(e) => (None, Some(e)),
        };
        let name = source::get(ctx, &c.provider).map_or_else(|_| c.provider.clone(), |s| s.info(ctx).name);
        StoreOption {
            downloadable: version.as_ref().and_then(Version::primary).is_some_and(|f| f.url.is_some()),
            name,
            provider: c.provider,
            project_id: c.project_id,
            slug: c.slug,
            title: c.title,
            author: c.author,
            icon_url: c.icon_url,
            url: c.url,
            downloads: c.downloads,
            version,
            recommended: false,
            same_file: false,
            error,
        }
    };
    // What the main store has does not depend on who else has the project.
    let others = async {
        let (named, found) = tokio::join!(named, found);
        let all = named.into_iter().flatten().chain(found).filter(|c| active.contains(&c.provider));
        join_all(all.map(one)).await
    };
    let (first, others) = tokio::join!(one(main.clone()), others);
    let mut options = vec![first];
    options.extend(others);
    let always = Some(source::settings(ctx).store).filter(|s| active.contains(s));
    rank(&mut options, &active, always.as_deref());
    let ready = options.iter().filter(|o| o.downloadable).count();
    Ok(StoreList { ask: ready > 1 && always.is_none(), options, always })
}

async fn suitable(ctx: &Ctx, t: Option<&Target>, c: &SearchHit, kind: ContentKind, q: &VersionQuery) -> Result<Option<Version>> {
    let list = source::get(ctx, &c.provider)?.versions(ctx, &c.project_id, q).await?;
    let list: Vec<Version> = list.into_iter().filter(|v| q.accepts(v) && suits_kind(v, kind)).collect();
    Ok(match t {
        Some(t) => t.choose(list),
        None => source::best(list),
    })
}

/// Best first: what can be downloaded, the store the user prefers, the most finished, the newest. When
/// two have the same release, the order of the sources decides.
fn rank(options: &mut [StoreOption], order: &[String], always: Option<&str>) {
    let hash = |o: &StoreOption| o.version.as_ref()?.primary()?.sha1.as_ref().map(|h| h.to_ascii_lowercase());
    // The same file can reach one of the stores months later: it is as old as its first copy.
    let mut born: HashMap<String, i64> = HashMap::new();
    for (h, v) in options.iter().filter_map(|o| hash(o).zip(o.version.as_ref())) {
        born.entry(h).and_modify(|t| *t = v.published_at.min(*t)).or_insert(v.published_at);
    }
    let age = |o: &StoreOption| hash(o).and_then(|h| born.get(&h).copied()).or(o.version.as_ref().map(|v| v.published_at)).unwrap_or(0);
    let newest = options.iter().filter(|o| o.downloadable).map(age).max().unwrap_or(0);
    options.sort_by_key(|o| {
        let v = o.version.as_ref();
        (
            !o.downloadable,
            v.is_none(),
            always != Some(&o.provider),
            v.map(|v| v.channel),
            age(o) < newest - BEHIND,
            order.iter().position(|p| *p == o.provider).unwrap_or(usize::MAX),
        )
    });
    let Some(first) = options.first_mut().filter(|o| o.version.is_some()) else { return };
    first.recommended = true;
    let best = hash(first);
    for o in options.iter_mut().skip(1) {
        o.same_file = best.is_some() && hash(o) == best;
    }
}

// ---------------------------------------------------------------- content.prepare

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PrepareParams {
    pub instance: String,
    pub items: Vec<InstallItem>,
}

/// Plan the install and open the connection its files will come through. Nothing is downloaded.
pub async fn prepare(ctx: &Ctx, p: PrepareParams) -> Result<resolve::InstallPlan> {
    let inst = ctx.instances.find(&p.instance)?;
    let (plan, items) = resolve::plan(ctx, &inst, &p.items, false).await?;
    if let Some(url) = items.iter().find_map(|i| i.version.primary()?.url.clone()) {
        let c = ctx.clone();
        tokio::spawn(async move { c.net.warm(&url).await });
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(provider: &str, at: i64, channel: Channel, url: bool, sha1: &str) -> StoreOption {
        let file = VersionFile { url: url.then(|| "https://x".into()), sha1: Some(sha1.into()), ..Default::default() };
        StoreOption {
            provider: provider.into(),
            name: String::new(),
            project_id: String::new(),
            slug: String::new(),
            title: String::new(),
            author: String::new(),
            icon_url: None,
            url: None,
            downloads: 0,
            version: Some(Version {
                provider: provider.into(),
                project_id: String::new(),
                id: String::new(),
                name: String::new(),
                number: String::new(),
                channel,
                published_at: at,
                downloads: 0,
                game_versions: vec![],
                loaders: vec![],
                environment: None,
                files: vec![file],
                dependencies: vec![],
                changelog: None,
                url: None,
            }),
            downloadable: url,
            recommended: false,
            same_file: false,
            error: None,
        }
    }

    #[test]
    fn recommends_the_better_file() {
        const DAY: i64 = 86_400_000;
        let order = ["m".to_string(), "c".to_string()];
        let first = |list: Vec<StoreOption>, always: Option<&str>| {
            let mut l = list;
            rank(&mut l, &order, always);
            assert!(l[0].recommended && !l[1].recommended);
            (l[0].provider.clone(), l[1].same_file)
        };
        let (m, c) = (|at| option("m", at, Channel::Release, true, "a"), |at| option("c", at, Channel::Release, true, "A"));
        assert_eq!(first(vec![c(10 * DAY), m(9 * DAY)], None), ("m".into(), true), "a day apart is the same release");
        assert_eq!(first(vec![c(90 * DAY), m(9 * DAY)], None), ("m".into(), true), "one file, uploaded later");
        assert_eq!(first(vec![m(DAY), option("c", 10 * DAY, Channel::Release, true, "b")], None).0, "c", "the other one is behind");
        assert_eq!(first(vec![m(10 * DAY), c(10 * DAY)], Some("c")).0, "c");
        assert_eq!(first(vec![m(10 * DAY), option("c", 1, Channel::Release, false, "b")], Some("c")), ("m".into(), false));
        assert_eq!(first(vec![option("m", 90 * DAY, Channel::Beta, true, "b"), c(DAY)], None).0, "c", "finished before new");
    }

    #[test]
    fn searches_for_the_name_only() {
        assert_eq!(name_to_search("Geyser | Bedrock [1.8]"), "Geyser");
        assert_eq!(name_to_search("Just Enough Items (JEI)"), "Just Enough Items");
        assert_eq!(name_to_search("[X] Y"), "[X] Y");
    }
}
