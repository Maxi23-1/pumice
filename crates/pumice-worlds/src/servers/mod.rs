//! `servers.*`: the multiplayer list of each instance, and pings.

pub mod address;
pub mod dat;
pub mod motd;
pub mod ping;
mod srv;

pub use address::Address;
pub use dat::{ServerEntry, ServerPatch};
pub use motd::{Motd, MotdSpan};
pub use ping::{ResolvedAddress, ServerStatus, resolve};

use futures_util::StreamExt;
use parking_lot::Mutex;
use pumice_base::assets::{Asset, AssetRequest};
use pumice_base::prelude::*;
use std::collections::HashMap;

/// Pings at once. Home routers dislike bursts of new connections.
const PARALLEL: usize = 16;
const MAX_BATCH: usize = 200;
const MAX_ICONS: usize = 300;

/// Icons seen in pings, served to the UI by address.
#[derive(Default)]
struct Icons(Mutex<HashMap<String, Arc<Vec<u8>>>>);

/// Ping a server and remember its icon.
pub async fn ping(ctx: &App, address: &str, protocol: Option<i32>) -> Result<ServerStatus> {
    let mut s = ping::ping(address, protocol).await?;
    if let Some(png) = s.favicon.as_deref().and_then(|f| dat::decode_png(f).ok()) {
        let version = crate::nbt::store::sha1(&png);
        s.icon = Some(format!("{}?v={}", crate::asset_path("server-icon", &["ping", &s.address]), &version[..12]));
        let icons = ctx.ext::<Icons>();
        let mut map = icons.0.lock();
        if map.len() >= MAX_ICONS && !map.contains_key(&s.address) {
            map.clear();
        }
        map.insert(s.address.clone(), Arc::new(png));
    }
    Ok(s)
}

/// `/server-icon/<instance>/<index>` from servers.dat, `/server-icon/ping/<address>` from the last ping.
pub(crate) async fn icon_asset(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let (from, what) = (r.seg(0)?.to_string(), r.seg(1)?.to_string());
    let immutable = r.param("v").is_some();
    let bytes = if from == "ping" {
        let icon = ctx.ext::<Icons>().0.lock().get(&what).cloned();
        icon.map(|i| i.to_vec()).ok_or_else(|| Error::not_found("No icon is known for this server"))?
    } else {
        let index = what.parse().map_err(|_| Error::invalid("Bad server position"))?;
        fsx::blocking(move || dat::icon(&ctx, &from, index)).await?
    };
    Ok(Asset { mime: "image/png", bytes, immutable })
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServersListParams {
    pub instance: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerAddParams {
    pub instance: String,
    /// `address` is required; `name` defaults to it.
    pub server: ServerPatch,
    /// Position. Defaults to the end.
    pub index: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerUpdateParams {
    pub instance: String,
    pub index: usize,
    /// Current address of that entry, to refuse the change if the list moved.
    pub expect: Option<String>,
    pub server: ServerPatch,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServerRemoveParams {
    pub instance: String,
    pub index: usize,
    /// Current address of that entry, to refuse the change if the list moved.
    pub expect: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServersReorderParams {
    pub instance: String,
    /// Current positions in the new order, all of them.
    pub order: Vec<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ServersCopyParams {
    pub instance: String,
    /// Positions to copy. Leave out for the whole visible list.
    pub indexes: Option<Vec<usize>>,
    /// Target instances.
    pub to: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct ServersCopied {
    /// Entries added, over all targets. Addresses a target already had are skipped.
    pub added: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PingParams {
    pub address: String,
    /// Protocol number of the version that will be used, so that the server can answer for it.
    pub protocol: Option<i32>,
    /// Include the icon as a data URL instead of only its asset address.
    #[serde(default)]
    pub inline_icon: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PingManyParams {
    /// At most 200.
    pub addresses: Vec<String>,
    pub protocol: Option<i32>,
    #[serde(default)]
    pub inline_icon: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResolveParams {
    pub address: String,
}

/// A server and every instance that has it in its list.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct KnownServer {
    pub address: String,
    /// Name in the instance that was played last.
    pub name: String,
    pub icon: Option<String>,
    /// Instance ids, most recently played first.
    pub instances: Vec<String>,
}

/// Merge the lists of all instances. An unreadable list is skipped: one bad file must not hide the rest.
fn overview(ctx: &App) -> Vec<KnownServer> {
    let mut all: Vec<KnownServer> = vec![];
    for i in ctx.instances.list() {
        for e in dat::list(ctx, &i.id).unwrap_or_default().into_iter().filter(|e| !e.hidden) {
            match all.iter_mut().find(|k| k.address.eq_ignore_ascii_case(&e.address)) {
                Some(k) if !k.instances.contains(&i.id) => k.instances.push(i.id.clone()),
                Some(_) => {}
                None => all.push(KnownServer { address: e.address, name: e.name, icon: e.icon, instances: vec![i.id.clone()] }),
            }
        }
    }
    all
}

async fn ping_one(ctx: &App, address: &str, protocol: Option<i32>, inline: bool) -> Result<ServerStatus> {
    let mut s = ping(ctx, address, protocol).await?;
    if !inline {
        s.favicon = None;
    }
    Ok(s)
}

/// Run an edit and return the new list.
async fn change(ctx: Ctx, instance: String, f: impl FnOnce(&App, &str) -> Result<()> + Send + 'static) -> Result<Vec<ServerEntry>> {
    fsx::blocking(move || {
        let id = ctx.instances.find(&instance)?.id.clone();
        f(&ctx, &id)?;
        dat::list(&ctx, &id)
    })
    .await
}

pub fn register(r: &mut Registry) {
    r.add("servers.list", Scope::ServersRead, "Multiplayer list of an instance.", |ctx, p: ServersListParams| {
        fsx::blocking(move || dat::list(&ctx, &p.instance))
    });
    r.add("servers.overview", Scope::ServersRead, "Every saved server, merged over all instances.", |ctx, _: NoParams| {
        fsx::blocking(move || Ok(overview(&ctx)))
    });
    r.add("servers.add", Scope::ServersWrite, "Add a server to an instance. Returns the new list.", |ctx, p: ServerAddParams| {
        change(ctx, p.instance, move |ctx, id| dat::add(ctx, id, &p.server, p.index).map(drop))
    });
    r.add("servers.update", Scope::ServersWrite, "Edit a server. Returns the new list.", |ctx, p: ServerUpdateParams| {
        change(ctx, p.instance, move |ctx, id| dat::update(ctx, id, p.index, p.expect.as_deref(), &p.server))
    });
    r.add("servers.remove", Scope::ServersWrite, "Remove a server. Returns the new list.", |ctx, p: ServerRemoveParams| {
        change(ctx, p.instance, move |ctx, id| dat::remove(ctx, id, p.index, p.expect.as_deref()))
    })
    .destructive();
    r.add("servers.reorder", Scope::ServersWrite, "Sort the list. Returns the new list.", |ctx, p: ServersReorderParams| {
        change(ctx, p.instance, move |ctx, id| dat::reorder(ctx, id, &p.order))
    });
    r.add("servers.copy", Scope::ServersWrite, "Copy servers to other instances.", |ctx, p: ServersCopyParams| {
        fsx::blocking(move || {
            let from = ctx.instances.find(&p.instance)?.id.clone();
            let targets = p.to.iter().map(|t| Ok(ctx.instances.find(t)?.id.clone())).collect::<Result<Vec<_>>>()?;
            let mut added = 0;
            for to in targets.iter().filter(|t| **t != from) {
                added += dat::copy(&ctx, &from, p.indexes.as_deref(), to)?;
            }
            Ok(ServersCopied { added })
        })
    });
    r.add(
        "servers.ping",
        Scope::ServersRead,
        "Ask a server for its description, players and version. A server that is down is a result, not an error.",
        |ctx, p: PingParams| async move { ping_one(&ctx, &p.address, p.protocol, p.inline_icon).await },
    );
    r.add(
        "servers.pingMany",
        Scope::ServersRead,
        "Ping several servers. Results come in the order of the addresses.",
        |ctx, p: PingManyParams| async move {
            if p.addresses.len() > MAX_BATCH {
                return Err(Error::invalid(format!("At most {MAX_BATCH} servers can be pinged at once")));
            }
            let work = p.addresses.into_iter().map(|a| {
                let ctx = ctx.clone();
                async move {
                    match ping_one(&ctx, &a, p.protocol, p.inline_icon).await {
                        Ok(s) => s,
                        // One bad address must not hide the others.
                        Err(e) => ServerStatus { address: a, error: Some(e), ..Default::default() },
                    }
                }
            });
            Ok(futures_util::stream::iter(work).buffered(PARALLEL).collect::<Vec<_>>().await)
        },
    );
    r.add(
        "servers.resolve",
        Scope::ServersRead,
        "Where an address leads: SRV redirect and IP addresses.",
        |_ctx, p: ResolveParams| async move { resolve(&p.address).await },
    );
}
