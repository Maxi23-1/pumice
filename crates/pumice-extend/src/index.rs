//! The community index of plugins and themes, and minisign signatures.
//!
//! `index.json` is signed as a whole (`index.json.minisig`). It carries a serial number and an
//! expiry date, so that an old signed copy cannot be replayed to hide an update or bring back a
//! revoked version. Each package is pinned by SHA-256 and may also be signed by its author.

use crate::manifest::version_cmp;
use crate::package;
use crate::themes::{ThemeMode, ThemeSeed, ThemeStyle};
use minisign_verify::{PublicKey, Signature};
use pumice_base::prelude::*;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Duration;

/// Public keys of the project, current and next. The second one is for replacing the first: ship
/// both for a while, then sign with the new one.
pub const INDEX_KEYS: [&str; 2] = ["RWR1hCK3Pru++Vc9ciRUR3JMJhhqrs1RG+dAmZlucTT6ojotR3KvifdW", ""];
const BASE: &str = "https://raw.githubusercontent.com/Maxi23-1/pumice/main";
const TTL: Duration = Duration::from_secs(3600);

/// Where the indexes live. Replace it with `ctx.set_ext` in tests or for a private index.
#[derive(Debug, Clone)]
pub struct IndexConfig {
    pub plugins: String,
    pub themes: String,
    pub keys: Vec<String>,
}

impl Default for IndexConfig {
    fn default() -> Self {
        Self {
            plugins: format!("{BASE}/plugins/index.json"),
            themes: format!("{BASE}/themes/index.json"),
            keys: INDEX_KEYS.iter().filter(|k| !k.is_empty()).map(|k| k.to_string()).collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Plugins,
    Themes,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Plugins => "plugins",
            Kind::Themes => "themes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IndexStatus {
    /// Signed by the project and current.
    Verified,
    /// This build knows no project key, so nothing proves where the index comes from.
    Unsigned,
    /// Signed, but too old to install from.
    Expired,
    /// There is no index yet.
    Missing,
}

impl IndexStatus {
    /// Whether packages may be installed from an index in this state.
    pub fn usable(self) -> Result<()> {
        match self {
            IndexStatus::Expired => {
                Err(Error::corrupt("The community index has expired").hint("Check the date of this computer, or try again later."))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IndexVersion {
    pub version: String,
    pub url: String,
    /// SHA-256 of the package, in hex.
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
    /// Contents of the author's `.minisig` file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default)]
    pub min_launcher: String,
    /// Permission ids the version asks for. Empty for themes.
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub published_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Minisign public key that signs every version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_key: Option<String>,
    pub versions: Vec<IndexVersion>,
}

/// Carries its colours, so that the gallery can draw a preview without loading images.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    pub modes: Vec<ThemeMode>,
    #[serde(default)]
    pub style: ThemeStyle,
    pub seed: ThemeSeed,
    /// The theme has custom CSS besides tokens.
    #[serde(default)]
    pub has_css: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_key: Option<String>,
    pub versions: Vec<IndexVersion>,
}

/// A version, or a whole package when `version` is missing, that must not be used any more.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "IndexRevoked")]
pub struct Revoked {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "{T}Index")]
pub struct Index<T> {
    pub status: IndexStatus,
    /// Grows with every publication.
    pub serial: u64,
    /// Milliseconds since the epoch, or 0.
    pub expires: i64,
    pub items: Vec<T>,
    pub revoked: Vec<Revoked>,
}

impl<T> Index<T> {
    pub fn revocation(&self, id: &str, version: &str) -> Option<&Revoked> {
        self.revoked.iter().find(|r| r.id == id && r.version.as_deref().is_none_or(|v| v == version))
    }

    pub fn check_revoked(&self, id: &str, v: &IndexVersion) -> Result<()> {
        match self.revocation(id, &v.version) {
            Some(r) => Err(Error::denied(format!("Version {} was withdrawn: {}", v.version, r.reason))),
            None => Ok(()),
        }
    }
}

#[derive(Deserialize)]
struct Raw {
    serial: u64,
    #[serde(default)]
    expires: i64,
    #[serde(default)]
    items: Vec<Value>,
    #[serde(default)]
    revoked: Vec<Revoked>,
}

/// Check a minisign signature made with prehashing, the default of every current tool.
pub fn verify(bytes: &[u8], signature: &str, key: &str) -> Result<()> {
    let bad = |what: &str| Error::denied(format!("The signature is not valid: {what}"));
    let key = PublicKey::from_base64(key.trim()).map_err(|_| bad("the public key cannot be read"))?;
    let sig = Signature::decode(signature.trim()).map_err(|_| bad("the signature cannot be read"))?;
    key.verify(bytes, &sig, false).map_err(|_| bad("the file was changed or signed with another key"))
}

/// Check an index and turn it into its public form. `seen` is the highest serial used before.
pub fn read<T: DeserializeOwned>(text: &str, signature: Option<&str>, keys: &[String], seen: u64, now: i64) -> Result<Index<T>> {
    let mut status = IndexStatus::Unsigned;
    if !keys.is_empty() {
        let sig = signature.ok_or_else(|| Error::denied("The community index is not signed"))?;
        if !keys.iter().any(|k| verify(text.as_bytes(), sig, k).is_ok()) {
            return Err(Error::denied("The signature of the community index is not valid")
                .hint("It may just have been updated. Try again in a few minutes."));
        }
        status = IndexStatus::Verified;
    }
    let raw: Raw = serde_json::from_str(text).ctx("Reading the community index")?;
    if status == IndexStatus::Verified {
        if raw.serial < seen {
            return Err(Error::denied(format!("The community index went back from {seen} to {}, so it was ignored", raw.serial)));
        }
        if raw.expires <= now {
            status = IndexStatus::Expired;
        }
    }
    // One entry written for a newer launcher must not take the whole index down.
    let items = raw.items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
    Ok(Index { status, serial: raw.serial, expires: raw.expires, items, revoked: raw.revoked })
}

fn serial_file(ctx: &Ctx) -> PathBuf {
    ctx.paths.plugins().join("index-serial.json")
}

/// Make a cached answer stale. It is still used when there is no network.
fn forget(ctx: &Ctx, url: &str) -> Result<()> {
    match ctx.db.cache_get(url)? {
        Some((text, etag, true)) => ctx.db.cache_put(url, &text, etag.as_deref(), -1),
        _ => Ok(()),
    }
}

pub async fn load<T: DeserializeOwned>(ctx: &Ctx, kind: Kind, refresh: bool) -> Result<Index<T>> {
    let cfg = ctx.ext::<IndexConfig>();
    let url = match kind {
        Kind::Plugins => &cfg.plugins,
        Kind::Themes => &cfg.themes,
    };
    let mut serials: BTreeMap<String, u64> = fsx::read_json_opt(&serial_file(ctx)).ok().flatten().unwrap_or_default();
    let seen = serials.get(kind.name()).copied().unwrap_or(0);

    let signature_url = format!("{url}.minisig");
    let mut fresh = refresh;
    loop {
        if fresh {
            forget(ctx, url)?;
            forget(ctx, &signature_url)?;
        }
        let text = match ctx.net.get_text_cached(url, TTL).await {
            Ok(t) => t,
            Err(e) if e.code == ErrorCode::NotFound => {
                return Ok(Index { status: IndexStatus::Missing, serial: 0, expires: 0, items: vec![], revoked: vec![] });
            }
            Err(e) => return Err(e.context("Reading the community index")),
        };
        let sig = if cfg.keys.is_empty() { None } else { ctx.net.get_text_cached(&signature_url, TTL).await.ok() };
        match read(&text, sig.as_deref(), &cfg.keys, seen, now_ms()) {
            Ok(idx) => {
                if idx.status == IndexStatus::Verified && idx.serial > seen {
                    serials.insert(kind.name().into(), idx.serial);
                    fsx::write_json(&serial_file(ctx), &serials)?;
                }
                return Ok(idx);
            }
            // The two files are cached apart, so one may be older than the other.
            Err(_) if !fresh => fresh = true,
            Err(e) => return Err(e),
        }
    }
}

/// The asked version, or the newest one this launcher can run.
pub fn pick<'a>(versions: &'a [IndexVersion], want: Option<&str>) -> Result<&'a IndexVersion> {
    match want {
        Some(w) => versions.iter().find(|v| v.version == w).with_ctx(|| format!("There is no version {w}")),
        None => versions
            .iter()
            .filter(|v| v.min_launcher.is_empty() || version_cmp(&v.min_launcher, pumice_base::VERSION).is_le())
            .max_by(|a, b| version_cmp(&a.version, &b.version))
            .ctx("No version works with this version of Pumice"),
    }
}

/// Download a package named by an index and check it against what the index says.
pub async fn fetch_package(ctx: &Ctx, v: &IndexVersion, key: Option<&str>, max: u64) -> Result<Vec<u8>> {
    let bytes = package::download(ctx, &v.url, max).await?;
    if !package::sha256(&bytes).eq_ignore_ascii_case(&v.sha256) {
        return Err(Error::corrupt("The downloaded file is not the one the community index describes"));
    }
    if let Some(key) = key {
        let sig = v.signature.as_deref().ok_or_else(|| Error::denied("This version is not signed by its author"))?;
        verify(&bytes, sig, key)?;
    }
    Ok(bytes)
}
