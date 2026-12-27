//! Requests that carry tokens.
//!
//! `ctx.net.send` quotes what servers answer and `serde_json` quotes what it cannot parse. Both
//! are right for catalogues and wrong here, so errors in this module are built from the status
//! code and our own words only.

use pumice_base::prelude::*;
use pumice_base::reqwest::{RequestBuilder, header};
use serde::de::DeserializeOwned;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(25);
const MAX_BODY: usize = 4 * 1024 * 1024;

pub struct Reply {
    pub status: u16,
    body: Vec<u8>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// `None` for anything that is not the expected JSON: these services also answer with empty
    /// bodies and with HTML pages of their CDN.
    pub fn json<T: DeserializeOwned>(&self) -> Option<T> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn parse<T: DeserializeOwned>(&self, who: &str) -> Result<T> {
        self.json().ok_or_else(|| {
            Error::external(format!("{who} sent an answer Pumice does not understand"))
                .key("error.accounts.badAnswer")
                .hint("Try again in a few minutes.")
                .details(json!({ "status": self.status }))
        })
    }

    pub fn into_body(self) -> Vec<u8> {
        self.body
    }

    pub fn mentions(&self, needle: &str) -> bool {
        String::from_utf8_lossy(&self.body).to_ascii_lowercase().contains(needle)
    }

    /// The error for a status nobody handled more precisely.
    pub fn failure(&self, who: &str) -> Error {
        let e = match self.status {
            429 => Error::network(format!("{who} is receiving too many requests from this connection"))
                .key("error.accounts.rateLimited")
                .hint("Wait a couple of minutes and try again."),
            500.. => Error::network(format!("{who} is having problems right now"))
                .key("error.accounts.serviceDown")
                .hint("This is not a problem with your account. Try again later."),
            s => Error::external(format!("{who} refused the request ({s})")).key("error.accounts.refused"),
        };
        e.details(json!({ "status": self.status }))
    }
}

/// Send, retrying what is worth retrying up to `attempts` times. Error statuses are returned as a
/// normal reply so that the caller can explain them.
pub async fn send(req: RequestBuilder, who: &str, attempts: u32) -> Result<Reply> {
    let req = req.timeout(TIMEOUT);
    let mut attempt = 1;
    loop {
        let again = attempt < attempts;
        // Multipart bodies cannot be cloned; those callers ask for a single attempt.
        let this = match req.try_clone() {
            Some(r) => r,
            None => return once(req, who).await.map(|(r, _)| r),
        };
        let wait = match once(this, who).await {
            Ok((r, wait)) if again && (r.status >= 500 || r.status == 429) => wait,
            Ok((r, _)) => return Ok(r),
            Err(_) if again => None,
            Err(e) => return Err(e),
        };
        tokio::time::sleep(wait.unwrap_or(Duration::from_millis(300 * u64::from(attempt)))).await;
        attempt += 1;
    }
}

async fn once(req: RequestBuilder, who: &str) -> Result<(Reply, Option<Duration>)> {
    let offline = |timeout: bool| {
        let message = if timeout { format!("{who} took too long to answer") } else { format!("Could not reach {who}") };
        Error::network(message).key("error.accounts.offline").hint("Check your internet connection and try again.")
    };
    let mut r = req.send().await.map_err(|e| offline(e.is_timeout()))?;
    let status = r.status().as_u16();
    let wait = r
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
        .map(|s| Duration::from_secs(s.min(10)));
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| offline(e.is_timeout()))? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(Error::external(format!("{who} sent an answer that is far too large")));
        }
        body.extend_from_slice(&chunk);
    }
    Ok((Reply { status, body }, wait))
}
