//! Worlds opened to the network from inside the game. The game announces them by multicast every
//! second and a half: `[MOTD]Player - World[/MOTD][AD]51234[/AD]`.

use crate::ports;
use pumice_base::prelude::*;
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::time::Instant;

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 2, 60);
const PORT: u16 = 4445;
const LISTEN: Duration = Duration::from_millis(3200);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct LanGame {
    /// Player and world, as the game says it.
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Runs on this computer, so it can be shared from here.
    pub mine: bool,
}

pub fn parse(text: &str) -> Option<(String, u16)> {
    let inside = |tag: &str| text.split_once(&format!("[{tag}]"))?.1.split_once(&format!("[/{tag}]")).map(|(v, _)| v);
    let port = inside("AD")?.rsplit(':').next()?.trim().parse().ok().filter(|p| *p > 0)?;
    Some((crate::logline::plain(inside("MOTD").unwrap_or_default()).chars().take(120).collect(), port))
}

fn socket() -> std::io::Result<tokio::net::UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // The multiplayer screen of a running game listens on the same port.
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_nonblocking(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    // The game may announce on another adapter than the one with the default route.
    let mut joined = false;
    for i in [ports::lan_ip(), Some(Ipv4Addr::LOCALHOST), Some(Ipv4Addr::UNSPECIFIED)].into_iter().flatten() {
        joined |= s.join_multicast_v4(&GROUP, &i).is_ok();
    }
    if !joined {
        return Err(std::io::Error::other("no network adapter takes part in multicast"));
    }
    tokio::net::UdpSocket::from_std(s.into())
}

pub async fn listen() -> Result<Vec<LanGame>> {
    let s = socket().ctx("Looking for games in your network")?;
    let own = ports::lan_ip();
    let mut out: Vec<LanGame> = vec![];
    let end = Instant::now() + LISTEN;
    let mut buf = [0; 1024];
    while let Ok(r) = tokio::time::timeout_at(end, s.recv_from(&mut buf)).await {
        let Ok((n, from)) = r else { continue };
        let Some((name, port)) = parse(&String::from_utf8_lossy(&buf[..n])) else { continue };
        let mine = from.ip().is_loopback() || Some(from.ip()) == own.map(IpAddr::V4);
        let game = LanGame { name, host: from.ip().to_string(), port, mine };
        if !out.iter().any(|g| g.port == game.port && (g.host == game.host || g.mine && game.mine)) {
            out.push(game);
        }
    }
    out.sort_by_key(|g| !g.mine);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcements() {
        assert_eq!(parse("[MOTD]Steve - §aNew World[/MOTD][AD]51234[/AD]"), Some(("Steve - New World".into(), 51234)));
        assert_eq!(parse("[MOTD]x[/MOTD][AD]192.168.1.5:51234[/AD]").unwrap().1, 51234);
        for bad in ["", "[AD]0[/AD]", "[AD]99999[/AD]", "[MOTD]x[/MOTD]", "[AD]1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
