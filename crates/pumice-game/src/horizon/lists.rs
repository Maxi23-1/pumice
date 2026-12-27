//! The signed lists of the project: which builds and tools exist, and the index of its mods.
//!
//! A root key signs the roles, the keys named there sign the lists, and a list pins every file by
//! checksum. So nothing that is downloaded has to be trusted, whichever server sent it.
//! The format is described in `docs/security.md` of the project, "Signed lists".

use super::root;
use base64::{Engine, engine::general_purpose::STANDARD};
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use std::time::Duration;

const BASE: &str = "https://dl.playhorizon.dev";
/// `root-keys.txt` of the project, 2026-12-07.
const ROOT: &str = "M552DlGPycMhcT7WEZ9xWhkUE+tAUO1KSNOx1sdQ9lU=";
/// A list this fresh is not asked for again.
const FRESH: Duration = Duration::from_secs(600);
const FORMAT: u64 = 2;

/// What is trusted so far. Kept on disk, so that an old list cannot be passed off as a new one.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Trust {
    epoch: u64,
    root: Vec<String>,
    threshold: usize,
    releases: Vec<String>,
    launcher: Vec<String>,
    registry: Vec<String>,
    seen_releases: u64,
    seen_registry: u64,
}

impl Default for Trust {
    fn default() -> Self {
        Self {
            epoch: 0,
            root: vec![ROOT.into()],
            threshold: 1,
            releases: vec![],
            launcher: vec![],
            registry: vec![],
            seen_releases: 0,
            seen_registry: 0,
        }
    }
}

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signatures: Vec<String>,
}

#[derive(Deserialize)]
struct Header {
    format: u64,
    role: String,
    epoch: u64,
    seq: u64,
}

#[derive(Deserialize)]
struct RootKeys {
    keys: Vec<String>,
    threshold: usize,
}

#[derive(Deserialize)]
struct Floors {
    releases: u64,
    registry: u64,
}

#[derive(Deserialize)]
struct Roles {
    root: RootKeys,
    releases: Vec<String>,
    launcher: Vec<String>,
    registry: Vec<String>,
    floors: Floors,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct Releases {
    pub bases: Vec<String>,
    pub tags: Vec<Tag>,
}

/// One release: a build of the game (`nightly-<date>-<commit>`), of its tools or of its launcher.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Tag {
    pub tag: String,
    /// SHA-256 of its list of checksums.
    pub sums: String,
    pub files: Vec<File>,
    #[serde(default)]
    pub minecraft: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct File {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct Registry {
    bases: Vec<String>,
    index: Object,
}

#[derive(Debug, Clone, Deserialize)]
struct Object {
    sha256: String,
    size: u64,
}

fn signed_by(key: &str, message: &[u8], signature: &[u8]) -> bool {
    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
    STANDARD.decode(key).is_ok_and(|k| UnparsedPublicKey::new(&ED25519, k).verify(message, signature).is_ok())
}

fn not_genuine() -> Error {
    Error::corrupt("The signature of the Rust Edition downloads is not valid, so nothing was installed")
        .hint("Try again later. If it stays like this, Pumice may need an update.")
}

/// Open an envelope that at least `threshold` different keys signed as a `kind`.
fn open(bytes: &[u8], kind: &str, keys: &[String], threshold: usize) -> Result<(Vec<u8>, Header)> {
    let e: Envelope = serde_json::from_slice(bytes).map_err(|_| not_genuine())?;
    let payload = STANDARD.decode(&e.payload).map_err(|_| not_genuine())?;
    let message = [format!("horizon dist v2 {kind}\n").as_bytes(), &payload].concat();
    let signatures: Vec<_> = e.signatures.iter().take(16).filter_map(|s| STANDARD.decode(s).ok()).collect();
    let mut signers: Vec<_> = keys.iter().filter(|k| signatures.iter().any(|s| signed_by(k, &message, s))).collect();
    signers.sort();
    signers.dedup();
    if threshold == 0 || signers.len() < threshold {
        return Err(not_genuine());
    }
    let head: Header = serde_json::from_slice(&payload).map_err(|_| not_genuine())?;
    if head.role != kind {
        return Err(not_genuine());
    }
    if head.format != FORMAT {
        return Err(Error::unsupported("The list of Rust Edition builds has a newer format than Pumice knows").hint("Update Pumice."));
    }
    Ok((payload, head))
}

impl Trust {
    /// Take the next roles. Both the root known so far and the one named inside have to sign them.
    fn step(&mut self, bytes: &[u8]) -> Result<()> {
        let (payload, head) = open(bytes, "roles", &self.root, self.threshold)?;
        let r: Roles = serde_json::from_slice(&payload).map_err(|_| not_genuine())?;
        open(bytes, "roles", &r.root.keys, r.root.threshold)?;
        if head.epoch != self.epoch + 1 {
            return Err(not_genuine());
        }
        *self = Trust {
            epoch: head.epoch,
            root: r.root.keys,
            threshold: r.root.threshold,
            releases: r.releases,
            launcher: r.launcher,
            registry: r.registry,
            seen_releases: self.seen_releases.max(r.floors.releases),
            seen_registry: self.seen_registry.max(r.floors.registry),
        };
        Ok(())
    }

    /// The body of a list, when the right key signed it and it is not older than the last one.
    fn list<T: serde::de::DeserializeOwned>(&mut self, kind: &str, bytes: &[u8]) -> Result<T> {
        let keys = if kind == "releases" { &self.releases } else { &self.registry };
        let (payload, head) = open(bytes, kind, keys, 1)?;
        let seen = if kind == "releases" { &mut self.seen_releases } else { &mut self.seen_registry };
        if head.epoch != self.epoch || head.seq < *seen {
            return Err(not_genuine());
        }
        *seen = head.seq;
        serde_json::from_slice(&payload).ctx("Reading the list of Rust Edition builds")
    }
}

fn folder(ctx: &Ctx) -> PathBuf {
    root(ctx).join("lists")
}

/// One caller at a time refreshes a list. The others then find it fresh.
#[derive(Default)]
struct Turn(tokio::sync::Mutex<()>);

/// Get a list from the network, or the last good one when it is `fresh` enough or there is no network.
async fn list<T: serde::de::DeserializeOwned>(ctx: &Ctx, kind: &str, fresh: Duration) -> Result<T> {
    let turn = ctx.ext::<Turn>();
    let _turn = turn.0.lock().await;
    let (trust_file, file) = (folder(ctx).join("trust.json"), folder(ctx).join(format!("{kind}.json")));
    let mut trust: Trust = fsx::read_json_opt(&trust_file).ok().flatten().unwrap_or_default();
    let kept = std::fs::read(&file).ok();
    let age = fsx::mtime_ms(&file).map_or(i64::MAX, |t| now_ms() - t);
    if let Some(k) = &kept
        && age < i64::try_from(fresh.as_millis()).unwrap_or(i64::MAX)
        && let Ok(v) = trust.clone().list(kind, k)
    {
        return Ok(v);
    }
    match fetch(ctx, kind, &mut trust).await {
        Ok((v, bytes)) => {
            fsx::write_atomic(&file, &bytes)?;
            fsx::write_json(&trust_file, &trust)?;
            Ok(v)
        }
        // Without a network, an old list still says what the installed things are.
        Err(e) if e.code == ErrorCode::Network => match kept.map(|k| trust.list(kind, &k)) {
            Some(Ok(v)) => Ok(v),
            _ => Err(e.context("Looking for Rust Edition builds")),
        },
        Err(e) => Err(e),
    }
}

async fn fetch<T: serde::de::DeserializeOwned>(ctx: &Ctx, kind: &str, trust: &mut Trust) -> Result<(T, Vec<u8>)> {
    // The keys change rarely, one step at a time. The first missing step is the end.
    for _ in 0..64 {
        match ctx.net.get_bytes(&format!("{BASE}/dist/roles-{}.json", trust.epoch + 1)).await {
            Ok(b) => trust.step(&b)?,
            Err(e) if e.code == ErrorCode::NotFound => break,
            Err(e) => return Err(e),
        }
    }
    let bytes = ctx.net.get_bytes(&format!("{BASE}/dist/{kind}.json")).await?.to_vec();
    Ok((trust.list(kind, &bytes)?, bytes))
}

pub(super) async fn releases(ctx: &Ctx, force: bool) -> Result<Releases> {
    list(ctx, "releases", if force { Duration::ZERO } else { FRESH }).await
}

/// The last known list, without waiting for a network.
pub(super) async fn releases_known(ctx: &Ctx) -> Option<Releases> {
    list(ctx, "releases", Duration::MAX / 4).await.ok()
}

fn address(bases: &[String], tag: &str, file: &str) -> Result<Vec<String>> {
    let urls: Vec<_> =
        bases.iter().filter(|b| b.starts_with("https://")).map(|b| b.replace("{tag}", tag).replace("{file}", file)).collect();
    if urls.is_empty() { Err(Error::external("The list of Rust Edition builds names no server")) } else { Ok(urls) }
}

/// A download of a listed file. Its checksum comes from the signed list.
pub(super) fn download(bases: &[String], tag: &str, f: &File, to: &Path) -> Result<Download> {
    let mut urls = address(bases, tag, &f.name)?.into_iter();
    let mut d = Download::new(urls.next().unwrap_or_default(), to).size(f.size).hash(Hash::Sha256(f.sha256.clone()));
    for u in urls {
        d = d.mirror(u);
    }
    Ok(d)
}

/// The launcher of the project has its own key besides the one of the list. Both have to agree.
pub(super) async fn check_launcher(ctx: &Ctx, r: &Releases, t: &Tag, f: &File) -> Result<()> {
    let trust: Trust = fsx::read_json(&folder(ctx).join("trust.json"))?;
    let sums = ctx.net.get_text(&address(&r.bases, &t.tag, "SHA256SUMS")?[0]).await?;
    let signatures = ctx.net.get_text(&address(&r.bases, &t.tag, "SHA256SUMS.sig")?[0]).await?;
    if sha256(sums.as_bytes()) != t.sums || !launcher_signed(&trust.launcher, &t.tag, &sums, &signatures, f) {
        return Err(not_genuine());
    }
    Ok(())
}

fn launcher_signed(keys: &[String], tag: &str, sums: &str, signatures: &str, f: &File) -> bool {
    let message = format!("horizon release {tag}\n{sums}");
    let signed = signatures
        .lines()
        .filter_map(|l| STANDARD.decode(l.trim()).ok())
        .any(|s| keys.iter().any(|k| signed_by(k, message.as_bytes(), &s)));
    signed && sums.lines().any(|l| l.split_once(char::is_whitespace).is_some_and(|(h, n)| h == f.sha256 && n.trim() == f.name))
}

fn sha256(bytes: &[u8]) -> String {
    use aws_lc_rs::digest::{SHA256, digest};
    digest(&SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The file with every mod, pack and shader of the project, downloaded when it changed.
pub(super) async fn index_file(ctx: &Ctx, task: &TaskCtx) -> Result<PathBuf> {
    let r: Registry = list(ctx, "registry", FRESH).await?;
    let hash = &r.index.sha256;
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(not_genuine());
    }
    let file = folder(ctx).join(format!("index-{hash}.json"));
    if file.is_file() {
        return Ok(file);
    }
    let f = File { name: hash.clone(), sha256: hash.clone(), size: r.index.size };
    let got = ctx.net.fetch_all(vec![download(&r.bases, "objects", &f, &file)?], task).await;
    let mut older: Vec<_> = std::fs::read_dir(folder(ctx))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| *p != file && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("index-")))
        .collect();
    older.sort_by_key(|p| std::cmp::Reverse(fsx::mtime_ms(p)));
    match got {
        Ok(()) => {
            for p in older {
                let _ = std::fs::remove_file(p);
            }
            Ok(file)
        }
        Err(e) if e.code == ErrorCode::Network => older.into_iter().find(|p| p.extension().is_some_and(|x| x == "json")).ok_or(e),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    struct Key(Ed25519KeyPair);
    impl Key {
        fn new() -> Self {
            Self(Ed25519KeyPair::generate().unwrap())
        }
        fn public(&self) -> String {
            STANDARD.encode(self.0.public_key().as_ref())
        }
        fn sign(&self, message: &[u8]) -> String {
            STANDARD.encode(self.0.sign(message).as_ref())
        }
    }

    fn envelope(kind: &str, body: Value, keys: &[&Key]) -> Vec<u8> {
        let payload = body.to_string().into_bytes();
        let message = [format!("horizon dist v2 {kind}\n").as_bytes(), &payload].concat();
        let signatures: Vec<_> = keys.iter().map(|k| k.sign(&message)).collect();
        json!({"payload": STANDARD.encode(&payload), "signatures": signatures}).to_string().into_bytes()
    }

    fn roles(epoch: u64, root: &Key, list: &Key) -> Value {
        json!({"format": 2, "role": "roles", "epoch": epoch, "seq": epoch, "root": {"keys": [root.public()], "threshold": 1},
            "releases": [list.public()], "launcher": [list.public()], "registry": [list.public()], "floors": {"releases": 5, "registry": 5}})
    }

    fn releases(seq: u64, epoch: u64) -> Value {
        json!({"format": 2, "role": "releases", "epoch": epoch, "seq": seq, "bases": ["https://x/{tag}/{file}"], "tags": []})
    }

    #[test]
    fn only_lists_of_the_trusted_keys_are_read_and_never_older_ones() {
        let (root, list, stranger) = (Key::new(), Key::new(), Key::new());
        let mut t = Trust { root: vec![root.public()], ..Trust::default() };
        assert!(t.clone().step(&envelope("roles", roles(1, &root, &list), &[&stranger])).is_err());
        assert!(t.clone().step(&envelope("roles", roles(2, &root, &list), &[&root])).is_err(), "a step is missing");
        t.step(&envelope("roles", roles(1, &root, &list), &[&root])).unwrap();

        let good = envelope("releases", releases(7, 1), &[&list]);
        assert!(t.list::<Releases>("releases", &good).is_ok());
        assert!(t.list::<Releases>("releases", &good).is_ok(), "the same one again");
        for bad in [
            envelope("releases", releases(6, 1), &[&list]),
            envelope("releases", releases(9, 2), &[&list]),
            envelope("releases", releases(9, 1), &[&stranger]),
            envelope("registry", releases(9, 1), &[&list]),
        ] {
            assert_eq!(t.list::<Releases>("releases", &bad).unwrap_err().code, ErrorCode::Corrupt);
        }
        // A new root needs the old one and itself.
        let next = Key::new();
        assert!(t.clone().step(&envelope("roles", roles(2, &next, &list), &[&next])).is_err());
        assert!(t.clone().step(&envelope("roles", roles(2, &next, &list), &[&root])).is_err());
        t.step(&envelope("roles", roles(2, &next, &list), &[&root, &next])).unwrap();
        assert_eq!((t.epoch, t.seen_releases), (2, 7));
    }

    #[test]
    fn the_launcher_needs_its_own_signature() {
        let key = Key::new();
        let f = File { name: "l.zip".into(), sha256: "ab".repeat(32), size: 1 };
        let sums = format!("{}  l.zip\n", f.sha256);
        let sig = key.sign(format!("horizon release launcher@1\n{sums}").as_bytes());
        let ok = |keys: &[String], tag: &str, sums: &str| launcher_signed(keys, tag, sums, &sig, &f);
        assert!(ok(&[key.public()], "launcher@1", &sums));
        assert!(!ok(&[key.public()], "launcher@2", &sums));
        assert!(!ok(&[Key::new().public()], "launcher@1", &sums));
        assert!(!ok(&[key.public()], "launcher@1", &sums.replace("ab", "ba")));
    }

    #[test]
    fn addresses_are_https() {
        let b = |s: &str| vec![s.to_string()];
        assert_eq!(address(&b("https://x/mods/{tag}/{file}"), "objects", "ab").unwrap(), ["https://x/mods/objects/ab"]);
        assert!(address(&b("http://x/{tag}/{file}"), "a", "b").is_err());
    }

    #[tokio::test]
    #[ignore = "asks the servers of the project"]
    async fn live_lists() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let r = super::releases(&ctx, true).await.unwrap();
        assert!(r.tags.iter().any(|t| t.tag.starts_with("nightly-") && t.minecraft.is_some()), "{r:?}");
        let l = r.tags.iter().find(|t| t.tag.starts_with("launcher@")).unwrap();
        check_launcher(&ctx, &r, l, &l.files[0]).await.unwrap();
        assert!(index_file(&ctx, &TaskCtx::silent()).await.unwrap().is_file());
    }
}
