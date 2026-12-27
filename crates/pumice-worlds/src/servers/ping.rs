//! Server List Ping: the modern protocol, then the legacy one for 1.6 and older.

use super::address::{Address, DEFAULT_PORT};
use super::motd::Motd;
use super::srv;
use pumice_base::prelude::*;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

const CONNECT: Duration = Duration::from_secs(3);
const TOTAL: Duration = Duration::from_secs(6);
const MAX_PACKET: usize = 2 * 1024 * 1024;
const MAX_FAVICON: usize = 512 * 1024;
const MAX_SAMPLE: usize = 100;
const MAX_MODS: usize = 2000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// Host and port as asked, without address properties.
    pub address: String,
    pub online: bool,
    /// Why it could not be reached.
    pub error: Option<Error>,
    /// Where the connection went, after an SRV redirect.
    pub host: String,
    pub port: u16,
    pub motd: Motd,
    pub players: Option<PlayerCount>,
    /// Text such as `Paper 1.21.4`; proxies put anything here.
    pub version: Option<String>,
    /// Protocol number. -1 when the server does not say.
    pub protocol: Option<i32>,
    pub latency_ms: Option<u32>,
    /// `data:image/png;base64,...`. Left out unless `inlineIcon` was set; use `icon` instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
    /// Asset address of the icon.
    pub icon: Option<String>,
    /// Loader information, when the server exposes it.
    pub mods: Option<ServerMods>,
    /// Chat messages must be signed.
    pub enforces_secure_chat: Option<bool>,
    /// Contact details published by the owner (26.4 and later).
    pub contact: Option<String>,
    /// Answered only the protocol of 1.6 and older.
    pub legacy: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerCount {
    pub online: i64,
    pub max: i64,
    /// Some players, or lines of advertising. May be empty.
    pub sample: Vec<PlayerSample>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerSample {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ServerMods {
    /// `forge`, `neoforge` or `fml` (1.12 and older).
    pub loader: String,
    pub mods: Vec<ServerMod>,
    /// The server left some out to keep the answer small.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ServerMod {
    pub id: String,
    /// Empty when the client does not need the mod.
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ResolvedAddress {
    pub host: String,
    pub port: u16,
    /// Redirected by an SRV record.
    pub srv: bool,
    pub ips: Vec<String>,
}

/// Follow the SRV record, if there is one, the way the game does.
async fn redirect(a: &Address) -> Option<(String, u16)> {
    if a.port != DEFAULT_PORT || a.is_ip() || !a.host.contains('.') {
        return None;
    }
    srv::lookup(&a.host).await
}

pub async fn resolve(address: &str) -> Result<ResolvedAddress> {
    let a = Address::parse(address)?;
    let found = redirect(&a).await;
    let srv = found.is_some();
    let (host, port) = found.unwrap_or((a.host, a.port));
    let ips = tokio::net::lookup_host((host.as_str(), port)).await.map_err(|_| unknown_host(&host))?;
    let mut ips: Vec<_> = ips.map(|i| i.ip().to_string()).collect();
    ips.dedup();
    Ok(ResolvedAddress { host, port, srv, ips })
}

fn unknown_host(host: &str) -> Error {
    Error::network(format!("The address {host} does not exist")).key("error.servers.unknownHost").hint("Check the spelling.")
}

/// Ask a server for its status. Fails only when the address is malformed; a server that does not
/// answer is a status with `online: false` and an `error`.
pub async fn ping(address: &str, protocol: Option<i32>) -> Result<ServerStatus> {
    let a = Address::parse(address)?;
    let base = ServerStatus { address: a.public(), host: a.host.clone(), port: a.port, ..Default::default() };
    Ok(match timeout(TOTAL, ask(&a, protocol.unwrap_or(-1))).await {
        Ok(Ok(s)) => ServerStatus { address: base.address, online: true, ..s },
        Ok(Err(e)) => ServerStatus { error: Some(e), ..base },
        Err(_) => ServerStatus { error: Some(no_answer()), ..base },
    })
}

fn no_answer() -> Error {
    Error::network("The server did not answer").key("error.servers.noAnswer").hint("It may be offline or starting.")
}

async fn ask(a: &Address, protocol: i32) -> Result<ServerStatus> {
    let (host, port) = redirect(a).await.unwrap_or((a.host.clone(), a.port));
    let mut stream = connect(&host, port).await?;
    // The name the player typed: proxies choose the backend with it.
    let shown = match &a.props {
        Some(p) => format!("{}?{p}", a.host),
        None => a.host.clone(),
    };
    // -1 asks for no version in particular. The relays of e4mc only pass on real ones, such as that of 1.21.4.
    let protocol = if protocol == -1 && a.host.to_ascii_lowercase().ends_with(".e4mc.link") { 769 } else { protocol };
    let modern = match timeout(TOTAL / 2, modern(&mut stream, &shown, port, protocol)).await {
        Ok(r) => r,
        Err(_) => Err(no_answer()),
    };
    drop(stream);
    let mut status = match modern {
        Ok(s) => s,
        // Old servers close the connection, or answer something else.
        Err(e) => match connect(&host, port).await {
            Ok(mut s) => match timeout(CONNECT, legacy(&mut s, &a.host, port)).await {
                Ok(Ok(s)) => s,
                _ => return Err(e),
            },
            Err(_) => return Err(e),
        },
    };
    (status.host, status.port) = (host, port);
    Ok(status)
}

async fn connect(host: &str, port: u16) -> Result<TcpStream> {
    let addrs: Vec<_> = timeout(CONNECT, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| Error::network("The address could not be looked up in time"))?
        .map_err(|_| unknown_host(host))?
        .collect();
    let stream = match timeout(CONNECT, TcpStream::connect(&addrs[..])).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            return Err(Error::network("The server is offline")
                .key("error.servers.refused")
                .hint("Nothing is listening at that address and port."));
        }
        Ok(Err(e)) => return Err(Error::network(format!("Could not connect: {e}"))),
        Err(_) => return Err(no_answer()),
    };
    stream.set_nodelay(true)?;
    Ok(stream)
}

fn varint(out: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn packet(body: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    varint(&mut out, body.len() as i32);
    out.extend(body);
    out
}

fn protocol_error() -> Error {
    Error::external("The server sent an answer that is not a Minecraft status")
}

async fn read_varint(s: &mut TcpStream) -> Result<i32> {
    let mut v = 0u32;
    for i in 0..5 {
        let b = s.read_u8().await.map_err(closed)?;
        v |= u32::from(b & 0x7F) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(v as i32);
        }
    }
    Err(protocol_error())
}

fn closed(_: std::io::Error) -> Error {
    Error::network("The server closed the connection without answering").key("error.servers.closed")
}

async fn read_packet(s: &mut TcpStream) -> Result<Vec<u8>> {
    let n = usize::try_from(read_varint(s).await?).ok().filter(|n| (1..=MAX_PACKET).contains(n)).ok_or_else(protocol_error)?;
    let mut buf = vec![0; n];
    s.read_exact(&mut buf).await.map_err(closed)?;
    Ok(buf)
}

/// Reader over a finished packet.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn varint(&mut self) -> Option<i32> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            v |= u32::from(b & 0x7F) << (7 * i);
            if b & 0x80 == 0 {
                return Some(v as i32);
            }
        }
        None
    }
    fn string(&mut self) -> Option<String> {
        let n = usize::try_from(self.varint()?).ok()?;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

async fn modern(s: &mut TcpStream, host: &str, port: u16, protocol: i32) -> Result<ServerStatus> {
    let mut hello = vec![0];
    varint(&mut hello, protocol);
    varint(&mut hello, host.len() as i32);
    hello.extend(host.as_bytes());
    hello.extend(port.to_be_bytes());
    hello.push(1);
    let mut out = packet(&hello);
    out.extend(packet(&[0]));
    let sent = Instant::now();
    s.write_all(&out).await.map_err(closed)?;
    let body = read_packet(s).await?;
    let mut latency = sent.elapsed();
    let mut b = Bytes(&body);
    let text = (b.varint() == Some(0)).then(|| b.string()).flatten().ok_or_else(protocol_error)?;
    let json: Value = serde_json::from_str(&text).map_err(|_| protocol_error())?;
    let mut status = parse_status(&json);

    // The answer above includes the server's own work; this measures only the trip.
    let probe = async {
        let mut p = vec![1];
        p.extend(now_ms().to_be_bytes());
        let sent = Instant::now();
        s.write_all(&packet(&p)).await.ok()?;
        let back = read_packet(s).await.ok()?;
        (back == p).then(|| sent.elapsed())
    };
    if let Ok(Some(t)) = timeout(Duration::from_secs(2), probe).await {
        latency = t;
    }
    status.latency_ms = Some(millis(latency));
    Ok(status)
}

fn millis(d: Duration) -> u32 {
    u32::try_from(d.as_millis()).unwrap_or(u32::MAX).max(1)
}

/// Every field is optional, and a broken one never spoils the others.
pub fn parse_status(v: &Value) -> ServerStatus {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(|s| s.chars().take(256).collect::<String>());
    let version = v.get("version");
    let players = v.get("players").filter(|p| p.is_object()).map(|p| {
        let n = |k: &str| p.get(k).and_then(|n| n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))).unwrap_or(0);
        let sample = p.get("sample").and_then(Value::as_array).into_iter().flatten().take(MAX_SAMPLE);
        PlayerCount {
            online: n("online"),
            max: n("max"),
            sample: sample
                .filter_map(|s| Some(PlayerSample { name: text(s.get("name"))?, id: text(s.get("id")).unwrap_or_default() }))
                .collect(),
        }
    });
    ServerStatus {
        motd: v.get("description").map(Motd::from_json).unwrap_or_default(),
        players,
        version: text(version.and_then(|v| v.get("name"))),
        protocol: version.and_then(|v| v.get("protocol")).and_then(Value::as_i64).and_then(|p| i32::try_from(p).ok()),
        favicon: v.get("favicon").and_then(Value::as_str).and_then(clean_favicon),
        mods: mods(v),
        enforces_secure_chat: v.get("enforcesSecureChat").and_then(Value::as_bool),
        contact: text(v.get("contact")),
        ..Default::default()
    }
}

/// Only PNG data, without the line breaks some servers add.
fn clean_favicon(s: &str) -> Option<String> {
    if s.len() > MAX_FAVICON {
        return None;
    }
    let data: String = s.strip_prefix("data:image/png;base64,")?.chars().filter(|c| !c.is_whitespace()).collect();
    let ok = !data.is_empty() && data.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c));
    ok.then(|| format!("data:image/png;base64,{data}"))
}

fn mods(v: &Value) -> Option<ServerMods> {
    let field = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).map(str::to_string);
    if let Some(f) = v.get("forgeData") {
        if let Some((mods, truncated)) = f.get("d").and_then(Value::as_str).and_then(unpack_forge) {
            return Some(ServerMods { loader: "forge".into(), mods, truncated });
        }
        let list = f.get("mods").and_then(Value::as_array).into_iter().flatten().take(MAX_MODS);
        let mods = list
            .filter_map(|m| {
                // Forge marks server-only mods with a joke version, "OHNOES" and many screaming faces.
                let version = field(m, "modmarker").filter(|v| !v.starts_with("OHNOES")).unwrap_or_default();
                Some(ServerMod { id: field(m, "modId")?, version })
            })
            .collect();
        let truncated = f.get("truncated").and_then(Value::as_bool).unwrap_or(false);
        return Some(ServerMods { loader: "forge".into(), mods, truncated });
    }
    if let Some(m) = v.get("modinfo") {
        let list = m.get("modList").and_then(Value::as_array).into_iter().flatten().take(MAX_MODS);
        let mods =
            list.filter_map(|m| Some(ServerMod { id: field(m, "modid")?, version: field(m, "version").unwrap_or_default() })).collect();
        return Some(ServerMods { loader: "fml".into(), mods, truncated: false });
    }
    // NeoForge only says that it is there.
    (v.get("isModded").and_then(Value::as_bool) == Some(true)).then(|| ServerMods { loader: "neoforge".into(), ..Default::default() })
}

/// Forge since 1.18.2 packs its mod list as bytes, 15 bits per character: two characters of
/// length, then the data.
fn unpack_forge(s: &str) -> Option<(Vec<ServerMod>, bool)> {
    let mut chars = s.chars().map(|c| c as u32);
    let size = (chars.next()? & 0x7FFF | (chars.next()? & 0x7FFF) << 15) as usize;
    let mut data = Vec::with_capacity(size.min(MAX_PACKET));
    let (mut acc, mut bits) = (0u32, 0);
    for c in chars {
        acc |= (c & 0x7FFF) << bits;
        bits += 15;
        while bits >= 8 {
            data.push(acc as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    if data.len() < size {
        data.push(acc as u8);
    }
    let mut b = Bytes(data.get(..size)?);
    let truncated = b.u8()? != 0;
    let count = usize::from(b.u8()?) << 8 | usize::from(b.u8()?);
    let mut out = vec![];
    for _ in 0..count.min(MAX_MODS) {
        let flags = b.varint()?;
        let id = b.string()?;
        let version = if flags & 1 != 0 { String::new() } else { b.string()? };
        for _ in 0..flags >> 1 {
            // Channel name, version, required
            b.string()?;
            b.string()?;
            b.u8()?;
        }
        out.push(ServerMod { id, version });
    }
    Some((out, truncated))
}

/// `FE 01 FA`, understood by 1.6; older servers only look at the first byte or two.
async fn legacy(s: &mut TcpStream, host: &str, port: u16) -> Result<ServerStatus> {
    let utf16 = |t: &str| t.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
    let name = utf16(host);
    let mut out = vec![0xFE, 0x01, 0xFA, 0, 11];
    out.extend(utf16("MC|PingHost"));
    out.extend((7 + name.len() as u16).to_be_bytes());
    out.push(127);
    out.extend((name.len() as u16 / 2).to_be_bytes());
    out.extend(name);
    out.extend(i32::from(port).to_be_bytes());
    let sent = Instant::now();
    s.write_all(&out).await.map_err(closed)?;
    if s.read_u8().await.map_err(closed)? != 0xFF {
        return Err(protocol_error());
    }
    let n = s.read_u16().await.map_err(closed)?;
    let mut buf = vec![0; usize::from(n) * 2];
    s.read_exact(&mut buf).await.map_err(closed)?;
    let units: Vec<u16> = buf.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
    let mut status = parse_legacy(&String::from_utf16_lossy(&units)).ok_or_else(protocol_error)?;
    status.latency_ms = Some(millis(sent.elapsed()));
    Ok(status)
}

fn parse_legacy(s: &str) -> Option<ServerStatus> {
    let count = |online: &str, max: &str| Some(PlayerCount { online: online.parse().ok()?, max: max.parse().ok()?, sample: vec![] });
    let base = ServerStatus { legacy: true, ..Default::default() };
    if let Some(rest) = s.strip_prefix("§1\0") {
        let mut f = rest.split('\0');
        let (protocol, version, motd) = (f.next()?, f.next()?, f.next()?);
        return Some(ServerStatus {
            protocol: protocol.parse().ok(),
            version: Some(version.to_string()),
            motd: Motd::from_legacy(motd),
            players: Some(count(f.next()?, f.next()?)?),
            ..base
        });
    }
    // Beta 1.8 to 1.3. The description may contain § itself.
    let mut f = s.rsplitn(3, '§');
    let (max, online, motd) = (f.next()?, f.next()?, f.next()?);
    Some(ServerStatus { motd: Motd::from_legacy(motd), players: Some(count(online, max)?), ..base })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn serve_modern(json: String) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let hello = read_packet(&mut s).await.unwrap();
            let mut b = Bytes(&hello);
            assert_eq!((b.varint(), b.varint()), (Some(0), Some(779)));
            assert_eq!(b.string().unwrap(), "127.0.0.1?_id=me");
            assert_eq!(b.take(3).unwrap(), [&port.to_be_bytes()[..], &[1]].concat());
            assert_eq!(read_packet(&mut s).await.unwrap(), [0]);
            let mut body = vec![0];
            varint(&mut body, json.len() as i32);
            body.extend(json.as_bytes());
            s.write_all(&packet(&body)).await.unwrap();
            let p = read_packet(&mut s).await.unwrap();
            s.write_all(&packet(&p)).await.unwrap();
        });
        port
    }

    #[tokio::test]
    async fn modern_ping() {
        let json = json!({
            "version": {"name": "Paper 26.4.1", "protocol": 779},
            "players": {"online": 3, "max": 20, "sample": [{"name": "Steve", "id": "x"}, {"bad": 1}]},
            "description": {"text": "Hello", "color": "gold"},
            "favicon": "data:image/png;base64,aGk=\n",
            "enforcesSecureChat": true,
        });
        let port = serve_modern(json.to_string()).await;
        let s = ping(&format!("me@127.0.0.1:{port}"), Some(779)).await.unwrap();
        assert!(s.online && !s.legacy, "{:?}", s.error);
        assert_eq!(s.address, format!("127.0.0.1:{port}"), "the id stays private");
        assert_eq!((s.motd.plain.as_str(), s.version.as_deref()), ("Hello", Some("Paper 26.4.1")));
        assert_eq!(s.players.unwrap().sample.len(), 1);
        assert_eq!(s.favicon.as_deref(), Some("data:image/png;base64,aGk="));
        assert_eq!(s.enforces_secure_chat, Some(true));
        assert!(s.latency_ms.unwrap() >= 1);
    }

    #[tokio::test]
    async fn legacy_fallback_and_offline() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            // The modern attempt: an old server hangs up.
            drop(l.accept().await.unwrap());
            let (mut s, _) = l.accept().await.unwrap();
            let mut b = [0; 3];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!(b, [0xFE, 0x01, 0xFA]);
            let text: Vec<u16> = "§1|78|1.6.4|§aOld server|5|10".replace("|", "\0").encode_utf16().collect();
            let mut out = vec![0xFF];
            out.extend((text.len() as u16).to_be_bytes());
            out.extend(text.iter().flat_map(|u| u.to_be_bytes()));
            s.write_all(&out).await.unwrap();
            let mut rest = vec![];
            let _ = s.read_to_end(&mut rest).await;
        });
        let s = ping(&format!("127.0.0.1:{port}"), None).await.unwrap();
        assert!(s.online && s.legacy, "{:?}", s.error);
        assert_eq!((s.protocol, s.version.as_deref(), s.motd.plain.as_str()), (Some(78), Some("1.6.4"), "Old server"));

        let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let s = ping(&format!("127.0.0.1:{free}"), None).await.unwrap();
        assert!(!s.online && s.error.is_some());
        assert!(ping("not valid", None).await.is_err());
    }

    #[test]
    fn oldest_format() {
        let s = parse_legacy("A §cBeta server§4§20").unwrap();
        assert_eq!((s.motd.plain.as_str(), s.players.unwrap().online), ("A Beta server", 4));
        assert!(parse_legacy("nonsense").is_none());
    }

    #[test]
    fn broken_fields_do_not_matter() {
        let s = parse_status(&json!({"players": "many", "version": 3, "favicon": "javascript:x", "description": 5}));
        assert_eq!((s.players, s.version, s.favicon), (None, None, None));
        assert_eq!(s.motd.plain, "5");
    }

    #[test]
    fn mod_lists() {
        let m = parse_status(&json!({"modinfo": {"type": "FML", "modList": [{"modid": "ic2", "version": "2.0"}]}})).mods.unwrap();
        assert_eq!((m.loader.as_str(), m.mods[0].id.as_str()), ("fml", "ic2"));

        // Pack the way Forge does.
        let mut raw = vec![1, 0, 2];
        let put = |raw: &mut Vec<u8>, s: &str| {
            varint(raw, s.len() as i32);
            raw.extend(s.as_bytes());
        };
        varint(&mut raw, 1 << 1);
        for s in ["create", "6.0", "create:main", "1"] {
            put(&mut raw, s);
        }
        raw.push(1);
        varint(&mut raw, 1);
        put(&mut raw, "jei");
        let mut packed: Vec<u32> = vec![raw.len() as u32 & 0x7FFF, raw.len() as u32 >> 15];
        let (mut acc, mut bits) = (0u32, 0);
        for b in &raw {
            acc |= u32::from(*b) << bits;
            bits += 8;
            if bits >= 15 {
                packed.push(acc & 0x7FFF);
                acc >>= 15;
                bits -= 15;
            }
        }
        if bits > 0 {
            packed.push(acc);
        }
        let d: String = packed.into_iter().map(|c| char::from_u32(c).unwrap()).collect();
        let m = parse_status(&json!({"forgeData": {"fmlNetworkVersion": 3, "d": d}})).mods.unwrap();
        assert!(m.truncated);
        let got: Vec<_> = m.mods.iter().map(|m| (m.id.as_str(), m.version.as_str())).collect();
        assert_eq!(got, [("create", "6.0"), ("jei", "")]);
        assert!(unpack_forge("ab").is_none());
    }

    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_ping() {
        for host in ["mc.hypixel.net", "hypixel.net", "donutsmp.net", "2b2t.org"] {
            let s = ping(host, None).await.unwrap();
            assert!(s.online, "{host}: {:?}", s.error);
        }
    }
}
