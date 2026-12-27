//! Secret storage: one random key in the OS keychain, everything else in an encrypted file.
//!
//! Tokens do not fit in the Windows Credential Manager (2560 bytes), and one keychain item means
//! at most one permission prompt on macOS.
//!
//! File: `PUMICE1\n`, 8 bytes identifying the key, a 24-byte nonce, then XChaCha20-Poly1305 over a
//! JSON map. The first 16 bytes are authenticated too.

use crate::lock::{FileLock, Stamp, stamp};
use crate::secret::Secret;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const MAGIC: &[u8; 8] = b"PUMICE1\n";
const HEADER: usize = 16;
const NONCE: usize = 24;
/// Tests never touch the real item.
const SERVICE: &str = if cfg!(test) { "dev.pumice.launcher.test" } else { "dev.pumice.launcher" };
const KEY_NAME: &str = "vault-key";
pub const KEY_ENV: &str = "PUMICE_SECRET_KEY";

type RawKey = [u8; 32];

/// Where the encryption key comes from.
#[derive(Clone, Debug)]
pub enum KeySource {
    Keychain,
    /// Supplied by the user, for machines without a keychain. Wins over the keychain.
    Fixed(Secret<RawKey>),
    /// The supplied key is unusable. Kept as a state so that it is reported instead of ignored.
    Invalid,
    /// No keychain on this system: secrets live in memory. The text says why.
    None(String),
}

impl KeySource {
    /// `PUMICE_SECRET_KEY` when set, the OS keychain otherwise.
    pub fn from_env() -> Self {
        match std::env::var(KEY_ENV) {
            Ok(v) if !v.trim().is_empty() => Self::parse(&v),
            _ => Self::Keychain,
        }
    }

    /// 32 bytes as 64 hexadecimal digits or as Base64. A short pass-phrase is refused: it would
    /// only look like protection.
    pub fn parse(text: &str) -> Self {
        let text = text.trim();
        let bytes = hex::decode(text).ok().or_else(|| base64::engine::general_purpose::STANDARD.decode(text).ok());
        match bytes.and_then(|b| RawKey::try_from(b).ok()) {
            Some(key) => Self::Fixed(Secret::new(key)),
            None => Self::Invalid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    /// Encrypted file, key in the keychain of the operating system.
    Keychain,
    /// Encrypted file, key from `PUMICE_SECRET_KEY`.
    Environment,
    /// Nothing is written: sign-ins last until Pumice closes.
    Memory,
    /// `PUMICE_SECRET_KEY` is set but is not a valid key. Nothing can be saved until it is fixed.
    InvalidKey,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatus {
    pub kind: StorageKind,
    /// Sign-ins survive a restart.
    pub persistent: bool,
    pub note: Option<Text>,
}

#[derive(Default)]
enum Backing {
    #[default]
    Closed,
    File(Secret<RawKey>),
    Memory(String),
}

#[derive(Default)]
struct Inner {
    backing: Backing,
    entries: BTreeMap<String, String>,
    stamp: Stamp,
}

/// Named secrets. Blocking: the keychain may show a prompt, so async code goes through
/// [`crate::secrets`].
pub struct SecretStore {
    path: PathBuf,
    lock: PathBuf,
    keys: KeySource,
    inner: Mutex<Inner>,
}

impl SecretStore {
    pub fn new(root: &Path, keys: KeySource) -> Self {
        Self { path: root.join("accounts.bin"), lock: root.join("accounts.lock"), keys, inner: Mutex::default() }
    }

    pub fn get(&self, name: &str) -> Result<Option<Secret<String>>> {
        let mut inner = self.inner.lock();
        // Do not wake the keychain up only to learn that nothing was ever saved.
        if matches!(inner.backing, Backing::Closed) && !self.path.exists() {
            return Ok(None);
        }
        self.open(&mut inner, false)?;
        self.reload(&mut inner)?;
        Ok(inner.entries.get(name).cloned().map(Secret::new))
    }

    pub fn put(&self, name: &str, value: &Secret<String>) -> Result<()> {
        self.change(|m| m.insert(name.to_string(), value.expose().clone()) != Some(value.expose().clone()))
    }

    /// Removing something that is not there is not an error.
    pub fn delete(&self, name: &str) -> Result<()> {
        if matches!(self.inner.lock().backing, Backing::Closed) && !self.path.exists() {
            return Ok(());
        }
        self.change(|m| m.remove(name).is_some())
    }

    /// True when what is saved now is gone after a restart.
    pub fn is_volatile(&self) -> bool {
        matches!(self.inner.lock().backing, Backing::Memory(_))
    }

    pub fn status(&self) -> StorageStatus {
        let memory = |why: &str| StorageStatus {
            kind: StorageKind::Memory,
            persistent: false,
            note: Some(text!(
                "accounts.storage.memory",
                "This system has no keychain Pumice can use ({reason}), so sign-ins last until Pumice closes. On a server or in CI, set PUMICE_SECRET_KEY.",
                reason = why
            )),
        };
        if let Backing::Memory(why) = &self.inner.lock().backing {
            return memory(why);
        }
        let saved = |kind| StorageStatus { kind, persistent: true, note: None };
        match &self.keys {
            KeySource::Fixed(_) => saved(StorageKind::Environment),
            KeySource::Invalid => StorageStatus {
                kind: StorageKind::InvalidKey,
                persistent: false,
                note: Some(text!(
                    "accounts.storage.invalidKey",
                    "PUMICE_SECRET_KEY must be 32 random bytes written as 64 hexadecimal digits."
                )),
            },
            KeySource::None(why) => memory(why),
            KeySource::Keychain => match keychain::available() {
                Ok(()) => saved(StorageKind::Keychain),
                Err(why) => memory(&why),
            },
        }
    }

    fn change(&self, edit: impl FnOnce(&mut BTreeMap<String, String>) -> bool) -> Result<()> {
        let mut inner = self.inner.lock();
        let _lock = FileLock::take(&self.lock);
        self.open(&mut inner, true)?;
        self.reload(&mut inner)?;
        if !edit(&mut inner.entries) {
            return Ok(());
        }
        if let Backing::File(key) = &inner.backing {
            let bytes = seal(key.expose(), &inner.entries)?;
            fsx::write_atomic(&self.path, &bytes)?;
            inner.stamp = stamp(&self.path);
        }
        Ok(())
    }

    /// Find the key. With `create`, make one when there is none yet.
    fn open(&self, inner: &mut Inner, create: bool) -> Result<()> {
        match &inner.backing {
            Backing::Closed => {}
            // A locked keychain may have been unlocked since. Once something was saved in memory,
            // stay there: switching would lose it.
            Backing::Memory(_) if inner.entries.is_empty() && matches!(self.keys, KeySource::Keychain) => {}
            _ => return Ok(()),
        }
        inner.backing = match &self.keys {
            KeySource::Fixed(key) => Backing::File(key.clone()),
            KeySource::Invalid => {
                return Err(Error::invalid(format!("{KEY_ENV} is not a valid key"))
                    .key("error.accounts.secretKey")
                    .hint("Use 32 random bytes written as 64 hexadecimal digits, for example from `openssl rand -hex 32`."));
            }
            KeySource::None(why) => Backing::Memory(why.clone()),
            KeySource::Keychain => match keychain::load() {
                Ok(Some(key)) => Backing::File(Secret::new(key)),
                Ok(None) => {
                    // The key is gone (new computer, reinstalled system): what it locked is lost.
                    self.set_aside();
                    if !create {
                        return Ok(());
                    }
                    match keychain::create() {
                        Ok(key) => Backing::File(Secret::new(key)),
                        Err(why) => Backing::Memory(why),
                    }
                }
                Err(why) => Backing::Memory(why),
            },
        };
        if let Backing::Memory(why) = &inner.backing {
            tracing::warn!("secrets are kept in memory only: {why}");
        }
        Ok(())
    }

    /// Read the file again when another process, or nobody yet, has loaded this version.
    fn reload(&self, inner: &mut Inner) -> Result<()> {
        let Backing::File(key) = &inner.backing else { return Ok(()) };
        let now = stamp(&self.path);
        if now == inner.stamp {
            return Ok(());
        }
        if now.is_none() {
            inner.entries.clear();
            inner.stamp = None;
            return Ok(());
        }
        let bytes = std::fs::read(&self.path).ctx("Reading the saved sign-ins")?;
        match unseal(key.expose(), &bytes) {
            Some(entries) => {
                inner.entries = entries;
                inner.stamp = now;
            }
            // A key from the environment may simply be the wrong one for this folder.
            None if matches!(self.keys, KeySource::Fixed(_)) => {
                return Err(Error::denied(format!("accounts.bin was saved with a different key than {KEY_ENV}"))
                    .key("error.accounts.wrongKey")
                    .hint("Use the original key, or point PUMICE_HOME to another folder."));
            }
            None => {
                self.set_aside();
                inner.entries.clear();
                inner.stamp = None;
            }
        }
        Ok(())
    }

    /// Never delete what cannot be read: the key may come back.
    fn set_aside(&self) {
        if self.path.exists() {
            let to = self.path.with_file_name(format!("accounts.unreadable-{}.bin", now_ms()));
            tracing::warn!("the saved sign-ins cannot be decrypted on this computer, keeping them as {}", to.display());
            if let Err(e) = fsx::rename_retry(&self.path, &to) {
                tracing::warn!("setting the old file aside failed: {e}");
            }
        }
    }
}

fn key_id(key: &RawKey) -> [u8; 8] {
    let hash = Sha256::new().chain_update(b"pumice key id").chain_update(key).finalize();
    let mut id = [0; 8];
    id.copy_from_slice(&hash[..8]);
    id
}

fn seal(key: &RawKey, entries: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(1024);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&key_id(key));
    let nonce: [u8; NONCE] = random()?;
    let plain = serde_json::to_vec(entries)?;
    let sealed = XChaCha20Poly1305::new(&Key::from(*key))
        .encrypt(&XNonce::from(nonce), Payload { msg: &plain, aad: &out })
        .map_err(|_| Error::internal("Encrypting the sign-ins failed"))?;
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// `None` for a foreign key, a damaged file or a future format.
fn unseal(key: &RawKey, bytes: &[u8]) -> Option<BTreeMap<String, String>> {
    let (header, rest) = bytes.split_at_checked(HEADER)?;
    let (nonce, sealed) = rest.split_at_checked(NONCE)?;
    if &header[..8] != MAGIC || header[8..] != key_id(key) {
        return None;
    }
    let nonce: [u8; NONCE] = nonce.try_into().ok()?;
    let plain = XChaCha20Poly1305::new(&Key::from(*key))
        .decrypt(&XNonce::from(nonce), Payload { msg: sealed, aad: header })
        .ok()?;
    serde_json::from_slice(&plain).ok()
}

/// Bytes from the operating system's generator.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    getrandom::fill(&mut out).map_err(|_| Error::internal("The system random generator is not available"))?;
    Ok(out)
}

/// The only code that talks to the keychain. Failures are plain sentences without secret data.
mod keychain {
    use super::{KEY_NAME, RawKey, SERVICE, random};
    use keyring::{Entry, Error};

    /// The Linux backend drives its own D-Bus event loop, which must not run on a Tokio thread.
    fn isolated<T: Send>(f: impl FnOnce() -> Result<T, String> + Send) -> Result<T, String> {
        std::thread::scope(|s| s.spawn(f).join()).unwrap_or_else(|_| Err("the keychain service crashed".into()))
    }

    fn explain(e: &Error) -> String {
        match e {
            Error::NoStorageAccess(_) => "the keychain is locked or access was refused".into(),
            Error::NoDefaultStore => "no keychain service is running".into(),
            // The other variants can carry raw data in `Debug`, but not in `Display`.
            other => other.to_string(),
        }
    }

    pub fn available() -> Result<(), String> {
        isolated(|| match Entry::store_status() {
            Ok(()) => Ok(()),
            Err(e) => Err(explain(e)),
        })
    }

    pub fn load() -> Result<Option<RawKey>, String> {
        isolated(|| {
            let entry = Entry::new(SERVICE, KEY_NAME).map_err(|e| explain(&e))?;
            match entry.get_secret() {
                Ok(bytes) => Ok(RawKey::try_from(bytes).ok()),
                Err(Error::NoEntry) => Ok(None),
                Err(e) => Err(explain(&e)),
            }
        })
    }

    pub fn create() -> Result<RawKey, String> {
        let key: RawKey = random().map_err(|e| e.message)?;
        isolated(move || {
            let entry = Entry::new(SERVICE, KEY_NAME).map_err(|e| explain(&e))?;
            entry.set_secret(&key).map_err(|e| explain(&e))?;
            // Trust only what comes back: some stores accept a value and then lose it.
            match entry.get_secret() {
                Ok(bytes) if bytes == key => Ok(key),
                _ => Err("the keychain did not keep the key".into()),
            }
        })
    }

    #[cfg(test)]
    pub fn delete() -> Result<(), String> {
        isolated(|| match Entry::new(SERVICE, KEY_NAME).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(explain(&e)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(b: u8) -> KeySource {
        KeySource::Fixed(Secret::new([b; 32]))
    }

    #[test]
    fn secrets_survive_and_are_not_readable_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let s = SecretStore::new(dir.path(), fixed(7));
        assert!(s.get("a").unwrap().is_none());
        s.put("a", &"token-one".to_string().into()).unwrap();
        s.put("b", &"token-two".to_string().into()).unwrap();
        let raw = std::fs::read(dir.path().join("accounts.bin")).unwrap();
        assert!(raw.starts_with(MAGIC));
        assert!(!raw.windows(5).any(|w| w == b"token"));

        let again = SecretStore::new(dir.path(), fixed(7));
        assert_eq!(again.get("a").unwrap().unwrap().expose(), "token-one");
        again.delete("a").unwrap();
        // The first store notices the change made by the second one.
        assert!(s.get("a").unwrap().is_none());
        assert_eq!(s.get("b").unwrap().unwrap().expose(), "token-two");
        assert_eq!(s.status().kind, StorageKind::Environment);
    }

    #[test]
    fn a_wrong_environment_key_destroys_nothing() {
        let dir = tempfile::tempdir().unwrap();
        SecretStore::new(dir.path(), fixed(1)).put("a", &"x".to_string().into()).unwrap();
        let wrong = SecretStore::new(dir.path(), fixed(2));
        assert_eq!(wrong.get("a").unwrap_err().code, ErrorCode::PermissionDenied);
        assert!(wrong.put("b", &"y".to_string().into()).is_err());
        assert_eq!(SecretStore::new(dir.path(), fixed(1)).get("a").unwrap().unwrap().expose(), "x");
    }

    #[test]
    fn tampering_is_detected() {
        let map = BTreeMap::from([("a".to_string(), "b".to_string())]);
        let good = seal(&[3; 32], &map).unwrap();
        assert_eq!(unseal(&[3; 32], &good), Some(map));
        for i in [0, 9, 20, good.len() - 1] {
            let mut bad = good.clone();
            bad[i] ^= 1;
            assert!(unseal(&[3; 32], &bad).is_none(), "byte {i}");
        }
        assert!(unseal(&[3; 32], &good[..20]).is_none());
    }

    #[test]
    fn without_a_keychain_nothing_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let s = SecretStore::new(dir.path(), KeySource::None("no keychain service is running".into()));
        s.put("a", &"x".to_string().into()).unwrap();
        assert_eq!(s.get("a").unwrap().unwrap().expose(), "x");
        assert!(s.is_volatile() && !s.status().persistent);
        assert!(s.status().note.unwrap().en.contains("no keychain service"));
        assert!(!dir.path().join("accounts.bin").exists());
    }

    #[test]
    fn environment_keys_are_strict() {
        assert!(matches!(KeySource::parse(&"ab".repeat(32)), KeySource::Fixed(_)));
        let b64 = base64::engine::general_purpose::STANDARD.encode([5u8; 32]);
        assert!(matches!(KeySource::parse(&b64), KeySource::Fixed(_)));
        assert!(matches!(KeySource::parse("hunter2"), KeySource::Invalid));
        assert!(!format!("{:?}", KeySource::parse(&"ab".repeat(32))).contains("171"));
        let dir = tempfile::tempdir().unwrap();
        let s = SecretStore::new(dir.path(), KeySource::Invalid);
        assert_eq!(s.put("a", &"x".to_string().into()).unwrap_err().code, ErrorCode::InvalidInput);
    }

    /// Uses the keychain of this computer, under a name of its own that is removed again.
    #[test]
    #[ignore = "needs an OS keychain"]
    fn live_keychain() {
        keychain::delete().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let s = SecretStore::new(dir.path(), KeySource::Keychain);
        assert_eq!(s.status().kind, StorageKind::Keychain);
        assert!(s.get("a").unwrap().is_none() && keychain::load().unwrap().is_none(), "reading creates nothing");
        s.put("a", &"x".repeat(5000).into()).unwrap();
        let again = SecretStore::new(dir.path(), KeySource::Keychain);
        assert_eq!(again.get("a").unwrap().unwrap().expose().len(), 5000);

        // The key is lost: the old file is kept aside and everything goes on.
        keychain::delete().unwrap();
        let fresh = SecretStore::new(dir.path(), KeySource::Keychain);
        assert!(fresh.get("a").unwrap().is_none());
        fresh.put("b", &"y".to_string().into()).unwrap();
        let names: Vec<_> =
            std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        assert!(
            names.iter().any(|n| n.starts_with("accounts.unreadable-")) && names.iter().any(|n| n == "accounts.bin")
        );
        keychain::delete().unwrap();
    }
}
