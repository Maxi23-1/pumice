//! `tunnels.*`: ways to let friends in.

pub mod bore;
pub mod direct;
pub mod e4mc;
pub mod lan;
pub mod playit;

use crate::model::Server;
use crate::properties::Properties;
use crate::{live, players, ports, process, store};
use direct::{Outside, Router};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use pumice_worlds::servers::ping;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::watch;

const MODULE: &str = "hosting";
const BORE_SECRET: &str = "bore.server";
/// The network does not change every minute, and asking the router takes seconds.
const PROBE_TTL_MS: i64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    /// Same network, no tunnel at all.
    Lan,
    /// A port opened on the home router.
    Direct,
    E4mc,
    Bore,
    Playit,
    Essential,
    Tailscale,
    Radmin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Yes,
    No,
    /// Only trying it will tell.
    Unknown,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TunnelOption {
    pub kind: TunnelKind,
    pub name: String,
    pub about: Text,
    pub pros: Vec<Text>,
    pub cons: Vec<Text>,
    pub available: Availability,
    /// Why it is not available, or what was found out.
    pub reason: Option<Text>,
    /// Who else is involved and what they see. Null when nobody is.
    pub third_party: Option<Text>,
    pub needs_account: bool,
    /// `tunnels.start` works with it. Otherwise it is a link to something to install.
    pub can_start: bool,
    /// What to agree to before the first start. Null when nothing has to be agreed to.
    pub consent: Option<Text>,
    /// The user agreed before.
    pub consented: bool,
    pub url: Option<String>,
    pub address: Option<String>,
    pub recommended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TunnelPhase {
    #[default]
    Connecting,
    /// Something has to be done in the browser. See `action`.
    WaitingForUser,
    Online,
    /// The connection was lost and is being made again.
    Reconnecting,
    Closed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TunnelAction {
    pub label: Text,
    /// To be opened in the browser of the system.
    pub url: String,
}

/// Also the payload of the event topic `tunnel`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    pub kind: TunnelKind,
    /// Server it leads to. Null for a world opened from inside the game.
    pub server: Option<String>,
    /// Port on this computer.
    pub port: u16,
    pub phase: TunnelPhase,
    /// What friends type.
    pub address: Option<String>,
    pub action: Option<TunnelAction>,
    pub note: Option<Text>,
    /// Milliseconds there and back through the tunnel, measured every few minutes.
    pub latency_ms: Option<u32>,
    /// Bytes from players to the server, when known.
    pub received: Option<u64>,
    pub sent: Option<u64>,
    pub connections: Option<u64>,
    pub since: i64,
    pub error: Option<Error>,
}

/// Stored in `settings.modules.hosting`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TunnelSettings {
    /// What the user agreed to, and when.
    consents: BTreeMap<String, i64>,
    bore_server: Option<String>,
    /// Port the relay gave last time, by relay and server. Asked for again, to keep the address.
    bore_ports: BTreeMap<String, u16>,
}

pub struct Active {
    pub port: u16,
    info: Mutex<TunnelStatus>,
    phase: watch::Sender<TunnelPhase>,
    stop: watch::Sender<bool>,
    last_event: Mutex<i64>,
}

#[derive(Default)]
struct Tunnels {
    all: Mutex<HashMap<String, Arc<Active>>>,
    probe: tokio::sync::Mutex<Option<(i64, Reach)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Open,
    Behind(Outside),
    /// The router does not answer, or does not let programs open ports.
    NoRouter,
}

impl Active {
    pub fn set(&self, ctx: &App, f: impl FnOnce(&mut TunnelStatus)) {
        let info = {
            let mut i = self.info.lock();
            f(&mut i);
            i.clone()
        };
        self.phase.send_replace(info.phase);
        if let Some(s) = &info.server {
            ctx.events.emit(Event::HostingChanged { server: s.clone() });
        }
        emit(ctx, &info);
    }

    pub fn traffic(&self, ctx: &App, received: u64, sent: u64, open: u64) {
        let info = {
            let mut i = self.info.lock();
            if (i.received, i.sent, i.connections) == (Some(received), Some(sent), Some(open)) {
                return;
            }
            (i.received, i.sent, i.connections) = (Some(received), Some(sent), Some(open));
            i.clone()
        };
        let now = now_ms();
        let mut last = self.last_event.lock();
        if now - *last >= 1000 {
            *last = now;
            emit(ctx, &info);
        }
    }

    fn status(&self) -> TunnelStatus {
        self.info.lock().clone()
    }
}

fn emit(ctx: &App, info: &TunnelStatus) {
    if let Ok(payload) = serde_json::to_value(info) {
        ctx.events.emit(Event::Custom { topic: "tunnel".into(), payload });
    }
}

fn settings(ctx: &App) -> TunnelSettings {
    ctx.settings.module(MODULE)
}

/// Agreements to a relay are about one relay.
fn consent_key(kind: TunnelKind, relay: &str) -> String {
    match kind {
        TunnelKind::Direct => "direct".into(),
        TunnelKind::Playit => "playit".into(),
        TunnelKind::Bore => format!("bore:{relay}"),
        _ => "friends".into(),
    }
}

// ---------------------------------------------------------------- options

async fn probe(ctx: &App) -> Reach {
    let t = ctx.ext::<Tunnels>();
    let mut cached = t.probe.lock().await;
    if let Some((at, r)) = *cached
        && now_ms() - at < PROBE_TTL_MS
    {
        return r;
    }
    let r = match Router::find().await {
        None => Reach::NoRouter,
        Some(r) => match direct::classify(r.external()) {
            Outside::Public => Reach::Open,
            other => Reach::Behind(other),
        },
    };
    *cached = Some((now_ms(), r));
    r
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TunnelTarget {
    /// Id or exact name of a server.
    pub server: Option<String>,
    /// Port of a world that was opened to the network from inside the game.
    pub port: Option<u16>,
}

/// Name of a target in the table, its server, and its port.
fn resolve(ctx: &App, t: &TunnelTarget) -> Result<(String, Option<Server>, u16)> {
    match (&t.server, t.port) {
        (Some(s), _) => {
            let s = store::find(ctx, s)?;
            Ok((s.id.clone(), Some(s.clone()), s.port))
        }
        (None, Some(p)) if p > 0 => Ok((format!(":{p}"), None, p)),
        _ => Err(Error::invalid("Name a server, or the port of a world that is open to the network")),
    }
}

pub async fn options(ctx: &Ctx, t: &TunnelTarget) -> Result<Vec<TunnelOption>> {
    let (_, _, port) = resolve(ctx, t)?;
    let reach = probe(ctx).await;
    let lan = ports::lan_ip().map(|ip| ports::address(&ip.to_string(), port));
    Ok(list_options(&settings(ctx), reach, lan))
}

fn direct_consent() -> Text {
    text!(
        "tunnels.direct.consent",
        "Pumice asks your router to open a port to this computer, and asks api.ipify.org which address the internet sees. Everyone you give the address to learns your home address on the internet and can connect to the server. The port is closed again when the server stops."
    )
}

fn playit_consent() -> Text {
    text!(
        "tunnels.playit.consent",
        "Pumice downloads the playit agent {version} (8 MB, open source, by Developed Methods LLC) from its official GitHub release and checks it. Then you sign in once on playit.gg, whose terms apply (playit.gg/terms). All traffic between players and your server passes through playit.gg, which sees the addresses of the players.",
        version = playit::VERSION
    )
}

fn friends_consent() -> Text {
    text!(
        "tunnels.friends.consent",
        "Friends reach your server through a free open-source relay: e4mc, and bore.pub when that one does not answer. The relay carries all traffic and sees the addresses of the players. Your home address stays hidden, and nobody promises that the relays always work. Everyone who has the address can try to join."
    )
}

fn bore_consent(relay: &str) -> Text {
    text!(
        "tunnels.bore.consent",
        "All traffic between players and your server passes through the relay {relay}, run by its owner without any guarantee. It sees the addresses of the players, and the port is open to everyone.",
        relay = relay
    )
}

fn list_options(set: &TunnelSettings, reach: Reach, lan: Option<String>) -> Vec<TunnelOption> {
    use Availability::*;
    let agreed = |k: &str| set.consents.contains_key(k);
    let relay = set.bore_server.clone().unwrap_or_else(|| bore::PUBLIC_SERVER.into());
    let (direct, direct_reason) = match reach {
        Reach::Open => (Yes, text!("tunnels.direct.yes", "Your router lets programs open ports.")),
        Reach::Behind(Outside::Private) => (
            No,
            text!(
                "tunnels.direct.doubleNat",
                "There is a second router between yours and the internet, so an open port here would lead nowhere."
            ),
        ),
        Reach::Behind(_) => (
            No,
            text!(
                "tunnels.direct.cgnat",
                "Your internet provider shares one address between many customers, so nobody can connect to you directly."
            ),
        ),
        Reach::NoRouter => (
            No,
            text!("tunnels.direct.noRouter", "Your router does not let programs open ports. UPnP may be switched off in its settings."),
        ),
    };
    let link = |kind, name: &str, url: &str, about, pros, cons, third_party, needs_account| TunnelOption {
        kind,
        name: name.into(),
        about,
        pros,
        cons,
        available: Unknown,
        reason: None,
        third_party: Some(third_party),
        needs_account,
        can_start: false,
        consent: None,
        consented: false,
        url: Some(url.into()),
        address: None,
        recommended: false,
    };
    vec![
        TunnelOption {
            kind: TunnelKind::Lan,
            name: "LAN".into(),
            about: text!(
                "tunnels.lan.about",
                "For friends in the same house. They have to use the same Wi-Fi or cable network as this computer."
            ),
            pros: vec![text!("tunnels.lan.pro", "Nothing to set up, and the fastest there is.")],
            cons: vec![text!(
                "tunnels.lan.con",
                "Does not work over the internet. Windows may ask once whether Java may use the network: allow it."
            )],
            available: if lan.is_some() { Yes } else { No },
            reason: lan.is_none().then(|| text!("tunnels.lan.none", "This computer is not connected to a network.")),
            third_party: None,
            needs_account: false,
            can_start: false,
            consent: None,
            consented: true,
            url: None,
            address: lan,
            recommended: false,
        },
        TunnelOption {
            kind: TunnelKind::E4mc,
            name: "e4mc".into(),
            about: text!("tunnels.e4mc.about", "Gives your server an address that friends type into the normal game."),
            pros: vec![
                text!("tunnels.e4mc.pro", "No account, nothing to install, and it works behind every router."),
                text!("tunnels.playit.pro.ip", "Friends do not learn your home address."),
            ],
            cons: vec![text!(
                "tunnels.e4mc.con",
                "The address is new each time. The service is meant for playing together for a while; for a server that is always open, playit.gg fits better."
            )],
            available: Unknown,
            reason: None,
            third_party: Some(text!("tunnels.e4mc.third", "The relays of e4mc carry all traffic and see the addresses of the players.")),
            needs_account: false,
            can_start: true,
            consent: Some(friends_consent()),
            consented: agreed("friends"),
            url: Some("https://e4mc.link".into()),
            address: None,
            recommended: true,
        },
        TunnelOption {
            kind: TunnelKind::Direct,
            name: "UPnP".into(),
            about: text!(
                "tunnels.direct.about",
                "Friends connect straight to this computer, through a port that Pumice opens on your router."
            ),
            pros: vec![
                text!("tunnels.direct.pro.fast", "The fastest way over the internet."),
                text!("tunnels.direct.pro.free", "No account and no company in between."),
            ],
            cons: vec![
                text!("tunnels.direct.con.ip", "Friends learn your home address on the internet."),
                text!("tunnels.direct.con.router", "Does not work with every router and provider."),
            ],
            available: direct,
            reason: Some(direct_reason),
            third_party: Some(text!(
                "tunnels.direct.third",
                "Nobody carries your traffic. The service api.ipify.org is asked once for your public address."
            )),
            needs_account: false,
            can_start: true,
            consent: Some(direct_consent()),
            consented: agreed("direct"),
            url: None,
            address: None,
            recommended: false,
        },
        TunnelOption {
            kind: TunnelKind::Playit,
            name: "playit.gg".into(),
            about: text!("tunnels.playit.about", "A service made for game servers. Friends get an address that stays the same."),
            pros: vec![
                text!("tunnels.playit.pro.any", "Works behind every router and provider."),
                text!("tunnels.playit.pro.ip", "Friends do not learn your home address."),
            ],
            cons: vec![
                text!("tunnels.playit.con.account", "Needs a free account: you sign in once in the browser."),
                text!("tunnels.playit.con.detour", "The detour adds some delay."),
            ],
            available: if playit::supported() { Yes } else { No },
            reason: (!playit::supported()).then(|| text!("tunnels.playit.none", "There is no agent for this computer.")),
            third_party: Some(text!("tunnels.playit.third", "playit.gg carries all traffic and sees the addresses of the players.")),
            needs_account: true,
            can_start: true,
            consent: Some(playit_consent()),
            consented: agreed("playit"),
            url: Some("https://playit.gg".into()),
            address: None,
            recommended: false,
        },
        TunnelOption {
            kind: TunnelKind::Bore,
            name: "bore".into(),
            about: text!("tunnels.bore.about", "A small open-source relay. Use the public one, or run your own on any rented server."),
            pros: vec![
                text!("tunnels.bore.pro.account", "No account and nothing to download."),
                text!("tunnels.bore.pro.own", "You can run the relay yourself."),
            ],
            cons: vec![
                text!("tunnels.bore.con.port", "The address changes every time with the public relay."),
                text!("tunnels.bore.con.promise", "Nobody promises that the public relay works."),
            ],
            available: Unknown,
            reason: None,
            third_party: Some(text!(
                "tunnels.bore.third",
                "The owner of {relay} carries all traffic and sees the addresses of the players.",
                relay = relay
            )),
            needs_account: false,
            can_start: true,
            consent: Some(bore_consent(&relay)),
            consented: agreed(&consent_key(TunnelKind::Bore, &relay)),
            url: Some("https://github.com/ekzhang/bore".into()),
            address: None,
            recommended: false,
        },
        link(
            TunnelKind::Essential,
            "Essential",
            "https://essential.gg",
            text!("tunnels.essential.about", "A mod with friend lists and invitations into singleplayer worlds."),
            vec![text!("tunnels.essential.pro", "Inviting works from inside the game.")],
            vec![text!("tunnels.essential.con", "Every player needs the mod. It is not open source and has a shop.")],
            text!("tunnels.essential.third", "Essential knows your account and your friends, and helps to connect you."),
            true,
        ),
        link(
            TunnelKind::Tailscale,
            "Tailscale",
            "https://tailscale.com",
            text!("tunnels.tailscale.about", "A private network between your computers and those of your friends."),
            vec![text!("tunnels.tailscale.pro", "Encrypted, and nobody else can reach the server.")],
            vec![text!("tunnels.tailscale.con", "Every player has to install it and sign in.")],
            text!("tunnels.tailscale.third", "Tailscale knows which computers belong to the network, but cannot read the traffic."),
            true,
        ),
        link(
            TunnelKind::Radmin,
            "Radmin VPN",
            "https://www.radmin-vpn.com",
            text!("tunnels.radmin.about", "Makes computers behave as if they were in the same house. Known from older games."),
            vec![text!("tunnels.radmin.pro", "No account needed.")],
            vec![text!("tunnels.radmin.con", "Only for Windows, every player has to install it, and it is not open source.")],
            text!("tunnels.radmin.third", "Famatech, the maker, connects the computers."),
            false,
        ),
    ]
}

// ---------------------------------------------------------------- start and stop

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartTunnelParams {
    /// Id or exact name of a running server.
    #[serde(default)]
    pub server: Option<String>,
    /// Port of a world that was opened to the network from inside the game.
    #[serde(default)]
    pub port: Option<u16>,
    /// Left out: the best relay that needs no account, and another one when it fails.
    #[serde(default)]
    pub kind: Option<TunnelKind>,
    /// The user read `consent` of the option and agrees. Remembered for the next time.
    #[serde(default)]
    pub consent: bool,
    /// Go on although accounts are not checked and nobody has to be invited.
    #[serde(default)]
    pub accept_risk: bool,
    /// bore only: address of the relay. `bore.pub` when left out. Remembered.
    #[serde(default)]
    pub relay: Option<String>,
    /// bore only: password of the relay. Kept in the keychain. Empty removes it.
    #[serde(default)]
    pub relay_password: Option<String>,
}

fn check_relay(r: &str) -> Result<String> {
    let r = r.trim().to_ascii_lowercase();
    let ok = !r.is_empty() && r.len() < 254 && r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    if ok { Ok(r) } else { Err(Error::invalid("The relay has to be a name such as bore.example.com")) }
}

pub async fn start(ctx: &Ctx, p: StartTunnelParams) -> Result<TaskInfo> {
    let (key, server, port) = resolve(ctx, &TunnelTarget { server: p.server.clone(), port: p.port })?;
    let kind = p.kind.unwrap_or(TunnelKind::E4mc);
    if !matches!(kind, TunnelKind::Direct | TunnelKind::Playit | TunnelKind::Bore | TunnelKind::E4mc) {
        return Err(Error::unsupported("Pumice cannot start this for you").hint("Open its page and follow the instructions there."));
    }
    let set = settings(ctx);
    let relay = match &p.relay {
        Some(r) => check_relay(r)?,
        None => set.bore_server.clone().unwrap_or_else(|| bore::PUBLIC_SERVER.into()),
    };
    let agreement = consent_key(kind, &relay);
    if !p.consent && !set.consents.contains_key(&agreement) {
        let what = match kind {
            TunnelKind::Direct => direct_consent(),
            TunnelKind::Playit => playit_consent(),
            TunnelKind::Bore => bore_consent(&relay),
            _ => friends_consent(),
        };
        return Err(Error::denied("This needs your agreement first")
            .key("error.tunnels.consent")
            .hint(what.en.clone())
            .details(json!({ "needs": "consent", "text": what })));
    }
    if let Some(s) = &server {
        process::attach(ctx, s).await;
        if !live::of(ctx, &s.id).is_active() {
            return Err(process::not_running());
        }
        let props = Properties::load(&store::dir(ctx, &s.id).join("server.properties"))?;
        let whitelist = props.flag("white-list", false);
        if !props.flag("online-mode", true) && !whitelist && !p.accept_risk {
            let what = players::offline_warning(false);
            return Err(Error::conflict("This server is open to everyone, under any name")
                .key("error.tunnels.offline")
                .hint(what.en.clone())
                .details(json!({ "needs": "acceptRisk", "text": what })));
        }
    } else if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_err() {
        return Err(Error::not_found(format!("Nothing is listening on port {port}"))
            .hint("Open the world to LAN in the pause menu of the game first."));
    }
    if p.consent || p.relay.is_some() {
        ctx.settings.set_module(MODULE, &{
            let mut s = settings(ctx);
            if p.consent {
                s.consents.insert(agreement, now_ms());
            }
            if p.relay.is_some() {
                s.bore_server = Some(relay.clone());
            }
            s
        })?;
    }
    if let Some(pw) = &p.relay_password {
        if pw.is_empty() {
            pumice_accounts::secrets::delete(ctx, BORE_SECRET).await?;
        } else {
            pumice_accounts::secrets::put(ctx, BORE_SECRET, pw.clone().into()).await?;
        }
    }

    let active = Arc::new(Active {
        port,
        info: Mutex::new(TunnelStatus {
            kind,
            server: server.as_ref().map(|s| s.id.clone()),
            port,
            phase: TunnelPhase::Connecting,
            address: None,
            action: None,
            note: None,
            latency_ms: None,
            received: None,
            sent: None,
            connections: None,
            since: now_ms(),
            error: None,
        }),
        phase: watch::channel(TunnelPhase::Connecting).0,
        stop: watch::channel(false).0,
        last_event: Mutex::new(0),
    });
    {
        let t = ctx.ext::<Tunnels>();
        let mut all = t.all.lock();
        if all.get(&key).is_some_and(|a| !matches!(a.info.lock().phase, TunnelPhase::Closed | TunnelPhase::Failed)) {
            return Err(Error::conflict("There already is a tunnel").hint("Close it first."));
        }
        all.insert(key.clone(), active.clone());
    }
    // Friends get in while one of these works.
    let mut ways = vec![Way::E4mc(None), Way::E4mc(Some(e4mc::OTHERS[0])), Way::E4mc(Some(e4mc::OTHERS[1]))];
    match p.kind {
        Some(TunnelKind::Bore) => ways = vec![Way::Bore { host: relay, key }],
        Some(_) => {}
        // Somebody who runs a relay wants it to be used.
        None if relay != bore::PUBLIC_SERVER => ways.insert(0, Way::Bore { host: relay, key }),
        None => ways.push(Way::Bore { host: relay, key }),
    }
    let title = match &server {
        Some(s) => text!("tunnels.task.server", "Opening {name} to friends", name = s.name),
        None => text!("tunnels.task.world", "Opening your world to friends"),
    };
    let mut spec = TaskSpec::new("tunnels.start", title);
    if let Some(s) = &server {
        spec = spec.subject(&s.id);
    }
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move {
        let mut phase = active.phase.subscribe();
        tokio::spawn(drive(ctx.clone(), active.clone(), kind, ways, task.clone()));
        let done = tokio::select! {
            r = phase.wait_for(|p| matches!(p, TunnelPhase::Online | TunnelPhase::Closed | TunnelPhase::Failed)) => r.map(|p| *p).unwrap_or(TunnelPhase::Closed),
            _ = task.cancelled() => {
                active.stop.send_replace(true);
                return Err(Error::cancelled());
            }
        };
        let status = active.status();
        match done {
            TunnelPhase::Online => Ok(status),
            TunnelPhase::Failed => Err(status.error.unwrap_or_else(|| Error::external("The tunnel could not be opened"))),
            _ => Err(Error::cancelled()),
        }
    }))
}

/// Run a tunnel until it is closed, whatever the kind, and note how it ended.
async fn drive(ctx: Ctx, active: Arc<Active>, kind: TunnelKind, ways: Vec<Way>, task: TaskCtx) {
    let mut stop = active.stop.subscribe();
    let result = if kind == TunnelKind::Direct {
        // Has to close the port when it is told to stop, so it cannot just be dropped.
        run_direct(&ctx, &active, &task, stop).await
    } else {
        let work = async {
            match kind {
                TunnelKind::Playit => playit::run(&ctx, &active, &task).await,
                _ => run_relays(&ctx, &active, ways, &task).await,
            }
        };
        tokio::select! {
            r = work => r,
            _ = async { let _ = stop.wait_for(|s| *s).await; } => Ok(()),
        }
    };
    active.set(&ctx, |i| {
        i.address = None;
        i.action = None;
        i.connections = None;
        match result {
            Ok(()) => i.phase = TunnelPhase::Closed,
            Err(e) => {
                i.phase = TunnelPhase::Failed;
                i.error = Some(e);
            }
        }
    });
}

async fn run_direct(ctx: &Ctx, active: &Active, task: &TaskCtx, mut stop: watch::Receiver<bool>) -> Result<()> {
    task.stage(text!("tunnels.stage.router", "Asking the router"));
    let router = Router::find().await.ok_or_else(|| {
        Error::unsupported("Your router does not let programs open ports")
            .key("error.tunnels.noRouter")
            .hint("Turn on UPnP in the settings of the router, or use another way.")
    })?;
    match direct::classify(router.external()) {
        Outside::Public => {}
        other => return Err(direct::unreachable(other)),
    }
    let (outside, public) = tokio::join!(direct::seen_from_outside(ctx), router.open(active.port, active.port));
    let public = public?;
    // An IPv6 answer says nothing about the IPv4 address of the router.
    if outside.is_some_and(|ip| ip.is_ipv4() && ip != router.external()) {
        router.close(active.port, public).await;
        return Err(direct::unreachable(Outside::Shared));
    }
    active.set(ctx, |i| {
        i.phase = TunnelPhase::Online;
        i.address = Some(ports::address(&router.external().to_string(), public));
        i.note = Some(text!("tunnels.direct.note", "If friends cannot join, allow Java in the firewall of this computer."));
    });
    loop {
        let stopped = async { drop(stop.wait_for(|s| *s).await) };
        if tokio::time::timeout(direct::RENEW, stopped).await.is_ok() {
            router.close(active.port, public).await;
            return Ok(());
        }
        if let Err(e) = router.open(active.port, public).await {
            tracing::warn!("the open port was not renewed: {e}");
        }
    }
}

/// A relay that needs no account.
#[derive(Debug, Clone, PartialEq)]
enum Way {
    /// A certain relay of e4mc, or the nearest one.
    E4mc(Option<&'static str>),
    /// `key` tells the servers of this computer apart.
    Bore { host: String, key: String },
}

/// An open connection to a relay.
enum Carrier {
    E4mc(e4mc::Session),
    Bore(Arc<bore::Relay>, tokio::io::BufReader<tokio::net::TcpStream>),
}

impl Way {
    fn kind(&self) -> TunnelKind {
        match self {
            Self::E4mc(_) => TunnelKind::E4mc,
            Self::Bore { .. } => TunnelKind::Bore,
        }
    }

    /// Connect, and say which address friends type.
    async fn open(&self, ctx: &Ctx) -> Result<(Carrier, String)> {
        match self {
            Self::E4mc(host) => {
                let at = match host {
                    Some(h) => e4mc::Broker { host: h.to_string(), port: e4mc::PORT },
                    None => e4mc::broker(ctx).await?,
                };
                let s = e4mc::connect(&at, e4mc::tls()?).await?;
                let address = s.domain.clone();
                Ok((Carrier::E4mc(s), address))
            }
            Self::Bore { host, key } => {
                let secret = if host == bore::PUBLIC_SERVER {
                    None
                } else {
                    pumice_accounts::secrets::get(ctx, BORE_SECRET).await?.map(|s| s.into_inner())
                };
                let relay = Arc::new(bore::Relay { host: host.clone(), control: bore::CONTROL_PORT, secret });
                let name = format!("{host}/{key}");
                let old = settings(ctx).bore_ports.get(&name).copied().unwrap_or(0);
                // The old port first, so that the address stays the same.
                let (stream, port) = match relay.hello(old).await {
                    Err(e) if old != 0 && e.code == ErrorCode::External => relay.hello(0).await?,
                    r => r?,
                };
                if port != old {
                    let mut s = settings(ctx);
                    s.bore_ports.insert(name, port);
                    ctx.settings.set_module(MODULE, &s)?;
                }
                Ok((Carrier::Bore(relay, stream), ports::address(host, port)))
            }
        }
    }
}

impl Carrier {
    async fn serve(self, local: u16, traffic: Arc<bore::Traffic>) -> Error {
        match self {
            Self::E4mc(s) => s.serve(local, traffic).await,
            Self::Bore(r, stream) => r.serve(stream, local, traffic).await,
        }
    }
}

/// Seconds between rounds of tries while no relay answers.
const WAITS: [u64; 7] = [1, 3, 10, 20, 30, 60, 60];

/// Stay reachable: use the first relay that works, go on to the next one when it stops working, and
/// come back after the network was gone.
async fn run_relays(ctx: &Ctx, active: &Arc<Active>, mut ways: Vec<Way>, task: &TaskCtx) -> Result<()> {
    task.stage(text!("tunnels.stage.connecting", "Connecting"));
    let traffic = Arc::new(bore::Traffic::default());
    let mut last_address: Option<String> = None;
    let mut round = 0;
    loop {
        let mut problem = None;
        let mut opened = None;
        for (i, w) in ways.iter().enumerate() {
            match w.open(ctx).await {
                Ok(o) => {
                    opened = Some((i, o));
                    break;
                }
                Err(e) => {
                    tracing::info!("{w:?} did not work: {e}");
                    // The first one is the one people expect to work.
                    problem.get_or_insert(e);
                }
            }
        }
        let Some((i, (carrier, address))) = opened else {
            let e = problem.unwrap_or_else(|| Error::internal("There is no relay to use"));
            // Right after the click a clear answer is worth more than patience.
            if (last_address.is_none() && round > 0) || round >= WAITS.len() {
                return Err(e);
            }
            tokio::time::sleep(Duration::from_secs(WAITS[round])).await;
            round += 1;
            continue;
        };
        let moved = last_address.as_ref().is_some_and(|a| *a != address);
        active.set(ctx, |s| {
            s.kind = ways[i].kind();
            s.phase = TunnelPhase::Online;
            s.address = Some(address.clone());
            s.latency_ms = None;
            s.note = moved
                .then(|| text!("tunnels.moved", "The connection was lost and the address is a new one. Send it to your friends again."));
        });
        last_address = Some(address.clone());
        let count = async {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let n = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
                active.traffic(ctx, n(&traffic.received), n(&traffic.sent), n(&traffic.open));
            }
        };
        let since = std::time::Instant::now();
        let (lost, broken) = tokio::select! {
            e = carrier.serve(active.port, traffic.clone()) => (e, false),
            e = keep_measuring(ctx, active, &address) => (e, true),
            () = count => return Ok(()),
        };
        tracing::info!("the relay is gone: {lost}");
        active.set(ctx, |i| i.phase = TunnelPhase::Reconnecting);
        if broken || since.elapsed() < Duration::from_secs(30) {
            // Connected, but of no use. The others get their turn.
            let w = ways.remove(i);
            ways.push(w);
            tokio::time::sleep(Duration::from_secs(WAITS[round.min(WAITS.len() - 1)])).await;
            round += 1;
            if round > WAITS.len() {
                return Err(lost);
            }
        } else {
            round = 0;
        }
    }
}

/// Ask through the public address the way a friend's game does, and compare the answer with the one
/// on this computer: relays answer by themselves for a name they do not know.
async fn knock(address: &str, port: u16) -> Result<(ping::ServerStatus, bool)> {
    /// Relays refuse the number that stands for "any version".
    const PROTOCOL: i32 = 769;
    let local = format!("127.0.0.1:{port}");
    let (outside, home) = tokio::join!(ping::ping(address, Some(PROTOCOL)), ping::ping(&local, Some(PROTOCOL)));
    let (mut outside, at_home) = (outside?, home.ok().filter(|h| h.online));
    outside.online &= at_home.as_ref().is_none_or(|h| h.version == outside.version);
    Ok((outside, at_home.is_some()))
}

/// Join through the public address now and then, the way a friend would. Ends when that fails
/// although the server answers on this computer.
async fn keep_measuring(ctx: &Ctx, active: &Active, address: &str) -> Error {
    const EVERY: Duration = Duration::from_secs(180);
    const TRIES: u32 = 4;
    let mut failed = 0;
    tokio::time::sleep(Duration::from_secs(1)).await;
    loop {
        let wait = match knock(address, active.port).await {
            Ok((p, true)) if p.online => {
                failed = 0;
                active.set(ctx, |i| i.latency_ms = p.latency_ms);
                EVERY
            }
            // A server that still loads its world answers nobody.
            Ok((_, false)) => Duration::from_secs(5),
            _ => {
                failed += 1;
                if failed >= TRIES {
                    return Error::external("The relay takes the address but passes nobody on");
                }
                Duration::from_secs(4)
            }
        };
        tokio::time::sleep(wait).await;
    }
}

pub async fn stop(ctx: &Ctx, t: &TunnelTarget) -> Result<()> {
    let (key, ..) = resolve(ctx, t)?;
    let found = ctx.ext::<Tunnels>().all.lock().get(&key).cloned();
    let Some(a) = found else { return Err(Error::not_found("There is no tunnel to close")) };
    close(&a).await;
    ctx.ext::<Tunnels>().all.lock().retain(|k, _| *k != key);
    Ok(())
}

async fn close(a: &Active) {
    a.stop.send_replace(true);
    let mut phase = a.phase.subscribe();
    let ended = phase.wait_for(|p| matches!(p, TunnelPhase::Closed | TunnelPhase::Failed));
    let _ = tokio::time::timeout(Duration::from_secs(8), ended).await;
}

/// Tunnels end with their server. A server that is about to start again keeps its address.
pub async fn server_stopped(ctx: &Ctx, server: &str, comes_back: bool) {
    let found = ctx.ext::<Tunnels>().all.lock().get(server).cloned();
    if let Some(a) = found
        && !comes_back
    {
        close(&a).await;
        ctx.ext::<Tunnels>().all.lock().remove(server);
    }
}

pub async fn stop_all(ctx: &Ctx) {
    let all: Vec<_> = ctx.ext::<Tunnels>().all.lock().drain().map(|(_, a)| a).collect();
    futures_util::future::join_all(all.iter().map(|a| close(a))).await;
}

pub fn address_of(ctx: &App, server: &str) -> Option<String> {
    ctx.ext::<Tunnels>().all.lock().get(server).and_then(|a| a.info.lock().address.clone())
}

pub fn status(ctx: &App) -> Vec<TunnelStatus> {
    let mut v: Vec<_> = ctx.ext::<Tunnels>().all.lock().values().map(|a| a.status()).collect();
    v.sort_by_key(|s| s.since);
    v
}

/// Take back an agreement, with everything that came with it.
pub async fn forget(ctx: &Ctx, kind: TunnelKind) -> Result<()> {
    let running: Vec<_> = ctx.ext::<Tunnels>().all.lock().values().filter(|a| a.info.lock().kind == kind).cloned().collect();
    futures_util::future::join_all(running.iter().map(|a| close(a))).await;
    let mut s = settings(ctx);
    match kind {
        TunnelKind::Direct => drop(s.consents.remove("direct")),
        TunnelKind::Playit => {
            s.consents.remove("playit");
            playit::forget(ctx).await?;
        }
        TunnelKind::Bore => {
            s.consents.retain(|k, _| !k.starts_with("bore:"));
            s.bore_server = None;
            s.bore_ports.clear();
            pumice_accounts::secrets::delete(ctx, BORE_SECRET).await?;
        }
        TunnelKind::E4mc => drop(s.consents.remove("friends")),
        _ => return Ok(()),
    }
    ctx.settings.set_module(MODULE, &s)
}

// ---------------------------------------------------------------- test

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TunnelTest {
    pub address: String,
    pub reachable: bool,
    pub latency_ms: Option<u32>,
    pub players_online: Option<i64>,
    pub version: Option<String>,
    pub explanation: Text,
}

/// Knock on the public address the way the game does.
pub async fn test(ctx: &Ctx, t: &TunnelTarget) -> Result<TunnelTest> {
    let (key, server, port) = resolve(ctx, t)?;
    let active = ctx.ext::<Tunnels>().all.lock().get(&key).cloned();
    let info = active.as_ref().map(|a| a.status());
    let address = info
        .as_ref()
        .and_then(|i| i.address.clone())
        .ok_or_else(|| Error::conflict("There is no public address yet").hint("Open a tunnel first."))?;
    if let Some(s) = &server
        && live::of(ctx, &s.id).phase() != crate::model::ServerPhase::Running
    {
        return Err(Error::conflict("The server is not ready yet").hint("Wait until it has started."));
    }
    let (r, at_home) = knock(&address, port).await?;
    if let (Some(a), Some(_)) = (&active, r.latency_ms) {
        a.set(ctx, |i| i.latency_ms = r.latency_ms);
    }
    let explanation = explain(r.online, at_home, info.map(|i| i.kind), &address);
    Ok(TunnelTest {
        address,
        reachable: r.online,
        latency_ms: r.latency_ms,
        players_online: r.players.map(|p| p.online),
        version: r.version,
        explanation,
    })
}

fn explain(online: bool, at_home: bool, kind: Option<TunnelKind>, address: &str) -> Text {
    if online {
        return text!("tunnels.test.ok", "It works. Friends can join at {address}.", address = address);
    }
    if !at_home {
        return text!("tunnels.test.local", "The server does not even answer on this computer, so the tunnel is not the problem.");
    }
    if kind == Some(TunnelKind::Direct) {
        return text!(
            "tunnels.test.direct",
            "The server works, but its public address did not answer from here. Many routers cannot connect to themselves, so ask a friend to try. If it fails for them too, allow Java in the firewall, or use another way."
        );
    }
    text!(
        "tunnels.test.relay",
        "The server works, but the tunnel did not pass the connection on. New addresses can take a minute. Try again, then close the tunnel and open it again."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_follow_the_network() {
        let set = TunnelSettings { consents: BTreeMap::from([("bore:bore.pub".into(), 1)]), ..Default::default() };
        let find = |v: &[TunnelOption], k| v.iter().find(|o| o.kind == k).unwrap().clone();
        let v = list_options(&set, Reach::Open, Some("192.168.1.2".into()));
        assert_eq!(v[0].kind, TunnelKind::Lan);
        // Never the one that shows the home address.
        assert_eq!(v.iter().filter(|o| o.recommended).map(|o| o.kind).collect::<Vec<_>>(), [TunnelKind::E4mc]);
        assert!(!find(&v, TunnelKind::E4mc).needs_account && find(&v, TunnelKind::E4mc).can_start);
        assert!(find(&v, TunnelKind::Bore).consented && !find(&v, TunnelKind::Playit).consented);
        let v = list_options(&set, Reach::Behind(Outside::Shared), None);
        assert_eq!(find(&v, TunnelKind::Direct).available, Availability::No);
        assert_eq!(find(&v, TunnelKind::Direct).reason.unwrap().key, "tunnels.direct.cgnat");
        // Whatever involves somebody else says who.
        assert!(v.iter().filter(|o| o.kind != TunnelKind::Lan).all(|o| o.third_party.is_some()));
        assert!(v.iter().filter(|o| o.can_start).all(|o| o.consent.is_some()));
        let own = TunnelSettings { bore_server: Some("my.relay".into()), ..set };
        assert!(!find(&list_options(&own, Reach::NoRouter, None), TunnelKind::Bore).consented, "an agreement is about one relay");
    }

    #[test]
    fn relay_names() {
        assert_eq!(check_relay(" Bore.Example.com ").unwrap(), "bore.example.com");
        for bad in ["", "a b", "http://x", "x:7835", "x/y"] {
            assert!(check_relay(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn explanations() {
        assert_eq!(explain(true, true, None, "x").key, "tunnels.test.ok");
        assert_eq!(explain(false, false, Some(TunnelKind::Direct), "x").key, "tunnels.test.local");
        assert_eq!(explain(false, true, Some(TunnelKind::Direct), "x").key, "tunnels.test.direct");
        assert_eq!(explain(false, true, Some(TunnelKind::Playit), "x").key, "tunnels.test.relay");
    }
}
