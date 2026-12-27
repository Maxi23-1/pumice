//! The tiny listener that receives the browser at the end of a sign-in.

use crate::secret::Secret;
use pumice_base::prelude::*;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

const MAX_REQUEST: usize = 16 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);

pub struct Loopback {
    listeners: Vec<TcpListener>,
    pub redirect: String,
}

impl Loopback {
    pub async fn bind() -> Result<Self> {
        let v4 = TcpListener::bind(("127.0.0.1", 0)).await.ctx("Preparing the sign-in")?;
        let port = v4.local_addr()?.port();
        let mut listeners = vec![v4];
        // Some browsers try ::1 first for `localhost`. Taking it also keeps others from doing so.
        if let Ok(v6) = TcpListener::bind(("::1", port)).await {
            listeners.push(v6);
        }
        // The portal ignores the port of `localhost`, but compares the rest exactly.
        Ok(Self { listeners, redirect: format!("http://localhost:{port}") })
    }

    /// Wait for the browser to come back with our `state`. Anything else that connects gets an
    /// answer and is otherwise ignored, so another page cannot end the sign-in.
    pub async fn wait(self, state: &str) -> Result<Secret<String>> {
        let (tx, mut rx) = mpsc::channel(1);
        // Dropped with this function, which stops every listener and connection.
        let mut jobs = tokio::task::JoinSet::new();
        for listener in self.listeners {
            let (tx, state) = (tx.clone(), state.to_owned());
            jobs.spawn(async move {
                let mut open = tokio::task::JoinSet::new();
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        continue;
                    };
                    // One job per connection: browsers open spare ones that stay silent.
                    let (tx, state) = (tx.clone(), state.clone());
                    open.spawn(async move {
                        if let Ok(Some(answer)) = tokio::time::timeout(PATIENCE, serve(stream, &state)).await {
                            let _ = tx.send(answer).await;
                        }
                    });
                    while open.try_join_next().is_some() {}
                }
            });
        }
        drop(tx);
        rx.recv().await.ok_or_else(|| Error::internal("The sign-in listener stopped"))?
    }
}

/// Answer one request. `Some` when it is the end of our sign-in.
async fn serve(mut stream: TcpStream, state: &str) -> Option<Result<Secret<String>>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 || buf.len() + n > MAX_REQUEST {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf);
    let mut first = head.lines().next().unwrap_or_default().split(' ');
    let target = match (first.next(), first.next()) {
        (Some("GET"), Some(t)) if t.starts_with('/') => t,
        _ => return reply(&mut stream, "405 Method Not Allowed", "Nothing here", "").await,
    };
    let url = url::Url::parse("http://localhost").ok()?.join(target).ok()?;
    if url.path() != "/" {
        return reply(&mut stream, "404 Not Found", "Nothing here", "").await;
    }
    let param = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    if param("state").as_deref() != Some(state) {
        return reply(
            &mut stream,
            "400 Bad Request",
            "This is not the current sign-in",
            "It may come from an older tab. Go back to Pumice and start again if nothing happens.",
        )
        .await;
    }
    if let Some(code) = param("code").filter(|c| !c.is_empty()) {
        reply(
            &mut stream,
            "200 OK",
            "You can go back to Pumice",
            "Pumice is finishing the sign-in. This tab can be closed.",
        )
        .await;
        return Some(Ok(code.into()));
    }
    reply(
        &mut stream,
        "200 OK",
        "The sign-in did not finish",
        "Go back to Pumice to try again. This tab can be closed.",
    )
    .await;
    Some(Err(match param("error").as_deref() {
        Some("access_denied") => {
            Error::auth("The sign-in was cancelled on the Microsoft page").key("error.accounts.declined")
        }
        _ => Error::auth("Microsoft could not complete the sign-in")
            .key("error.accounts.codeRejected")
            .hint("Start again."),
    }))
}

async fn reply(stream: &mut TcpStream, status: &str, title: &str, body: &str) -> Option<Result<Secret<String>>> {
    let page = format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Pumice</title>\
         <style>:root{{color-scheme:light dark}}body{{font:16px/1.5 system-ui,sans-serif;display:grid;place-content:center;\
         min-height:90vh;margin:0;padding:1rem;text-align:center}}h1{{font-size:1.4rem;margin:0 0 .5rem}}p{{margin:0;opacity:.75}}</style>\
         <h1>{title}</h1><p>{body}</p></html>"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\
         cache-control: no-store\r\nreferrer-policy: no-referrer\r\n\
         content-security-policy: default-src 'none'; style-src 'unsafe-inline'\r\n\r\n",
        page.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(page.as_bytes()).await;
    let _ = stream.shutdown().await;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(redirect: &str, target: &str) -> String {
        let addr = redirect.trim_start_matches("http://").replace("localhost", "127.0.0.1");
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(format!("GET {target} HTTP/1.1\r\nhost: localhost\r\n\r\n").as_bytes()).await.unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn only_the_right_state_ends_the_wait() {
        let l = Loopback::bind().await.unwrap();
        let redirect = l.redirect.clone();
        let wait = tokio::spawn(async move { l.wait("good").await });
        // A spare connection that never says anything must not block the real one.
        let _idle =
            TcpStream::connect(redirect.trim_start_matches("http://").replace("localhost", "127.0.0.1")).await.unwrap();
        assert!(get(&redirect, "/favicon.ico").await.starts_with("HTTP/1.1 404"));
        assert!(get(&redirect, "/?code=stolen&state=bad").await.starts_with("HTTP/1.1 400"));
        assert!(get(&redirect, "/?code=stolen").await.starts_with("HTTP/1.1 400"));
        assert!(!wait.is_finished());
        let page = get(&redirect, "/?code=abc%2B1&state=good").await;
        assert!(page.starts_with("HTTP/1.1 200") && !page.contains("abc"));
        assert_eq!(wait.await.unwrap().unwrap().expose(), "abc+1");
    }

    #[tokio::test]
    async fn a_refusal_is_reported() {
        let l = Loopback::bind().await.unwrap();
        let redirect = l.redirect.clone();
        let wait = tokio::spawn(async move { l.wait("s").await });
        get(&redirect, "/?error=access_denied&error_description=x&state=s").await;
        let e = wait.await.unwrap().unwrap_err();
        assert_eq!((e.code, e.key.as_deref()), (ErrorCode::AuthRequired, Some("error.accounts.declined")));
    }
}
