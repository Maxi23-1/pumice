//! Open a port on the home router, with UPnP or NAT-PMP, and find out whether that helps at all.

use crate::ports;
use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{AddPortError, PortMappingProtocol, SearchOptions};
use pumice_base::prelude::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::timeout;

/// Renewed long before it ends. When the launcher dies, the router closes the port by itself.
pub const LEASE: u32 = 3600;
pub const RENEW: Duration = Duration::from_secs(25 * 60);
const SEARCH: Duration = Duration::from_secs(3);
const PMP_PORT: u16 = 5351;
const NAME: &str = "Pumice Minecraft server";
/// Tells the address the internet sees, and nothing else.
pub const ADDRESS_SERVICE: &str = "https://api.ipify.org";

pub enum Router {
    Upnp(Box<Gateway<Tokio>>, IpAddr),
    Pmp { gateway: Ipv4Addr, external: Ipv4Addr },
}

/// What kind of address the router has towards the internet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outside {
    Public,
    /// The provider shares one address between many customers.
    Shared,
    /// There is another router in front of this one.
    Private,
}

pub fn classify(ip: IpAddr) -> Outside {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            if a == 100 && (64..128).contains(&b) || a == 192 && b == 0 {
                Outside::Shared
            } else if ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
                Outside::Private
            } else {
                Outside::Public
            }
        }
        IpAddr::V6(_) => Outside::Public,
    }
}

impl Router {
    pub async fn find() -> Option<Self> {
        let local = ports::lan_ip()?;
        let (upnp, pmp) = tokio::join!(Self::upnp(local), Self::pmp(local));
        upnp.or(pmp)
    }

    async fn upnp(local: Ipv4Addr) -> Option<Self> {
        let mut options = SearchOptions::default();
        options.bind_addr = SocketAddr::from((local, 0));
        options.timeout = Some(SEARCH);
        let gateway = timeout(SEARCH * 2, search_gateway(options)).await.ok()?.ok()?;
        let ip = timeout(SEARCH, gateway.get_external_ip()).await.ok()?.ok()?;
        Some(Self::Upnp(Box::new(gateway), ip))
    }

    async fn pmp(local: Ipv4Addr) -> Option<Self> {
        let gateway = tokio::task::spawn_blocking(move || default_gateway(local)).await.ok()??;
        let answer = pmp_ask(gateway, &[0, 0]).await?;
        Some(Self::Pmp { gateway, external: read_pmp_address(&answer)? })
    }

    pub fn external(&self) -> IpAddr {
        match self {
            Self::Upnp(_, ip) => *ip,
            Self::Pmp { external, .. } => (*external).into(),
        }
    }

    /// Map a port and return the public one. The same call renews a mapping.
    pub async fn open(&self, port: u16, wanted: u16) -> Result<u16> {
        let refused = |why: String| {
            Error::external(format!("The router refused to open the port: {why}"))
                .key("error.tunnels.router")
                .hint("Turn on UPnP in the settings of the router, or use another way.")
        };
        let local = ports::lan_ip().ok_or_else(|| Error::network("This computer is not connected to a network"))?;
        match self {
            Self::Upnp(g, _) => {
                let to = SocketAddr::from((local, port));
                let mut lease = LEASE;
                let mut public = wanted;
                for _ in 0..4 {
                    match g.add_port(PortMappingProtocol::TCP, public, to, lease, NAME).await {
                        Ok(()) => return Ok(public),
                        Err(AddPortError::OnlyPermanentLeasesSupported) => lease = 0,
                        // Another computer at home already has it.
                        Err(AddPortError::PortInUse) => public = public.checked_add(1).unwrap_or(40_000),
                        Err(e) => return Err(refused(e.to_string())),
                    }
                }
                Err(refused("all ports are taken".into()))
            }
            Self::Pmp { gateway, .. } => {
                let answer =
                    pmp_ask(*gateway, &pmp_request(port, wanted, LEASE)).await.ok_or_else(|| refused("it did not answer".into()))?;
                read_pmp_mapping(&answer, port).ok_or_else(|| refused("it does not allow it".into()))
            }
        }
    }

    pub async fn close(&self, port: u16, public: u16) {
        let done = match self {
            Self::Upnp(g, _) => timeout(SEARCH, g.remove_port(PortMappingProtocol::TCP, public)).await.is_ok_and(|r| r.is_ok()),
            Self::Pmp { gateway, .. } => pmp_ask(*gateway, &pmp_request(port, 0, 0)).await.is_some(),
        };
        if !done {
            tracing::warn!("the router did not confirm that port {public} is closed");
        }
    }
}

async fn pmp_ask(gateway: Ipv4Addr, request: &[u8]) -> Option<Vec<u8>> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    s.connect((gateway, PMP_PORT)).await.ok()?;
    let mut buf = [0; 64];
    for wait in [250, 500, 1000] {
        s.send(request).await.ok()?;
        if let Ok(Ok(n)) = timeout(Duration::from_millis(wait), s.recv(&mut buf)).await {
            return Some(buf[..n].to_vec());
        }
    }
    None
}

/// RFC 6886, section 3.3. A lifetime of 0 removes the mapping.
fn pmp_request(port: u16, wanted: u16, lifetime: u32) -> Vec<u8> {
    let mut r = vec![0, 2, 0, 0];
    r.extend(port.to_be_bytes());
    r.extend(wanted.to_be_bytes());
    r.extend(lifetime.to_be_bytes());
    r
}

fn read_pmp_address(b: &[u8]) -> Option<Ipv4Addr> {
    // Version 0, answer to operation 0, result 0.
    (b.len() >= 12 && b[..4] == [0, 128, 0, 0]).then(|| Ipv4Addr::new(b[8], b[9], b[10], b[11]))
}

fn read_pmp_mapping(b: &[u8], port: u16) -> Option<u16> {
    (b.len() >= 16 && b[..4] == [0, 130, 0, 0] && b[8..10] == port.to_be_bytes())
        .then(|| u16::from_be_bytes([b[10], b[11]]))
        .filter(|p| *p > 0)
}

#[cfg(windows)]
fn default_gateway(local: Ipv4Addr) -> Option<Ipv4Addr> {
    let list = windows_registry::LOCAL_MACHINE.open(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces").ok()?;
    let names: Vec<String> = list.keys().ok()?.collect();
    names.iter().find_map(|n| {
        let k = list.open(n).ok()?;
        let fixed = k.get_multi_string("IPAddress").ok().and_then(|v| v.into_iter().next());
        let ours = [k.get_string("DhcpIPAddress").ok(), fixed].into_iter().flatten().any(|a| a.parse() == Ok(local));
        if !ours {
            return None;
        }
        ["DefaultGateway", "DhcpDefaultGateway"].iter().find_map(|v| k.get_multi_string(v).ok()?.first()?.parse().ok())
    })
}

#[cfg(target_os = "linux")]
fn default_gateway(_: Ipv4Addr) -> Option<Ipv4Addr> {
    let table = std::fs::read_to_string("/proc/net/route").ok()?;
    table.lines().skip(1).find_map(|l| {
        let c: Vec<&str> = l.split_whitespace().collect();
        (*c.get(1)? == "00000000").then(|| u32::from_str_radix(c.get(2)?, 16).ok()).flatten().map(|v| Ipv4Addr::from(v.to_ne_bytes()))
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn default_gateway(_: Ipv4Addr) -> Option<Ipv4Addr> {
    let out = std::process::Command::new("route").args(["-n", "get", "default"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.trim().strip_prefix("gateway:")?.trim().parse().ok())
}

/// The address other computers see. Some providers hand out addresses that look public and are
/// not; only somebody outside can tell.
pub async fn seen_from_outside(ctx: &Ctx) -> Option<IpAddr> {
    timeout(Duration::from_secs(6), ctx.net.get_text(ADDRESS_SERVICE)).await.ok()?.ok()?.trim().parse().ok()
}

pub fn unreachable(kind: Outside) -> Error {
    match kind {
        Outside::Private => {
            Error::unsupported("There is a second router between yours and the internet, so opening a port here is not enough")
                .key("error.tunnels.doubleNat")
                .hint("Use a tunnel service, or connect the computer to the first router.")
        }
        _ => Error::unsupported("Your internet provider shares one address between many customers, so nobody can connect to you directly")
            .key("error.tunnels.cgnat")
            .hint("Use a tunnel service, or ask the provider for an address of your own."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_shared_addresses() {
        let c = |s: &str| classify(s.parse().unwrap());
        assert_eq!(c("100.64.0.1"), Outside::Shared);
        assert_eq!(c("100.127.255.1"), Outside::Shared);
        assert_eq!(c("100.128.0.1"), Outside::Public);
        assert_eq!(c("192.0.0.2"), Outside::Shared);
        assert_eq!(c("192.168.1.2"), Outside::Private);
        assert_eq!(c("10.3.2.1"), Outside::Private);
        assert_eq!(c("85.60.1.2"), Outside::Public);
        assert_eq!(unreachable(Outside::Shared).key.unwrap(), "error.tunnels.cgnat");
    }

    #[test]
    fn nat_pmp_messages() {
        assert_eq!(pmp_request(25565, 25565, 3600), [0, 2, 0, 0, 0x63, 0xDD, 0x63, 0xDD, 0, 0, 0x0E, 0x10]);
        assert_eq!(read_pmp_address(&[0, 128, 0, 0, 0, 0, 1, 2, 85, 60, 1, 2]), Some(Ipv4Addr::new(85, 60, 1, 2)));
        assert_eq!(read_pmp_address(&[0, 128, 0, 2, 0, 0, 1, 2, 0, 0, 0, 0]), None, "not authorised");
        let ok = [0, 130, 0, 0, 0, 0, 1, 2, 0x63, 0xDD, 0x9C, 0x40, 0, 0, 0x0E, 0x10];
        assert_eq!(read_pmp_mapping(&ok, 25565), Some(40000));
        assert_eq!(read_pmp_mapping(&ok, 1), None, "an answer to somebody else");
        assert_eq!(read_pmp_mapping(&ok[..10], 25565), None);
    }
}
