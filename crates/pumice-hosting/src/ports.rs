//! Which ports are free, and who has the others.

use pumice_base::prelude::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

pub const DEFAULT: u16 = 25565;

/// Nobody listens there, in any network of this computer.
pub fn is_free(port: u16) -> bool {
    // Windows lets a program listen on every address while another has the same port on one of
    // them, so a successful bind is not enough.
    port > 0 && can_bind(Ipv4Addr::UNSPECIFIED, port) && can_bind(Ipv4Addr::LOCALHOST, port) && !answers(port)
}

/// Takes the port without listening on it. Listening would make the firewall of Windows ask the
/// user about Pumice.
fn can_bind(ip: Ipv4Addr, port: u16) -> bool {
    let Ok(s) = tokio::net::TcpSocket::new_v4() else { return false };
    // Elsewhere a connection that just ended would keep the port busy for a minute. On Windows the
    // same option means to take the port away from others.
    #[cfg(not(windows))]
    let _ = s.set_reuseaddr(true);
    s.bind((ip, port).into()).is_ok()
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PortsParams {
    /// Server the port is for. Its own port counts as free.
    pub server: Option<String>,
    /// Also say whether this one can be used.
    pub check: Option<u16>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CheckedPort {
    pub port: u16,
    pub free: bool,
    /// Program or other server that has it, if known.
    pub by: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Ports {
    /// The one a new server gets when nothing is chosen.
    pub automatic: u16,
    /// A few more that nobody uses right now.
    pub free: Vec<u16>,
    pub checked: Option<CheckedPort>,
}

/// Ports to choose from. Runs programs and opens sockets, so it blocks.
pub fn offer(others: &[(u16, String)], own: Option<u16>, check: Option<u16>) -> Result<Ports> {
    const OFFERED: usize = 5;
    let taken: Vec<u16> = others.iter().map(|(p, _)| *p).collect();
    let free = |p: u16| own == Some(p) || is_free(p);
    let automatic = pick(&taken, free)?;
    let mut list = vec![];
    while list.len() < OFFERED {
        let used: Vec<u16> = taken.iter().chain([&automatic]).chain(&list).copied().collect();
        list.push(pick(&used, free)?);
    }
    let checked = check.map(|port| {
        let other = others.iter().find(|(p, _)| *p == port).map(|(_, n)| n.clone());
        let free = port > 0 && other.is_none() && free(port);
        CheckedPort { port, free, by: other.or_else(|| owner(port).filter(|_| !free).map(|(_, n)| n)) }
    });
    Ok(Ports { automatic, free: list, checked })
}

/// Something accepts connections. Catches servers that only listen on IPv6.
fn answers(port: u16) -> bool {
    let at: SocketAddr = (std::net::Ipv6Addr::LOCALHOST, port).into();
    std::net::TcpStream::connect_timeout(&at, Duration::from_millis(80)).is_ok()
}

/// The first usable port from the default one on, leaving out ports promised to other servers.
pub fn pick(taken: &[u16], free: impl Fn(u16) -> bool) -> Result<u16> {
    (DEFAULT..DEFAULT + 400)
        .chain(40_000..40_400)
        .find(|p| !taken.contains(p) && free(*p))
        .ok_or_else(|| Error::conflict("No free network port was found").hint("Restart the computer and try again."))
}

/// Name of the program that listens on a port, if the system tells.
#[cfg(windows)]
pub fn owner(port: u16) -> Option<(u32, String)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("netstat").args(["-a", "-n", "-o", "-p", "TCP"]).creation_flags(0x0800_0000).output().ok()?;
    let pid = netstat_pid(&String::from_utf8_lossy(&out.stdout), port)?;
    Some((pid, process_name(pid)?))
}

#[cfg(target_os = "linux")]
pub fn owner(port: u16) -> Option<(u32, String)> {
    let out = std::process::Command::new("ss").args(["-H", "-l", "-t", "-n", "-p", &format!("sport = :{port}")]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).into_owned();
    let pid = s.split_once("pid=")?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    Some((pid, process_name(pid)?))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn owner(port: u16) -> Option<(u32, String)> {
    let out = std::process::Command::new("lsof").args(["-nP", "-t", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).output().ok()?;
    let pid = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().parse().ok()?;
    Some((pid, process_name(pid)?))
}

/// The state column is translated by Windows; a remote port of 0 marks a listener in any language.
#[cfg_attr(not(windows), allow(dead_code, reason = "tested everywhere, used on Windows"))]
fn netstat_pid(text: &str, port: u16) -> Option<u32> {
    let end = format!(":{port}");
    text.lines().find_map(|l| {
        let c: Vec<&str> = l.split_whitespace().collect();
        (c.len() >= 5 && c[0] == "TCP" && c[1].ends_with(&end) && c[2].ends_with(":0")).then(|| c[c.len() - 1].parse().ok()).flatten()
    })
}

fn process_name(pid: u32) -> Option<String> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut s = sysinfo::System::new().ok()?;
    s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    s.process(pid).map(|p| p.name().to_string_lossy().into_owned())
}

/// The address of this computer in its own network. Connecting a UDP socket sends nothing; it
/// only makes the system choose the adapter it would use.
pub fn lan_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// `host` or `host:port`, the way players type it.
pub fn address(host: &str, port: u16) -> String {
    if port == DEFAULT { host.to_string() } else { format!("{host}:{port}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn picks_around_what_is_used() {
        assert_eq!(pick(&[], |_| true).unwrap(), 25565);
        assert_eq!(pick(&[25565, 25566], |p| p != 25567).unwrap(), 25568);
        assert!(pick(&[], |_| false).is_err());
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let used = l.local_addr().unwrap().port();
        assert!(!is_free(used));
        if cfg!(windows) {
            assert_eq!(owner(used).unwrap().0, std::process::id());
        }
        let o = offer(&[(25_565, "Other".into())], None, Some(used)).unwrap();
        assert!(!o.checked.unwrap().free && o.automatic != 25_565 && o.free.len() == 5 && !o.free.contains(&o.automatic));
        assert_eq!(offer(&[(used, "Other".into())], None, Some(used)).unwrap().checked.unwrap().by.as_deref(), Some("Other"));
        drop(l);
        assert!(is_free(used));
    }

    #[test]
    fn netstat_in_any_language() {
        let t = "\r\nConexiones activas\r\n\r\n  Proto  Dirección local        Dirección remota       Estado           PID\r\n  TCP    127.0.0.1:25565        127.0.0.1:50000        ESTABLISHED      9\r\n  TCP    0.0.0.0:25565          0.0.0.0:0              ESCUCHANDO       4242\r\n";
        assert_eq!(netstat_pid(t, 25565), Some(4242));
        assert_eq!(netstat_pid(t, 5565), None);
    }
}
