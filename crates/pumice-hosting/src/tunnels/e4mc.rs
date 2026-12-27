//! Client for the relays of e4mc: <https://github.com/vgskye/e4mc-quiclime> (MIT or Apache-2.0).
//!
//! One QUIC connection carries everything. On its first stream the relay hands out a name such as
//! `brave-otter.cl.e4mc.link`; every player who types that name becomes one more stream, which is
//! passed on to the server as it is. Friends need no port and nothing installed.

use super::bore::{Traffic, pump};
use pumice_base::prelude::*;
use quinn::{Connection, Endpoint, RecvStream, SendStream};
use rustls_platform_verifier::ConfigVerifierExt;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Names the relay closest to this computer.
const BROKER: &str = "https://broker.e4mc.link/getBestRelay";
/// Where to go when the broker or the nearest relay does not answer.
pub const OTHERS: [&str; 2] = ["us.e4mc.link", "de.e4mc.link"];
pub const PORT: u16 = 25575;
const LIMIT: Duration = Duration::from_secs(8);
/// The relay sends a sign of life every five seconds.
const SILENCE: Duration = Duration::from_secs(20);
const MAX_PLAYERS: u32 = 512;

#[derive(Debug, Clone, Deserialize)]
pub struct Broker {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Ask {
    RequestDomainAssignment,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    DomainAssignmentComplete {
        domain: String,
    },
    RequestMessageBroadcast {
        message: String,
    },
    #[serde(other)]
    Other,
}

pub struct Session {
    pub domain: String,
    connection: Connection,
    /// The name is ours while this stream is open.
    _control: (SendStream, RecvStream),
}

fn lost(e: impl std::fmt::Display) -> Error {
    Error::network(format!("The relay of e4mc is gone: {e}"))
}

pub async fn broker(ctx: &App) -> Result<Broker> {
    let b: Broker = ctx.net.get_json(BROKER).await?;
    // What the answer says is connected to and shown, so it has to be one of theirs.
    if b.host.ends_with(".e4mc.link") && b.port > 0 { Ok(b) } else { Err(Error::external("e4mc named a relay that is not its own")) }
}

pub fn tls() -> Result<rustls::ClientConfig> {
    rustls::ClientConfig::with_platform_verifier().map_err(|e| Error::internal(format!("Certificates cannot be checked: {e}")))
}

pub async fn connect(at: &Broker, mut tls: rustls::ClientConfig) -> Result<Session> {
    let addresses: Vec<SocketAddr> = timeout(LIMIT, tokio::net::lookup_host((at.host.as_str(), at.port)))
        .await
        .map_err(|_| Error::network("The name of the relay was not found in time"))?
        .map_err(|e| Error::network(format!("The relay {} was not found: {e}", at.host)))?
        .collect();
    let to = addresses.iter().find(|a| a.is_ipv4()).or(addresses.first()).copied();
    let to = to.ok_or_else(|| Error::network(format!("The relay {} has no address", at.host)))?;
    let from: SocketAddr = if to.is_ipv4() { (Ipv4Addr::UNSPECIFIED, 0).into() } else { (Ipv6Addr::UNSPECIFIED, 0).into() };

    tls.alpn_protocols = vec![b"quiclime".to_vec()];
    let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls).map_err(|e| Error::internal(e.to_string()))?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_bidi_streams(MAX_PLAYERS.into());
    transport.keep_alive_interval(Some(Duration::from_secs(5)));
    transport.max_idle_timeout(Some(SILENCE.try_into().map_err(|_| Error::internal("The time limit is too long"))?));
    config.transport_config(Arc::new(transport));

    let endpoint = Endpoint::client(from)?;
    let connecting = endpoint.connect_with(config, to, &at.host).map_err(lost)?;
    let connection = timeout(LIMIT, connecting)
        .await
        .map_err(|_| Error::network(format!("The relay {} did not answer", at.host)).hint("Some networks block this kind of connection."))?
        .map_err(|e| Error::network(format!("The relay {} could not be reached: {e}", at.host)))?;
    let named = async {
        let (mut send, mut recv) = connection.open_bi().await.map_err(lost)?;
        write(&mut send, &Ask::RequestDomainAssignment).await?;
        loop {
            if let Reply::DomainAssignmentComplete { domain } = read(&mut recv).await? {
                return Ok::<_, Error>((domain, (send, recv)));
            }
        }
    };
    let (domain, control) = timeout(LIMIT, named).await.map_err(|_| Error::network("The relay of e4mc gave no address"))??;
    let good = domain.len() < 254 && domain.contains('.') && domain.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    if !good {
        return Err(Error::external("The relay of e4mc sent an address that is not one"));
    }
    Ok(Session { domain, connection, _control: control })
}

/// Lengths take one byte, or two when the first has its highest bit set.
async fn write(to: &mut SendStream, m: &impl Serialize) -> Result<()> {
    let body = serde_json::to_vec(m)?;
    let mut b = match body.len() {
        n @ 0..=127 => vec![n as u8],
        n => vec![(n & 0x7f) as u8 | 0x80, (n >> 7) as u8],
    };
    b.extend(body);
    to.write_all(&b).await.map_err(lost)
}

async fn read(from: &mut RecvStream) -> Result<Reply> {
    let mut len = [0];
    from.read_exact(&mut len).await.map_err(lost)?;
    let mut body = vec![0; len[0] as usize];
    from.read_exact(&mut body).await.map_err(lost)?;
    serde_json::from_slice(&body).map_err(|_| Error::external("The relay of e4mc sent something unknown"))
}

impl Session {
    /// Carry players until the relay goes away.
    pub async fn serve(self, local: u16, traffic: Arc<Traffic>) -> Error {
        // Dropped with this future, which cuts the players off when the tunnel is closed.
        let mut players = tokio::task::JoinSet::new();
        loop {
            while players.try_join_next().is_some() {}
            let (send, recv) = match self.connection.accept_bi().await {
                Ok(s) => s,
                Err(e) => return lost(e),
            };
            let traffic = traffic.clone();
            players.spawn(async move {
                traffic.open.fetch_add(1, Ordering::Relaxed);
                if let Err(e) = carry(send, recv, local, &traffic).await {
                    tracing::debug!("a relayed connection failed: {e}");
                }
                traffic.open.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.connection.close(0u32.into(), b"closed");
    }
}

async fn carry(mut to_player: SendStream, mut from_player: RecvStream, local: u16, traffic: &Traffic) -> Result<()> {
    let server = TcpStream::connect(("127.0.0.1", local)).await?;
    server.set_nodelay(true)?;
    let (mut from_server, mut to_server) = server.into_split();
    let up = pump(&mut from_player, &mut to_server, &traffic.received);
    let down = pump(&mut from_server, &mut to_player, &traffic.sent);
    // When one side hangs up the other has nothing left to say in this protocol.
    tokio::select! { r = up => r, r = down => r }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn messages() {
        assert_eq!(serde_json::to_string(&Ask::RequestDomainAssignment).unwrap(), r#"{"kind":"request_domain_assignment"}"#);
        let r: Reply = serde_json::from_str(r#"{"kind":"domain_assignment_complete","domain":"a-b.cl.e4mc.link"}"#).unwrap();
        assert!(matches!(r, Reply::DomainAssignmentComplete { domain } if domain == "a-b.cl.e4mc.link"));
        assert!(matches!(serde_json::from_str(r#"{"kind":"news"}"#).unwrap(), Reply::Other));
    }

    /// Opens a real tunnel to a program that says one word, for a few seconds.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "uses the public relay"]
    async fn live_relay() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let game = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = game.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = game.accept().await {
                tokio::spawn(async move {
                    let mut b = [0; 1024];
                    let _ = s.read(&mut b).await;
                    let _ = s.write_all(b"pong").await;
                    let _ = s.shutdown().await;
                });
            }
        });
        for host in OTHERS {
            let s = connect(&Broker { host: host.into(), port: PORT }, tls().unwrap()).await.unwrap();
            assert!(s.domain.ends_with(host), "{}", s.domain);
        }
        let at = broker(&ctx).await.unwrap();
        let s = connect(&at, tls().unwrap()).await.unwrap();
        let domain = s.domain.clone();
        println!("{domain}");
        let traffic = Arc::new(Traffic::default());
        let serving = tokio::spawn(s.serve(local, traffic.clone()));
        // The relay finds the way by the name in the handshake of the game.
        let mut hello = vec![0u8, 0x82, 0x06, domain.len() as u8];
        hello.extend(domain.as_bytes());
        hello.extend([0x63, 0xdd, 1]);
        hello.insert(0, hello.len() as u8);
        hello.extend([1, 0]);
        let mut p = TcpStream::connect((domain.as_str(), 25565)).await.unwrap();
        p.write_all(&hello).await.unwrap();
        let mut back = vec![];
        timeout(Duration::from_secs(10), p.read_to_end(&mut back)).await.unwrap().unwrap();
        assert_eq!(back, b"pong");
        assert_eq!(traffic.received.load(Ordering::Relaxed), hello.len() as u64);
        serving.abort();
    }
}
