//! Server addresses as players type them: `host`, `host:port`, `[v6]:port`, and since 26.4
//! `host?key=value` and `id@host`.

use pumice_base::prelude::*;
use pumice_base::reqwest::Url;
use std::net::IpAddr;

pub const DEFAULT_PORT: u16 = 25565;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// ASCII form, without brackets.
    pub host: String,
    pub port: u16,
    /// Properties after `?`, still encoded. May hold a secret id: never log or share it.
    pub props: Option<String>,
}

impl Address {
    pub fn parse(input: &str) -> Result<Self> {
        let s = input.trim();
        let bad = |why: &str| Error::invalid(format!("That is not a valid server address: {why}")).key("error.servers.address");
        if s.is_empty() {
            return Err(bad("it is empty"));
        }
        let (rest, mut props) = match s.split_once('?') {
            Some((a, p)) => (a, Some(p.to_string()).filter(|p| !p.is_empty())),
            None => (s, None),
        };
        let rest = match rest.rsplit_once('@') {
            Some((id, host)) => {
                let id = format!("_id={id}");
                props = Some(props.map_or(id.clone(), |p| format!("{id}&{p}")));
                host
            }
            None => rest,
        };
        let port = |p: &str| p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| bad("the port must be 1 to 65535"));
        let (host, port) = if let Some(r) = rest.strip_prefix('[') {
            let (h, r) = r.split_once(']').ok_or_else(|| bad("\"]\" is missing"))?;
            (h, if r.is_empty() { DEFAULT_PORT } else { port(r.strip_prefix(':').ok_or_else(|| bad("the port is wrong"))?)? })
        } else if rest.matches(':').count() > 1 {
            (rest, DEFAULT_PORT)
        } else if let Some((h, p)) = rest.split_once(':') {
            (h, port(p)?)
        } else {
            (rest, DEFAULT_PORT)
        };
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(Self { host: ip.to_string(), port, props });
        }
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c.is_control() || "/\\#%[]:".contains(c)) {
            return Err(bad("the host name has characters that are not allowed"));
        }
        // The URL parser turns international names into their ASCII form.
        let host = if host.is_ascii() {
            host.to_ascii_lowercase()
        } else {
            let url = Url::parse(&format!("http://{host}/")).map_err(|_| bad("the host name is not valid"))?;
            url.host_str().unwrap_or(host).to_string()
        };
        Ok(Self { host, port, props })
    }

    pub fn is_ip(&self) -> bool {
        self.host.parse::<IpAddr>().is_ok()
    }

    /// `host` or `host:port`, without properties. Identifies the server and is safe to show.
    pub fn public(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == DEFAULT_PORT { host } else { format!("{host}:{}", self.port) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        let p = |s: &str| Address::parse(s).map(|a| (a.host.clone(), a.port, a.props.clone(), a.public()));
        assert_eq!(p(" Play.Example.com ").unwrap(), ("play.example.com".into(), 25565, None, "play.example.com".into()));
        assert_eq!(p("a.b:25565").unwrap().3, "a.b");
        assert_eq!(p("a.b:1234").unwrap().3, "a.b:1234");
        assert_eq!(p("[::1]:99").unwrap(), ("::1".into(), 99, None, "[::1]:99".into()));
        assert_eq!(p("::1").unwrap().1, 25565);
        assert_eq!(p("secret@a.b:5?x=1").unwrap(), ("a.b".into(), 5, Some("_id=secret&x=1".into()), "a.b:5".into()));
        assert_eq!(p("ñandú.com").unwrap().0, "xn--and-6ma2c.com");
        for bad in ["", "a b", "a:0", "a:99999", "a:x", "[::1", "http://a.b", "a/b", ":25565"] {
            assert!(p(bad).is_err(), "{bad}");
        }
    }
}
