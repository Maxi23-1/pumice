//! Remote console: the only way to talk to a server that was started by an earlier session.
//! <https://minecraft.wiki/w/RCON>

use pumice_base::prelude::*;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

const LOGIN: i32 = 3;
const COMMAND: i32 = 2;
const LIMIT: Duration = Duration::from_secs(5);
const MAX_PACKET: usize = 64 * 1024;

pub fn encode(id: i32, kind: i32, body: &str) -> Vec<u8> {
    let mut out = vec![];
    out.extend((body.len() as i32 + 10).to_le_bytes());
    out.extend(id.to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(body.as_bytes());
    out.extend([0, 0]);
    out
}

async fn read(s: &mut TcpStream) -> Result<(i32, String)> {
    let n = s.read_i32_le().await?;
    let n = usize::try_from(n)
        .ok()
        .filter(|n| (10..=MAX_PACKET).contains(n))
        .ok_or_else(|| Error::external("The remote console sent something unexpected"))?;
    let mut buf = vec![0; n];
    s.read_exact(&mut buf).await?;
    let id = i32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    Ok((id, String::from_utf8_lossy(&buf[8..n - 2]).into_owned()))
}

/// Run one command and return what the server says.
pub async fn run(port: u16, password: &str, command: &str) -> Result<String> {
    if command.len() > 1400 {
        return Err(Error::invalid("The command is too long for the remote console"));
    }
    let work = async {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await?;
        s.write_all(&encode(1, LOGIN, password)).await?;
        if read(&mut s).await?.0 != 1 {
            return Err(Error::denied("The server refused the password of its remote console"));
        }
        s.write_all(&encode(2, COMMAND, command)).await?;
        // `stop` can close the connection before it answers.
        Ok(read(&mut s).await.map(|(_, text)| text).unwrap_or_default())
    };
    timeout(LIMIT, work).await.map_err(|_| Error::network("The server did not answer"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn login_and_command() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let (id, pw) = read(&mut s).await.unwrap();
                let ok = pw == "secret";
                s.write_all(&encode(if ok { id } else { -1 }, 2, "")).await.unwrap();
                if ok {
                    let (id, cmd) = read(&mut s).await.unwrap();
                    s.write_all(&encode(id, 0, &format!("did {cmd}"))).await.unwrap();
                }
            }
        });
        assert_eq!(run(port, "secret", "list").await.unwrap(), "did list");
        assert_eq!(run(port, "wrong", "list").await.unwrap_err().code, ErrorCode::PermissionDenied);
        assert_eq!(encode(1, 3, "a"), [11, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, b'a', 0, 0]);
    }
}
