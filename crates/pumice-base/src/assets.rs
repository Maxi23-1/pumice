//! Binary resources for the UI (icons, thumbnails, skins), served by a custom URL scheme in the
//! app and by HTTP in the development bridge. Keeping them out of JSON avoids base64 overhead.

use crate::app::Ctx;
use crate::error::{Error, Result};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Asset {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Safe to cache forever: the URL changes when the content does.
    pub immutable: bool,
}

#[derive(Debug, Clone)]
pub struct AssetRequest {
    /// Decoded path segments after the provider name.
    pub path: Vec<String>,
    pub query: Vec<(String, String)>,
}

impl AssetRequest {
    pub fn seg(&self, i: usize) -> Result<&str> {
        self.path.get(i).map(String::as_str).ok_or_else(|| Error::invalid("Incomplete asset address"))
    }
    pub fn rest(&self, from: usize) -> String {
        self.path.get(from..).unwrap_or_default().join("/")
    }
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

type Fut = Pin<Box<dyn Future<Output = Result<Asset>> + Send>>;
type Handler = Arc<dyn Fn(Ctx, AssetRequest) -> Fut + Send + Sync>;

#[derive(Default)]
pub struct AssetRegistry {
    providers: BTreeMap<&'static str, Handler>,
}

impl AssetRegistry {
    /// `add("screenshot", ...)` handles `/screenshot/...`.
    pub fn add<F, Fu>(&mut self, name: &'static str, f: F)
    where
        F: Fn(Ctx, AssetRequest) -> Fu + Send + Sync + 'static,
        Fu: Future<Output = Result<Asset>> + Send + 'static,
    {
        self.providers.insert(name, Arc::new(move |c, r| Box::pin(f(c, r))));
    }

    /// `path_and_query` looks like `/screenshot/abc.png?w=320`.
    pub async fn serve(&self, ctx: &Ctx, path_and_query: &str) -> Result<Asset> {
        let u = url::Url::parse("asset://local/")?.join(path_and_query.trim_start_matches('/'))?;
        let mut path: Vec<String> = Vec::new();
        for seg in u.path_segments().into_iter().flatten().filter(|s| !s.is_empty()) {
            path.push(percent_decode(seg)?);
        }
        if path.is_empty() {
            return Err(Error::invalid("Empty asset address"));
        }
        let name = path.remove(0);
        let h = self
            .providers
            .get(name.as_str())
            .ok_or_else(|| Error::not_found(format!("No asset provider called {name}")))?;
        let query = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
        h(ctx.clone(), AssetRequest { path, query }).await
    }
}

fn percent_decode(s: &str) -> Result<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        if b == b'%' {
            let hex: Vec<u8> = it.by_ref().take(2).collect();
            let v = std::str::from_utf8(&hex)
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| Error::invalid("Bad asset address"))?;
            out.push(v);
        } else {
            out.push(b);
        }
    }
    Ok(String::from_utf8(out)?)
}

pub fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "html" => "text/html",
        "woff2" => "font/woff2",
        "ogg" => "audio/ogg",
        "txt" | "md" | "log" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
