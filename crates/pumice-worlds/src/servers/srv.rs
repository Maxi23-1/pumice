//! SRV lookups (`_minecraft._tcp.<host>`).
//!
//! The standard library cannot ask for SRV records, and a full resolver crate brings dozens of
//! dependencies for this single query. So this sends one UDP question to the DNS servers of the
//! system: from resolv.conf, or from the registry on Windows. Any failure means "no record",
//! which is also what the game does.

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_millis(1500);

/// Target of the first record, as the game takes it.
pub async fn lookup(host: &str) -> Option<(String, u16)> {
    let servers = tokio::task::spawn_blocking(system_servers).await.ok()?;
    lookup_with(host, &servers).await
}

/// Ask several servers at once: some may belong to an adapter that is not connected.
async fn lookup_with(host: &str, servers: &[SocketAddr]) -> Option<(String, u16)> {
    let name = format!("_minecraft._tcp.{}", host.trim_end_matches('.'));
    let mut asks: FuturesUnordered<_> = servers.iter().take(6).map(|s| ask(&name, *s)).collect();
    let mut wait = TIMEOUT * 2;
    while let Ok(Some(answer)) = timeout(wait, asks.next()).await {
        match answer {
            Some(Some(found)) => return Some(found),
            // One server is sure there is none. Give the others only a moment to disagree.
            Some(None) => wait = Duration::from_millis(150),
            None => {}
        }
    }
    None
}

/// `None`: no usable answer. `Some(None)`: the name has no SRV record.
async fn ask(name: &str, server: SocketAddr) -> Option<Option<(String, u16)>> {
    let id = RandomState::new().build_hasher().finish() as u16;
    let query = question(name, id)?;
    let local: SocketAddr = if server.is_ipv4() { ([0; 4], 0).into() } else { ([0u16; 8], 0).into() };
    let socket = UdpSocket::bind(local).await.ok()?;
    // A connected socket only receives from that server.
    socket.connect(server).await.ok()?;
    let mut buf = [0u8; 4096];
    for _ in 0..2 {
        socket.send(&query).await.ok()?;
        if let Ok(Ok(n)) = timeout(TIMEOUT, socket.recv(&mut buf)).await
            && let Some(answer) = parse(&buf[..n], &query)
        {
            return Some(answer);
        }
    }
    None
}

fn question(name: &str, id: u16) -> Option<Vec<u8>> {
    let mut q = vec![];
    // One question, recursion desired.
    for v in [id, 0x0100, 1, 0, 0, 0] {
        q.extend(v.to_be_bytes());
    }
    for label in name.split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        q.push(label.len() as u8);
        q.extend(label.as_bytes());
    }
    // Root, type SRV, class IN
    q.extend([0, 0, 33, 0, 1]);
    (q.len() <= 12 + 255 + 4).then_some(q)
}

fn parse(b: &[u8], query: &[u8]) -> Option<Option<(String, u16)>> {
    let u16_at = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]));
    // Same id, a response, and the same question back.
    if b.get(..2)? != &query[..2] || b.get(2)? & 0x80 == 0 {
        return None;
    }
    if !b.get(12..query.len())?.eq_ignore_ascii_case(&query[12..]) {
        return None;
    }
    match b.get(3)? & 0x0F {
        0 => {}
        // NXDOMAIN
        3 => return Some(None),
        _ => return None,
    }
    let mut at = query.len();
    for _ in 0..u16_at(6)? {
        at = name(b, at)?.1;
        let (kind, len) = (u16_at(at)?, usize::from(u16_at(at + 8)?));
        at += 10;
        if kind == 33 {
            let port = u16_at(at + 4)?;
            let target = name(b, at + 6)?.0;
            // "." means the service is explicitly not offered.
            return Some((!target.is_empty() && port != 0).then_some((target, port)));
        }
        at += len;
    }
    Some(None)
}

/// Read a possibly compressed name. Returns it and the position after it.
fn name(b: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut end = None;
    // Each jump must use a step, so loops end.
    for _ in 0..128 {
        let n = usize::from(*b.get(at)?);
        match n {
            0 => return Some((out, end.unwrap_or(at + 1))),
            1..=63 => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(std::str::from_utf8(b.get(at + 1..at + 1 + n)?).ok()?);
                at += 1 + n;
            }
            192.. => {
                end.get_or_insert(at + 2);
                at = (n & 0x3F) << 8 | usize::from(*b.get(at + 1)?);
            }
            _ => return None,
        }
    }
    None
}

fn collect(texts: impl IntoIterator<Item = String>) -> Vec<SocketAddr> {
    let mut out: Vec<SocketAddr> = vec![];
    for t in texts {
        for part in t.split([',', ' ']).filter(|p| !p.is_empty()) {
            if let Ok(ip) = part.parse::<IpAddr>() {
                let s = SocketAddr::new(ip, 53);
                if !ip.is_unspecified() && !out.contains(&s) {
                    out.push(s);
                }
            }
        }
    }
    out
}

#[cfg(windows)]
fn system_servers() -> Vec<SocketAddr> {
    let mut found = vec![];
    for tcpip in ["Tcpip", "Tcpip6"] {
        let root = format!(r"SYSTEM\CurrentControlSet\Services\{tcpip}\Parameters\Interfaces");
        let Ok(key) = windows_registry::LOCAL_MACHINE.open(&root) else { continue };
        let Ok(adapters) = key.keys() else { continue };
        for adapter in adapters {
            let Ok(k) = key.open(&adapter) else { continue };
            // A static setting replaces what DHCP says.
            let fixed = k.get_string("NameServer").ok().filter(|s| !s.trim().is_empty());
            found.extend(fixed.or_else(|| k.get_string("DhcpNameServer").ok()));
        }
    }
    collect(found)
}

#[cfg(not(windows))]
fn system_servers() -> Vec<SocketAddr> {
    let text = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    collect(text.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).map(|s| s.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(query: &[u8], rcode: u8, target: Option<&[u8]>) -> Vec<u8> {
        let mut b = query.to_vec();
        b[2] = 0x81;
        b[3] = 0x80 | rcode;
        if let Some(t) = target {
            b[7] = 1;
            b.extend([0xC0, 12, 0, 33, 0, 1, 0, 0, 0, 60]);
            b.extend((6 + t.len() as u16).to_be_bytes());
            b.extend([0, 0, 0, 5]);
            b.extend(25599u16.to_be_bytes());
            b.extend(t);
        }
        b
    }

    #[test]
    fn answers() {
        let q = question("_minecraft._tcp.example.com", 7).unwrap();
        // "mc" followed by a pointer to "example.com" inside the question.
        let at = 12 + 11 + 5;
        let b = answer(&q, 0, Some(&[2, b'm', b'c', 0xC0, at]));
        assert_eq!(parse(&b, &q), Some(Some(("mc.example.com".into(), 25599))));
        assert_eq!(parse(&answer(&q, 3, None), &q), Some(None));
        assert_eq!(parse(&answer(&q, 0, None), &q), Some(None));
        assert_eq!(parse(&answer(&q, 0, Some(&[0])), &q), Some(None));
        assert_eq!(parse(&answer(&q, 2, None), &q), None, "SERVFAIL proves nothing");
        assert_eq!(parse(&b, &question("_minecraft._tcp.example.com", 8).unwrap()), None);
        // A name that points at itself.
        let looped = answer(&q, 0, Some(&[0xC0, q.len() as u8 + 18]));
        assert_eq!(parse(&looped, &q), None);
        for n in 0..b.len() {
            parse(&b[..n], &q);
        }
        assert!(question("a..b", 1).is_none());
    }

    #[tokio::test]
    async fn asks_over_udp() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0; 512];
            let (n, from) = server.recv_from(&mut buf).await.unwrap();
            let reply = answer(&buf[..n], 0, Some(&[1, b'x', 0]));
            server.send_to(&reply, from).await.unwrap();
        });
        assert_eq!(lookup_with("example.com", &[addr]).await, Some(("x".into(), 25599)));
        assert_eq!(lookup_with("example.com", &[]).await, None);
    }

    #[tokio::test]
    #[ignore = "needs the network"]
    async fn live_srv() {
        assert!(!system_servers().is_empty());
        assert!(lookup("hypixel.net").await.is_some());
    }
}
