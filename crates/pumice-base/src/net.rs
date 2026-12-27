//! HTTP: JSON with a disk cache, and parallel downloads that resume and verify.

use crate::db::Db;
use crate::error::{Error, ErrorCode, Result, ResultExt};
use crate::fsx;
use crate::settings::SettingsStore;
use crate::tasks::{TaskCtx, Unit};
use futures_util::StreamExt;
use md5::Md5;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, header};
use serde::{Serialize, de::DeserializeOwned};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use tokio::time::Instant;

const ATTEMPTS: u32 = 5;
/// The most one download may take when nobody said how big it is. A server that never stops
/// sending must not fill the disk.
const MAX_UNKNOWN: u64 = 8 << 30;
/// Catalogues sometimes round sizes; the checksum decides in the end.
const SLACK: u64 = 1 << 20;
/// Connections that share the downloads. Over HTTP/2 everything from one host would otherwise go
/// through a single one, and one lost packet would hold up every file.
const LANES: usize = 4;
/// Files from this size on are fetched in [`PIECES`] parts at once.
const SPLIT_FROM: u64 = if cfg!(test) { 400_000 } else { 24 << 20 };
const PIECES: u64 = 4;
/// A connection opened early is worth nothing once the pool has closed it.
const WARM_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hash {
    Md5(String),
    Sha1(String),
    Sha256(String),
    Sha512(String),
}

impl Hash {
    pub fn hex(&self) -> &str {
        match self {
            Hash::Md5(s) | Hash::Sha1(s) | Hash::Sha256(s) | Hash::Sha512(s) => s,
        }
    }
}

enum Hasher {
    Md5(Md5),
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Box<Sha512>),
}

impl Hasher {
    fn new(h: &Hash) -> Self {
        match h {
            Hash::Md5(_) => Hasher::Md5(Md5::new()),
            Hash::Sha1(_) => Hasher::Sha1(Sha1::new()),
            Hash::Sha256(_) => Hasher::Sha256(Sha256::new()),
            Hash::Sha512(_) => Hasher::Sha512(Box::new(Sha512::new())),
        }
    }
    fn update(&mut self, b: &[u8]) {
        match self {
            Hasher::Md5(h) => h.update(b),
            Hasher::Sha1(h) => h.update(b),
            Hasher::Sha256(h) => h.update(b),
            Hasher::Sha512(h) => h.update(b),
        }
    }
    fn finish(self) -> String {
        match self {
            Hasher::Md5(h) => hex::encode(h.finalize()),
            Hasher::Sha1(h) => hex::encode(h.finalize()),
            Hasher::Sha256(h) => hex::encode(h.finalize()),
            Hasher::Sha512(h) => hex::encode(h.finalize()),
        }
    }
}

/// One file to fetch.
#[derive(Debug, Clone)]
pub struct Download {
    /// Tried in order; later entries are mirrors.
    pub urls: Vec<String>,
    pub dest: PathBuf,
    pub size: Option<u64>,
    pub hash: Option<Hash>,
    pub executable: bool,
}

impl Download {
    pub fn new(url: impl Into<String>, dest: impl Into<PathBuf>) -> Self {
        Self { urls: vec![url.into()], dest: dest.into(), size: None, hash: None, executable: false }
    }
    pub fn size(mut self, size: impl Into<Option<u64>>) -> Self {
        self.size = size.into();
        self
    }
    pub fn hash(mut self, hash: impl Into<Option<Hash>>) -> Self {
        self.hash = hash.into();
        self
    }
    pub fn sha1(self, sha1: impl Into<String>) -> Self {
        self.hash(Hash::Sha1(sha1.into()))
    }
    pub fn sha512(self, sha512: impl Into<String>) -> Self {
        self.hash(Hash::Sha512(sha512.into()))
    }
    pub fn mirror(mut self, url: impl Into<String>) -> Self {
        self.urls.push(url.into());
        self
    }
    pub fn executable(mut self, yes: bool) -> Self {
        self.executable = yes;
        self
    }

    /// Cheap presence check: right size, or simply present when the size is unknown.
    pub fn is_present(&self) -> bool {
        match std::fs::metadata(&self.dest) {
            Ok(m) if m.is_file() => self.size.is_none_or(|s| s == m.len()),
            _ => false,
        }
    }

    /// Full check, reading and hashing the file.
    pub fn is_intact(&self) -> bool {
        self.is_present() && self.hash.as_ref().is_none_or(|h| hash_file(&self.dest, h).is_ok_and(|x| x.eq_ignore_ascii_case(h.hex())))
    }
}

/// Hash a file with the algorithm of `like`.
pub fn hash_file(path: &Path, like: &Hash) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Hasher::new(like);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(h.finish());
        }
        h.update(&buf[..n]);
    }
}

/// Token bucket shared by all downloads.
struct Limiter {
    next: Mutex<Instant>,
}

impl Limiter {
    async fn take(&self, bytes: usize, bps: u64) {
        if bps == 0 {
            return;
        }
        let until = {
            let mut next = self.next.lock().await;
            let now = Instant::now();
            let at = (*next).max(now);
            *next = at + Duration::from_secs_f64(bytes as f64 / bps as f64);
            at
        };
        tokio::time::sleep_until(until).await;
    }
}

pub struct Net {
    client: OnceLock<Client>,
    lanes: [OnceLock<Client>; LANES],
    turn: AtomicUsize,
    warm: parking_lot::Mutex<HashMap<String, Instant>>,
    /// Catalogue answers on their way, so that two askers cause one request.
    asking: Turns<String>,
    settings: Arc<SettingsStore>,
    db: Arc<Db>,
    limiter: Limiter,
    /// Files being fetched, so that two tasks never write the same partial file.
    active: Turns<PathBuf>,
}

impl Net {
    pub fn new(settings: Arc<SettingsStore>, db: Arc<Db>) -> Self {
        Self {
            client: OnceLock::new(),
            lanes: Default::default(),
            turn: AtomicUsize::new(0),
            warm: Default::default(),
            asking: Default::default(),
            settings,
            db,
            limiter: Limiter { next: Mutex::new(Instant::now()) },
            active: Default::default(),
        }
    }

    fn build() -> Client {
        Client::builder()
            .user_agent(crate::USER_AGENT)
            .connect_timeout(Duration::from_secs(12))
            .read_timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(8)
            .http2_adaptive_window(true)
            .build()
            .expect("static HTTP client configuration is valid")
    }

    /// Built on first use: loading root certificates is not free, and a launcher that only shows
    /// its library never needs them.
    pub fn client(&self) -> &Client {
        self.client.get_or_init(Self::build)
    }

    /// The next connection for a download.
    fn lane(&self) -> &Client {
        self.lanes[self.turn.fetch_add(1, Ordering::Relaxed) % LANES].get_or_init(Self::build)
    }

    /// Open a connection to the server of `url` before it is needed: finding it and agreeing on keys
    /// takes longer than fetching a small file. Best effort, at most once a minute per host.
    pub async fn warm(&self, url: &str) {
        let host = host(url);
        {
            let mut warm = self.warm.lock();
            if warm.get(&host).is_some_and(|t| t.elapsed() < WARM_FOR) {
                return;
            }
            warm.insert(host, Instant::now());
        }
        self.turn.store(0, Ordering::Relaxed);
        let first = self.lanes[0].get_or_init(Self::build);
        if let Err(e) = first.head(url).timeout(Duration::from_secs(8)).send().await {
            tracing::debug!("no early connection: {e}");
        }
    }

    pub fn request(&self, method: Method, url: &str) -> RequestBuilder {
        self.client().request(method, url)
    }

    /// Send with retries for transient failures. Only for requests that can be repeated.
    pub async fn send(&self, req: RequestBuilder) -> Result<Response> {
        self.send_attempts(req, 4).await
    }

    /// Like [`Self::send`], with another number of attempts.
    pub async fn send_attempts(&self, req: RequestBuilder, attempts: u32) -> Result<Response> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let this = req.try_clone().ok_or_else(|| Error::internal("The request body cannot be repeated"))?;
            let wait = match this.send().await {
                Ok(r) if r.status().is_success() || r.status() == StatusCode::NOT_MODIFIED => return Ok(r),
                Ok(r) if attempt < attempts && is_transient(r.status()) => retry_after(&r).unwrap_or(backoff(attempt)),
                Ok(r) => return Err(status_error(r).await),
                Err(e) if attempt < attempts && (e.is_connect() || e.is_timeout() || e.is_request()) => backoff(attempt),
                Err(e) => return Err(e.into()),
            };
            tokio::time::sleep(wait).await;
        }
    }

    pub async fn get_bytes(&self, url: &str) -> Result<bytes::Bytes> {
        Ok(self.send(self.request(Method::GET, url)).await?.bytes().await?)
    }

    pub async fn get_text(&self, url: &str) -> Result<String> {
        Ok(self.send(self.request(Method::GET, url)).await?.text().await?)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        let bytes = self.get_bytes(url).await?;
        serde_json::from_slice(&bytes).with_ctx(|| format!("Unexpected answer from {}", host(url)))
    }

    pub async fn post_json<B: Serialize, T: DeserializeOwned>(&self, url: &str, body: &B) -> Result<T> {
        let r = self.send(self.request(Method::POST, url).json(body)).await?;
        let bytes = r.bytes().await?;
        serde_json::from_slice(&bytes).with_ctx(|| format!("Unexpected answer from {}", host(url)))
    }

    /// GET with a disk cache. Fresh entries are served without a request; stale ones are
    /// revalidated by ETag; and when the network is down, a stale answer beats no answer.
    pub async fn get_text_cached(&self, url: &str, ttl: Duration) -> Result<String> {
        self.text_cached(url, ttl, |r| r).await
    }

    pub async fn get_json_cached<T: DeserializeOwned>(&self, url: &str, ttl: Duration) -> Result<T> {
        let text = self.get_text_cached(url, ttl).await?;
        serde_json::from_str(&text).with_ctx(|| format!("Unexpected answer from {}", host(url)))
    }

    /// Same as [`Self::get_text_cached`], with a hook to add headers such as an API key.
    /// Headers are not part of the cache key and are never stored.
    pub async fn text_cached(&self, url: &str, ttl: Duration, with: impl Fn(RequestBuilder) -> RequestBuilder) -> Result<String> {
        if let Some((text, _, true)) = self.db.cache_get(url)? {
            return Ok(text);
        }
        // Whoever asks second waits for the answer of the first.
        let turn = self.asking.of(url.to_string());
        let _turn = turn.lock().await;
        let cached = self.db.cache_get(url)?;
        if let Some((text, _, true)) = &cached {
            return Ok(text.clone());
        }
        let mut req = with(self.request(Method::GET, url));
        if let Some((_, Some(etag), _)) = &cached {
            req = req.header(header::IF_NONE_MATCH, etag);
        }
        let ttl_ms = ttl.as_millis() as i64;
        // With a stale copy in hand, do not make an offline user wait for retries.
        let sent = match &cached {
            Some(_) => self.send_attempts(req.timeout(Duration::from_secs(8)), 1).await,
            None => self.send(req).await,
        };
        match sent {
            Ok(r) if r.status() == StatusCode::NOT_MODIFIED => {
                let (text, etag, _) = cached.ctx("The server sent an empty answer")?;
                self.db.cache_put(url, &text, etag.as_deref(), ttl_ms)?;
                Ok(text)
            }
            Ok(r) => {
                let etag = r.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
                let text = r.text().await?;
                self.db.cache_put(url, &text, etag.as_deref(), ttl_ms)?;
                Ok(text)
            }
            Err(e) if e.code == ErrorCode::Network => match cached {
                Some((text, ..)) => {
                    tracing::info!("offline, using a stale copy of {}", host(url));
                    Ok(text)
                }
                None => Err(e),
            },
            Err(e) => Err(e),
        }
    }

    pub fn concurrency(&self) -> usize {
        match self.settings.get().network.concurrency {
            0 => (std::thread::available_parallelism().map_or(8, |n| n.get()) * 2).clamp(8, 32),
            n => (n as usize).clamp(1, 64),
        }
    }

    /// Fetch everything that is missing, in parallel. Progress is reported in bytes on `task`.
    /// Files already present with the right size are skipped without reading them.
    pub async fn fetch_all(&self, items: Vec<Download>, task: &TaskCtx) -> Result<()> {
        self.fetch_all_with(items, task, false).await
    }

    /// `verify` re-hashes files that are already present, for repairs.
    pub async fn fetch_all_with(&self, items: Vec<Download>, task: &TaskCtx, verify: bool) -> Result<()> {
        let mut missing = fsx::blocking(move || {
            // Checking thousands of small asset files is quick, but not free: keep it off the runtime.
            Ok(items.into_iter().filter(|d| if verify { !d.is_intact() } else { !d.is_present() }).collect::<Vec<_>>())
        })
        .await?;
        missing.sort_by(|a, b| a.dest.cmp(&b.dest));
        missing.dedup_by(|a, b| a.dest == b.dest);
        // Biggest first: a large file started last would leave the other slots idle at the end.
        missing.sort_by_key(|d| std::cmp::Reverse(d.size.unwrap_or(u64::MAX)));
        task.total(missing.iter().map(|d| d.size.unwrap_or(0)).sum(), Unit::Bytes);

        let mut stream =
            futures_util::stream::iter(missing).map(|d| async move { self.fetch(&d, task).await }).buffer_unordered(self.concurrency());
        while let Some(r) = stream.next().await {
            r?;
        }
        task.finish_phase();
        Ok(())
    }

    /// Fetch one file, resuming a partial download, trying mirrors and verifying the hash.
    pub async fn fetch(&self, d: &Download, task: &TaskCtx) -> Result<()> {
        if let Some(p) = d.dest.parent() {
            tokio::fs::create_dir_all(p).await.with_ctx(|| format!("Creating {}", p.display()))?;
        }
        let turn = self.active.of(d.dest.clone());
        let _turn = match turn.try_lock() {
            Ok(g) => g,
            Err(_) => {
                let g = tokio::select! {
                    g = turn.lock() => g,
                    _ = task.cancelled() => return Err(Error::cancelled()),
                };
                // Somebody else just fetched this very file.
                let c = d.clone();
                if fsx::blocking(move || Ok(c.is_intact())).await? {
                    task.advance(d.size.unwrap_or(0));
                    return Ok(());
                }
                g
            }
        };
        let mut last = Error::network("No download address");
        for attempt in 0..ATTEMPTS {
            task.check()?;
            let url = &d.urls[attempt as usize % d.urls.len().max(1)];
            let mut credited = 0;
            let outcome = tokio::select! {
                r = self.fetch_once(d, url, task, &mut credited) => r,
                _ = task.cancelled() => return Err(Error::cancelled()),
            };
            match outcome {
                Ok(()) => return Ok(()),
                Err(e) => {
                    task.retreat(credited);
                    let hopeless = d.urls.len() == 1
                        && (matches!(e.code, ErrorCode::NotFound | ErrorCode::AuthRequired | ErrorCode::Io)
                            || e.key.as_deref() == Some(TOO_BIG));
                    tracing::debug!(%url, attempt, "download failed: {e}");
                    last = e;
                    if hopeless {
                        break;
                    }
                    if attempt + 1 < ATTEMPTS {
                        tokio::time::sleep(backoff(attempt + 1)).await;
                    }
                }
            }
        }
        Err(last.context(format!("Downloading {}", d.dest.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())))
    }

    async fn fetch_once(&self, d: &Download, url: &str, task: &TaskCtx, credited: &mut u64) -> Result<()> {
        let part = part_path(&d.dest);
        // Resuming is only safe when the end result can be checked.
        let resumable = d.hash.is_some();
        let have = if resumable { tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0) } else { 0 };
        let have = if d.size.is_some_and(|s| have > s) { 0 } else { have };

        if have == 0
            && let (Some(size), true) = (d.size, resumable)
            && size >= SPLIT_FROM
            && self.concurrency() > 1
            && self.fetch_split(url, &part, size, task, credited).await?
        {
            return self.finish(d, part, size, None).await;
        }

        let mut hasher = d.hash.as_ref().map(Hasher::new);
        let mut offset = 0;
        let complete = have > 0 && d.size == Some(have);
        let mut response = None;
        if !complete {
            let mut req = self.lane().get(url);
            if have > 0 {
                req = req.header(header::RANGE, format!("bytes={have}-"));
            }
            let r = req.send().await?;
            match r.status() {
                StatusCode::PARTIAL_CONTENT => offset = have,
                s if s.is_success() => {}
                StatusCode::RANGE_NOT_SATISFIABLE => {
                    let _ = tokio::fs::remove_file(&part).await;
                    return Err(Error::network("The partial file did not match, starting again"));
                }
                s if is_transient(s) => {
                    if let Some(w) = retry_after(&r) {
                        tokio::time::sleep(w).await;
                    }
                    return Err(Error::network(format!("{} answered {s}", host(url))));
                }
                // Some servers know the file but not parts of it.
                _ if have > 0 => {
                    let _ = tokio::fs::remove_file(&part).await;
                    return Err(Error::network(format!("{} does not continue downloads, starting again", host(url))));
                }
                _ => return Err(status_error(r).await),
            }
            response = Some(r);
        } else {
            offset = have;
        }

        if offset > 0 {
            // Feed what is already on disk to the hasher.
            if let Some(h) = hasher.take() {
                let p = part.clone();
                hasher = Some(
                    fsx::blocking(move || {
                        use std::io::Read;
                        let mut h = h;
                        let mut f = std::fs::File::open(&p)?.take(offset);
                        let mut buf = vec![0u8; 256 * 1024];
                        loop {
                            let n = f.read(&mut buf)?;
                            if n == 0 {
                                return Ok(h);
                            }
                            h.update(&buf[..n]);
                        }
                    })
                    .await?,
                );
            }
            task.advance(offset);
            *credited += offset;
        }

        let mut written = offset;
        let cap = d.size.map_or(MAX_UNKNOWN, |s| s.saturating_add(SLACK));
        if let Some(r) = response {
            if r.content_length().is_some_and(|n| offset.saturating_add(n) > cap) {
                return Err(too_big(url));
            }
            let mut f = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(offset == 0)
                .append(false)
                .open(&part)
                .await
                .with_ctx(|| format!("Creating {}", part.display()))?;
            if offset > 0 {
                use tokio::io::AsyncSeekExt;
                f.seek(std::io::SeekFrom::Start(offset)).await?;
            }
            let mut f = tokio::io::BufWriter::with_capacity(128 * 1024, f);
            let limit = self.settings.get().network.limit_bps;
            let mut body = r.bytes_stream();
            let mut failure: Option<Error> = None;
            while let Some(chunk) = body.next().await {
                let chunk = match chunk {
                    Ok(c) => c,
                    Err(e) => {
                        failure = Some(e.into());
                        break;
                    }
                };
                if written + chunk.len() as u64 > cap {
                    drop(f);
                    let _ = tokio::fs::remove_file(&part).await;
                    return Err(too_big(url));
                }
                self.limiter.take(chunk.len(), limit).await;
                if let Some(h) = &mut hasher {
                    h.update(&chunk);
                }
                f.write_all(&chunk).await?;
                written += chunk.len() as u64;
                task.advance(chunk.len() as u64);
                *credited += chunk.len() as u64;
            }
            // Flush before reporting a dropped connection: what arrived is what the next attempt
            // resumes from.
            f.flush().await?;
            if let Some(e) = failure {
                return Err(e);
            }
        }

        self.finish(d, part, written, hasher).await
    }

    /// Fetch a big file in parts, over several connections. False when the server only sends whole files.
    async fn fetch_split(&self, url: &str, part: &Path, size: u64, task: &TaskCtx, credited: &mut u64) -> Result<bool> {
        let step = size.div_ceil(PIECES);
        let bounds: Vec<(u64, u64)> = (0..PIECES).map(|i| (i * step, ((i + 1) * step).min(size))).collect();
        let ask = |(from, to): (u64, u64)| async move {
            let r = self.lane().get(url).header(header::RANGE, format!("bytes={from}-{}", to - 1)).send().await?;
            let range = r.headers().get(header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).unwrap_or_default();
            let fits = r.status() == StatusCode::PARTIAL_CONTENT && range == format!("bytes {from}-{}/{size}", to - 1);
            Ok::<_, Error>(fits.then_some(r))
        };
        // The first answer tells whether this works at all, and where a redirect leads.
        let Some(first) = ask(bounds[0]).await? else { return Ok(false) };

        let seg = part.with_extension("seg");
        let file = tokio::fs::File::create(&seg).await.with_ctx(|| format!("Creating {}", seg.display()))?;
        file.set_len(size).await?;
        drop(file);
        let mut split = Split {
            seg: seg.clone(),
            part: part.to_path_buf(),
            got: bounds.iter().map(|_| AtomicU64::new(0)).collect(),
            len: bounds.iter().map(|(a, b)| b - a).collect(),
            done: false,
        };
        let limit = self.settings.get().network.limit_bps;
        let total = AtomicU64::new(0);
        let mut first = Some(first);
        let jobs = bounds.iter().enumerate().map(|(i, b)| {
            let (first, seg, got, total) = (first.take(), &seg, &split.got[i], &total);
            async move {
                use tokio::io::AsyncSeekExt;
                let r = match first {
                    Some(r) => r,
                    None => ask(*b).await?.ok_or_else(|| Error::network(format!("{} stopped sending parts", host(url))))?,
                };
                let mut f = tokio::fs::OpenOptions::new().write(true).open(seg).await?;
                f.seek(std::io::SeekFrom::Start(b.0)).await?;
                let (mut body, mut n) = (r.bytes_stream(), 0u64);
                while let Some(chunk) = body.next().await {
                    let chunk = chunk?;
                    if n + chunk.len() as u64 > b.1 - b.0 {
                        return Err(too_big(url));
                    }
                    self.limiter.take(chunk.len(), limit).await;
                    f.write_all(&chunk).await?;
                    n += chunk.len() as u64;
                    got.store(n, Ordering::Relaxed);
                    total.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                    task.advance(chunk.len() as u64);
                }
                f.flush().await?;
                if n < b.1 - b.0 { Err(Error::network(format!("{} closed the connection", host(url)))) } else { Ok(()) }
            }
        });
        let ended = futures_util::future::try_join_all(jobs).await;
        *credited += total.load(Ordering::Relaxed);
        ended?;
        tokio::fs::rename(&seg, part).await?;
        split.done = true;
        Ok(true)
    }

    /// Check what arrived and give it its name. Without a `hasher` that saw the bytes, they are read again.
    async fn finish(&self, d: &Download, part: PathBuf, written: u64, hasher: Option<Hasher>) -> Result<()> {
        let bad = match (&d.hash, hasher, d.size) {
            (Some(want), Some(h), _) => !h.finish().eq_ignore_ascii_case(want.hex()),
            (Some(want), None, _) => {
                let (p, like) = (part.clone(), want.clone());
                !fsx::blocking(move || hash_file(&p, &like)).await?.eq_ignore_ascii_case(want.hex())
            }
            (_, _, Some(size)) => written != size,
            _ => false,
        };
        if bad {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(
                Error::corrupt("The downloaded file does not match its checksum").hint("A proxy or antivirus may be changing downloads.")
            );
        }
        #[cfg(unix)]
        if d.executable {
            use std::os::unix::fs::PermissionsExt;
            tokio::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).await?;
        }
        let (from, to) = (part, d.dest.clone());
        fsx::blocking(move || fsx::rename_retry(&from, &to).with_ctx(|| format!("Finishing {}", to.display()))).await
    }
}

/// One lock per key, for things that should happen once although several ask for them.
pub struct Turns<K>(parking_lot::Mutex<HashMap<K, Weak<Mutex<()>>>>);

impl<K> Default for Turns<K> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<K: std::hash::Hash + Eq> Turns<K> {
    pub fn of(&self, key: K) -> Arc<Mutex<()>> {
        let mut all = self.0.lock();
        if let Some(m) = all.get(&key).and_then(Weak::upgrade) {
            return m;
        }
        all.retain(|_, w| w.strong_count() > 0);
        let m = Arc::new(Mutex::new(()));
        all.insert(key, Arc::downgrade(&m));
        m
    }
}

/// A download in several parts. Whatever ends it, what arrived without a gap from the start is kept
/// where the next attempt continues.
struct Split {
    seg: PathBuf,
    part: PathBuf,
    /// Bytes received per part, and how many each one has.
    got: Vec<AtomicU64>,
    len: Vec<u64>,
    done: bool,
}

impl Drop for Split {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let mut whole = 0;
        for (got, len) in self.got.iter().zip(&self.len) {
            let n = got.load(Ordering::Relaxed);
            whole += n;
            if n < *len {
                break;
            }
        }
        let keep = || {
            std::fs::OpenOptions::new().write(true).open(&self.seg)?.set_len(whole)?;
            std::fs::rename(&self.seg, &self.part)
        };
        if whole == 0 || keep().is_err() {
            let _ = std::fs::remove_file(&self.seg);
        }
    }
}

const TOO_BIG: &str = "error.download.tooBig";

fn too_big(url: &str) -> Error {
    Error::corrupt(format!("{} sends more data than the file should have", host(url))).key(TOO_BIG)
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

fn is_transient(s: StatusCode) -> bool {
    s.is_server_error() || matches!(s, StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT)
}

fn retry_after(r: &Response) -> Option<Duration> {
    let secs: u64 = r.headers().get(header::RETRY_AFTER)?.to_str().ok()?.parse().ok()?;
    Some(Duration::from_secs(secs.min(30)))
}

fn backoff(attempt: u32) -> Duration {
    // Spread retries out so that hundreds of parallel downloads do not come back together.
    let jitter = (crate::now_ms() as u64 ^ (attempt as u64 * 7919)) % 200;
    Duration::from_millis(250 * 2u64.pow(attempt.min(6)) / 2 + jitter)
}

async fn status_error(r: Response) -> Error {
    let status = r.status();
    let host = host(r.url().as_str());
    let body = r.text().await.unwrap_or_default();
    let detail = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| {
            ["description", "errorMessage", "error_description", "message", "error"]
                .iter()
                .find_map(|k| v.get(k).and_then(|x| x.as_str()).map(str::to_owned))
        })
        .unwrap_or_default();
    let message = if detail.is_empty() { format!("{host} answered {status}") } else { format!("{host}: {detail}") };
    let code = match status.as_u16() {
        404 | 410 => ErrorCode::NotFound,
        401 | 403 => ErrorCode::AuthRequired,
        400 | 405 | 409 | 422 => ErrorCode::External,
        _ => ErrorCode::Network,
    };
    Error::new(code, message).details(serde_json::json!({ "status": status.as_u16() }))
}

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "the server".into())
}

/// Addresses that are not on the public internet.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => is_private_v4(a),
        IpAddr::V6(a) => is_private_v6(a),
    }
}

fn is_private_v4(a: Ipv4Addr) -> bool {
    let [x, y, z, _] = a.octets();
    a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_multicast()
        || a.is_documentation()
        || x == 0
        || x >= 240
        || (x == 100 && (64..128).contains(&y))
        || (x == 192 && y == 0 && z == 0)
        || (x == 198 && (y == 18 || y == 19))
}

fn is_private_v6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    let embedded = |hi: u16, lo: u16| is_private_v4(Ipv4Addr::from(((hi as u32) << 16) | lo as u32));
    if s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) {
        // Mapped and the old "compatible" form; the latter includes :: and ::1.
        return s[5] == 0 || embedded(s[6], s[7]);
    }
    match s[0] {
        // NAT64 and 6to4 reach an IPv4 address.
        0x0064 if s[1] == 0xff9b => s[2] != 0 || embedded(s[6], s[7]),
        0x2002 => embedded(s[1], s[2]),
        // Teredo hides the address, documentation has none.
        0x2001 if s[1] == 0 || s[1] == 0xdb8 => true,
        x => (x & 0xfe00) == 0xfc00 || (x & 0xffc0) == 0xfe80 || (x & 0xffc0) == 0xfec0 || (x & 0xff00) == 0xff00,
    }
}

/// Resolves names to public addresses only, so that an address somebody else wrote cannot reach
/// the router or a service of this computer. Combine it with refusing IP addresses in the URL.
pub struct PublicDns;

impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| !is_private_ip(a.ip()) && !is_private_ip(a.ip().to_canonical()))
                .collect();
            if found.is_empty() {
                return Err("the name leads to an address of the local network".into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A tiny server that drops the connection halfway through the first answer.
    async fn flaky(body: Vec<u8>) -> (String, Arc<AtomicU32>, Arc<Mutex<Vec<String>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let hits = Arc::new(AtomicU32::new(0));
        let ranges = Arc::new(Mutex::new(vec![]));
        let (h, rs) = (hits.clone(), ranges.clone());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let n = h.fetch_add(1, Ordering::SeqCst);
                let mut buf = vec![0; 4096];
                let len = s.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..len]).to_ascii_lowercase();
                let start = req
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.trim().trim_end_matches('-').parse::<usize>().ok());
                rs.lock().await.push(format!("{start:?}"));
                let from = start.unwrap_or(0);
                let status = if start.is_some() { "206 Partial Content" } else { "200 OK" };
                let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len() - from);
                s.write_all(head.as_bytes()).await.unwrap();
                let end = if n == 0 { body.len() / 2 } else { body.len() };
                s.write_all(&body[from..end]).await.unwrap();
                let _ = s.shutdown().await;
            }
        });
        (format!("http://{addr}/file"), hits, ranges)
    }

    fn net(dir: &Path) -> Net {
        Net::new(Arc::new(SettingsStore::load(dir.join("settings.json"))), Arc::new(Db::in_memory()))
    }

    #[tokio::test]
    async fn resumes_after_a_dropped_connection() {
        let dir = tempfile::tempdir().unwrap();
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let sha1 = hex::encode(<Sha1 as Digest>::digest(&body));
        let (url, hits, ranges) = flaky(body.clone()).await;
        let d = Download::new(url, dir.path().join("a/b.bin")).size(body.len() as u64).sha1(sha1);
        net(dir.path()).fetch(&d, &TaskCtx::silent()).await.unwrap();
        assert_eq!(std::fs::read(&d.dest).unwrap(), body);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(ranges.lock().await[1], "Some(100000)", "the second request must continue, not restart");
        assert!(d.is_intact());
        assert!(!part_path(&d.dest).exists());
    }

    #[tokio::test]
    async fn rejects_a_wrong_hash() {
        let dir = tempfile::tempdir().unwrap();
        let (url, hits, _) = flaky(vec![1; 10]).await;
        hits.store(1, Ordering::SeqCst);
        let d = Download::new(url, dir.path().join("x")).sha1("0".repeat(40));
        let e = net(dir.path()).fetch_once(&d, &d.urls[0], &TaskCtx::silent(), &mut 0).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Corrupt);
        assert!(!d.dest.exists() && !part_path(&d.dest).exists());
    }

    /// Answers every request with `head` and then as many bytes as the client takes.
    async fn endless(head: &'static str) -> (String, Arc<AtomicU32>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let hits = Arc::new(AtomicU32::new(0));
        let h = hits.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                h.fetch_add(1, Ordering::SeqCst);
                let _ = s.read(&mut [0; 4096]).await;
                let _ = s.write_all(head.as_bytes()).await;
                while s.write_all(&[7; 64 * 1024]).await.is_ok() {}
            }
        });
        (format!("http://{addr}/file"), hits)
    }

    #[tokio::test]
    async fn stops_when_a_server_sends_too_much() {
        let dir = tempfile::tempdir().unwrap();
        let n = net(dir.path());
        let (url, hits) = endless("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n").await;
        let d = Download::new(url, dir.path().join("known")).size(1000);
        let e = n.fetch(&d, &TaskCtx::silent()).await.unwrap_err();
        assert_eq!(e.key.as_deref(), Some(TOO_BIG));
        assert_eq!(hits.load(Ordering::SeqCst), 1, "asking again would not help");
        assert!(!d.dest.exists() && !part_path(&d.dest).exists());

        let (url, _) = endless("HTTP/1.1 200 OK\r\ncontent-length: 9999999999999\r\n\r\n").await;
        let d = Download::new(url, dir.path().join("unknown"));
        let e = n.fetch(&d, &TaskCtx::silent()).await.unwrap_err();
        assert_eq!(e.key.as_deref(), Some(TOO_BIG));
        assert!(!part_path(&d.dest).exists(), "refused before the first byte");
    }

    /// Answers ranges the way file servers do. The part that starts at `drop` ends early, once.
    async fn ranged(body: Vec<u8>, drop: usize) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let (body, log, dropped) = (Arc::new(body), seen.clone(), Arc::new(AtomicU32::new(0)));
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                let (body, log, dropped) = (body.clone(), log.clone(), dropped.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0; 4096];
                    let len = s.read(&mut buf).await.unwrap();
                    let req = String::from_utf8_lossy(&buf[..len]).to_ascii_lowercase();
                    let range = req.lines().find_map(|l| l.strip_prefix("range: bytes=")).unwrap_or("0-").trim().to_string();
                    log.lock().await.push(range.clone());
                    let (from, to) = range.split_once('-').unwrap();
                    let from: usize = from.parse().unwrap();
                    let to = to.parse::<usize>().map_or(body.len(), |t| t + 1);
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\ncontent-range: bytes {from}-{}/{}\r\nconnection: close\r\n\r\n",
                        to - from,
                        to - 1,
                        body.len()
                    );
                    s.write_all(head.as_bytes()).await.unwrap();
                    let cut = from == drop && dropped.fetch_add(1, Ordering::SeqCst) == 0;
                    // The other parts get to finish first, so that the outcome is always the same.
                    if cut {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                    let _ = s.write_all(&body[from..if cut { from + 1000 } else { to }]).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        (format!("http://{addr}/file"), seen)
    }

    #[tokio::test]
    async fn big_files_come_in_parts() {
        let dir = tempfile::tempdir().unwrap();
        let body: Vec<u8> = (0..1_000_003u32).map(|i| (i % 247) as u8).collect();
        let sha1 = hex::encode(<Sha1 as Digest>::digest(&body));
        let (url, seen) = ranged(body.clone(), usize::MAX).await;
        let d = Download::new(url, dir.path().join("a.jar")).size(body.len() as u64).sha1(sha1.clone());
        net(dir.path()).fetch(&d, &TaskCtx::silent()).await.unwrap();
        assert_eq!(std::fs::read(&d.dest).unwrap(), body);
        assert_eq!(seen.lock().await.len(), PIECES as usize);

        // The third part breaks: the first two and what came of it are kept.
        let (url, seen) = ranged(body.clone(), 500_002).await;
        let d = Download::new(url, dir.path().join("b.jar")).size(body.len() as u64).sha1(sha1);
        net(dir.path()).fetch(&d, &TaskCtx::silent()).await.unwrap();
        assert_eq!(std::fs::read(&d.dest).unwrap(), body);
        assert_eq!(seen.lock().await.last().unwrap(), "501002-");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "nothing is left behind");
    }

    #[tokio::test]
    async fn the_same_question_is_asked_once() {
        let dir = tempfile::tempdir().unwrap();
        let (url, hits, _) = flaky(b"{\"a\":1}".to_vec()).await;
        hits.store(1, Ordering::SeqCst);
        let n = net(dir.path());
        let ttl = Duration::from_secs(60);
        let (a, b) = tokio::join!(n.get_text_cached(&url, ttl), n.get_text_cached(&url, ttl));
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn two_tasks_share_one_download() {
        let dir = tempfile::tempdir().unwrap();
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 249) as u8).collect();
        let sha1 = hex::encode(<Sha1 as Digest>::digest(&body));
        let (url, hits, _) = flaky(body.clone()).await;
        hits.store(1, Ordering::SeqCst);
        let d = Download::new(url, dir.path().join("a.jar")).size(body.len() as u64).sha1(sha1);
        let (n, t) = (net(dir.path()), TaskCtx::silent());
        let (a, b, c) = tokio::join!(n.fetch(&d, &t), n.fetch(&d, &t), n.fetch(&d, &t));
        a.and(b).and(c).unwrap();
        assert_eq!(std::fs::read(&d.dest).unwrap(), body);
        assert_eq!(hits.load(Ordering::SeqCst), 2, "one request for all three");
    }

    #[tokio::test]
    async fn stale_cache_is_used_offline() {
        let dir = tempfile::tempdir().unwrap();
        let n = net(dir.path());
        let url = "http://127.0.0.1:1/never";
        n.db.cache_put(url, "{\"a\":1}", None, -1).unwrap();
        let v: serde_json::Value = n.get_json_cached(url, Duration::from_secs(1)).await.unwrap();
        assert_eq!(v["a"], 1);
    }
}
