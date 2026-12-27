//! Client for bore, a small relay that anyone can host: <https://github.com/ekzhang/bore> (MIT).
//!
//! Its protocol is five messages of JSON, so there is no reason to download and trust a program
//! for it. Written against version 0.6.0.

use pumice_base::prelude::*;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;
use uuid::Uuid;

pub const CONTROL_PORT: u16 = 7835;
pub const PUBLIC_SERVER: &str = "bore.pub";
const LIMIT: Duration = Duration::from_secs(5);
/// The relay sends a sign of life twice a second.
const SILENCE: Duration = Duration::from_secs(20);
const MAX_FRAME: u64 = 256;

#[derive(Debug, Serialize, Deserialize)]
pub enum ClientMessage {
    Authenticate(String),
    Hello(u16),
    Accept(Uuid),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum ServerMessage {
    Challenge(Uuid),
    Hello(u16),
    Heartbeat,
    Connection(Uuid),
    Error(String),
}

#[derive(Debug, Default)]
pub struct Traffic {
    /// From players to the server.
    pub received: AtomicU64,
    pub sent: AtomicU64,
    pub open: AtomicU64,
}

pub struct Relay {
    pub host: String,
    pub control: u16,
    pub secret: Option<String>,
}

/// HMAC-SHA256 (RFC 2104) with the hash of the secret as the key.
fn answer(secret: &str, challenge: &Uuid) -> String {
    let key = Sha256::digest(secret.as_bytes());
    let pad = |x: u8| {
        let mut block = [x; 64];
        block.iter_mut().zip(key.iter()).for_each(|(b, k)| *b ^= k);
        block
    };
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(challenge.as_bytes()).finalize();
    hex::encode(Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize())
}

type Stream = BufReader<TcpStream>;

pub async fn receive<T: DeserializeOwned>(s: &mut Stream) -> Result<Option<T>> {
    let mut buf = vec![];
    let n = (&mut *s).take(MAX_FRAME + 1).read_until(0, &mut buf).await?;
    if n == 0 {
        return Ok(None);
    }
    if buf.pop() != Some(0) {
        return Err(Error::external("The relay sent something that is not a bore message"));
    }
    serde_json::from_slice(&buf).map(Some).map_err(|_| Error::external("The relay sent something that is not a bore message"))
}

pub async fn send<T: Serialize>(s: &mut Stream, m: &T) -> Result<()> {
    let mut b = serde_json::to_vec(m)?;
    b.push(0);
    Ok(s.write_all(&b).await?)
}

impl Relay {
    async fn open(&self) -> Result<Stream> {
        let connect = TcpStream::connect((self.host.as_str(), self.control));
        let s = timeout(LIMIT, connect)
            .await
            .map_err(|_| Error::network(format!("The relay {} did not answer", self.host)))?
            .map_err(|e| Error::network(format!("The relay {} could not be reached: {e}", self.host)))?;
        s.set_nodelay(true)?;
        let mut s = BufReader::new(s);
        if let Some(secret) = &self.secret {
            match timeout(LIMIT, receive(&mut s))
                .await
                .map_err(|_| Error::network("The relay did not ask for the password. Remove the password and try again."))??
            {
                Some(ServerMessage::Challenge(c)) => send(&mut s, &ClientMessage::Authenticate(answer(secret, &c))).await?,
                _ => return Err(Error::denied("The relay does not use a password").hint("Remove the password and try again.")),
            }
        }
        Ok(s)
    }

    /// Ask for a public port. 0 lets the relay choose.
    pub async fn hello(&self, wanted: u16) -> Result<(Stream, u16)> {
        let mut s = self.open().await?;
        send(&mut s, &ClientMessage::Hello(wanted)).await?;
        match timeout(LIMIT, receive(&mut s)).await.map_err(|_| Error::network("The relay did not answer"))?? {
            Some(ServerMessage::Hello(port)) => Ok((s, port)),
            Some(ServerMessage::Challenge(_)) => Err(Error::denied("The relay needs a password")),
            Some(ServerMessage::Error(e)) => {
                Err(Error::external(format!("The relay refused: {}", e.chars().take(200).collect::<String>())))
            }
            _ => Err(Error::external("The relay closed the connection")),
        }
    }

    /// Carry connections until the relay goes away.
    pub async fn serve(self: Arc<Self>, mut s: Stream, local: u16, traffic: Arc<Traffic>) -> Error {
        // Dropped with this future, which cuts the players off when the tunnel is closed.
        let mut players = tokio::task::JoinSet::new();
        loop {
            while players.try_join_next().is_some() {}
            match timeout(SILENCE, receive(&mut s)).await {
                Ok(Ok(Some(ServerMessage::Connection(id)))) => {
                    let (this, traffic) = (self.clone(), traffic.clone());
                    players.spawn(async move {
                        traffic.open.fetch_add(1, Ordering::Relaxed);
                        if let Err(e) = this.carry(id, local, &traffic).await {
                            tracing::debug!("a relayed connection failed: {e}");
                        }
                        traffic.open.fetch_sub(1, Ordering::Relaxed);
                    });
                }
                Ok(Ok(Some(ServerMessage::Error(e)))) => {
                    return Error::external(format!("The relay reported a problem: {}", e.chars().take(200).collect::<String>()));
                }
                Ok(Ok(Some(_))) => {}
                Ok(Ok(None)) => return Error::network("The relay closed the connection"),
                Ok(Err(e)) => return e,
                Err(_) => return Error::network("The relay went silent"),
            }
        }
    }

    async fn carry(&self, id: Uuid, local: u16, traffic: &Traffic) -> Result<()> {
        let mut remote = self.open().await?;
        send(&mut remote, &ClientMessage::Accept(id)).await?;
        let server = TcpStream::connect(("127.0.0.1", local)).await?;
        server.set_nodelay(true)?;
        let (mut from_server, mut to_server) = server.into_split();
        // Splitting the buffered reader keeps what arrived together with the last message.
        let (mut from_player, mut to_player) = tokio::io::split(remote);
        let up = pump(&mut from_player, &mut to_server, &traffic.received);
        let down = pump(&mut from_server, &mut to_player, &traffic.sent);
        // When one side hangs up the other has nothing left to say in this protocol.
        tokio::select! { r = up => r, r = down => r }
    }
}

pub async fn pump(
    from: &mut (impl tokio::io::AsyncRead + Unpin),
    to: &mut (impl tokio::io::AsyncWrite + Unpin),
    count: &AtomicU64,
) -> Result<()> {
    let mut buf = vec![0; 32 * 1024];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            to.shutdown().await?;
            return Ok(());
        }
        to.write_all(&buf[..n]).await?;
        to.flush().await?;
        count.fetch_add(n as u64, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn keyed_hash() {
        // printf 00..0f | openssl dgst -sha256 -mac HMAC -macopt hexkey:$(printf secret | sha256sum)
        let id = Uuid::parse_str("00010203-0405-0607-0809-0a0b0c0d0e0f").unwrap();
        assert_eq!(answer("secret", &id), EXPECTED);
        assert_ne!(answer("other", &id), EXPECTED);
    }
    const EXPECTED: &str = "052021bbbba68620b907d56862939a2d52e231b7271f2913590ed17dc65be8bc";

    /// The relay's half of the protocol, for one player who says "ping".
    #[tokio::test]
    async fn carries_a_player() {
        let game = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local = game.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = game.accept().await.unwrap();
            let mut b = [0; 4];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!(&b, b"ping");
            s.write_all(b"pong!").await.unwrap();
        });
        let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let control = relay.local_addr().unwrap().port();
        let end = tokio::spawn(async move {
            let secret = Uuid::new_v4();
            let accept = async || {
                let mut s = BufReader::new(relay.accept().await.unwrap().0);
                send(&mut s, &ServerMessage::Challenge(secret)).await.unwrap();
                let Some(ClientMessage::Authenticate(a)) = receive(&mut s).await.unwrap() else { panic!() };
                assert_eq!(a, answer("pw", &secret));
                s
            };
            let mut main = accept().await;
            assert!(matches!(receive(&mut main).await.unwrap(), Some(ClientMessage::Hello(0))));
            send(&mut main, &ServerMessage::Hello(40123)).await.unwrap();
            send(&mut main, &ServerMessage::Heartbeat).await.unwrap();
            let id = Uuid::new_v4();
            send(&mut main, &ServerMessage::Connection(id)).await.unwrap();
            let mut player = accept().await;
            assert!(matches!(receive(&mut player).await.unwrap(), Some(ClientMessage::Accept(i)) if i == id));
            player.write_all(b"ping").await.unwrap();
            let mut back = vec![];
            player.read_to_end(&mut back).await.unwrap();
            back
        });
        let r = Arc::new(Relay { host: "127.0.0.1".into(), control, secret: Some("pw".into()) });
        let (s, port) = r.hello(0).await.unwrap();
        assert_eq!(port, 40123);
        let traffic = Arc::new(Traffic::default());
        let e = r.serve(s, local, traffic.clone()).await;
        assert_eq!(e.code, ErrorCode::Network, "the relay hung up");
        assert_eq!(end.await.unwrap(), b"pong!");
        assert_eq!((traffic.received.load(Ordering::Relaxed), traffic.sent.load(Ordering::Relaxed)), (4, 5));
    }
}
