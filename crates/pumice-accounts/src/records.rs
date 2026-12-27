//! `accounts.json`: what the launcher may show about each account. Never a token.

use crate::lock::{FileLock, Stamp, stamp};
use parking_lot::Mutex;
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

/// Arm width of a skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkinVariant {
    /// Four pixels wide arms.
    #[default]
    Classic,
    /// Three pixels wide arms.
    Slim,
}

impl SkinVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
    /// The services answer in upper case, texture metadata in lower case.
    pub fn from_api(s: &str) -> Self {
        if s.eq_ignore_ascii_case("slim") { Self::Slim } else { Self::Classic }
    }
}

/// A cape the account owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cape {
    pub id: String,
    /// Name given by Mojang, for example "Migrator".
    pub name: String,
    pub active: bool,
    /// Picture of the cape: `assetUrl("/skin/cape/<texture>.png")`.
    pub texture: String,
}

/// The skin an account wears.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WornSkin {
    /// Texture id on Mojang's CDN. Empty for offline accounts.
    #[serde(default)]
    pub texture: String,
    pub variant: SkinVariant,
    /// Id in the wardrobe, once the picture was downloaded.
    #[serde(default)]
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    /// Only a new sign-in helps.
    SignIn,
    Attention,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: ProblemKind,
    pub reason: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The UUID with dashes. Microsoft accounts use random ones and offline accounts name-based
    /// ones, so they never collide.
    pub id: String,
    pub kind: AccountKind,
    pub name: String,
    pub added_at: i64,
    #[serde(default)]
    pub last_used: Option<i64>,
    /// End of life of the Minecraft token, so that listing accounts never opens the keychain.
    #[serde(default)]
    pub token_expires_at: Option<i64>,
    /// The tokens were only kept in memory by the process that saved them.
    #[serde(default)]
    pub volatile: bool,
    #[serde(default)]
    pub problem: Option<Problem>,
    #[serde(default)]
    pub skin: Option<WornSkin>,
    #[serde(default)]
    pub capes: Vec<Cape>,
    /// Instances that show this offline account's skin through a resource pack.
    #[serde(default)]
    pub skin_instances: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountsFile {
    pub active: Option<String>,
    /// When a Microsoft account that owns the game was first added on this installation.
    /// Survives the removal of that account.
    pub ownership_verified_at: Option<i64>,
    /// In the order chosen by the user.
    pub accounts: Vec<Record>,
}

impl AccountsFile {
    /// Accept an id, a UUID without dashes, or a name (case-insensitive when unambiguous).
    pub fn find(&self, wanted: &str) -> Result<&Record> {
        let wanted = wanted.trim();
        let plain = wanted.replace('-', "").to_ascii_lowercase();
        if let Some(r) = self.accounts.iter().find(|r| r.id.replace('-', "") == plain) {
            return Ok(r);
        }
        if let Some(r) = self.accounts.iter().find(|r| r.name == wanted) {
            return Ok(r);
        }
        let hits: Vec<_> = self.accounts.iter().filter(|r| r.name.eq_ignore_ascii_case(wanted)).collect();
        match hits.as_slice() {
            [one] => Ok(one),
            [] => Err(Error::not_found(format!("There is no account called \"{wanted}\""))
                .key("error.accounts.notFound")
                .hint("It may have been removed. Choose another account.")),
            _ => Err(Error::conflict(format!("Several accounts are called \"{wanted}\"")).hint("Use the id.")),
        }
    }

    pub fn active(&self) -> Option<&Record> {
        self.active.as_deref().and_then(|id| self.accounts.iter().find(|r| r.id == id))
    }

    pub fn get_mut(&mut self, id: &str) -> Result<&mut Record> {
        self.accounts
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| Error::not_found("This account was removed in the meantime").key("error.accounts.notFound"))
    }

    /// Insert, or update in place so that the user's order is kept.
    pub fn upsert(&mut self, record: Record) {
        match self.accounts.iter_mut().find(|r| r.id == record.id) {
            Some(old) => *old = record,
            None => self.accounts.push(record),
        }
    }
}

/// The file in memory. Reads follow changes made by other processes.
pub struct Records {
    path: PathBuf,
    lock: PathBuf,
    cached: Mutex<(Arc<AccountsFile>, Stamp)>,
}

impl Records {
    pub fn new(root: &Path) -> Self {
        Self { path: root.join("accounts.json"), lock: root.join("accounts.lock"), cached: Mutex::default() }
    }

    pub fn get(&self) -> Result<Arc<AccountsFile>> {
        let mut c = self.cached.lock();
        self.refresh(&mut c)?;
        Ok(c.0.clone())
    }

    /// Read, change, write. Nothing is written when the closure fails or changes nothing.
    pub fn update<T>(&self, f: impl FnOnce(&mut AccountsFile) -> Result<T>) -> Result<T> {
        let mut c = self.cached.lock();
        let _lock = FileLock::take(&self.lock);
        self.refresh(&mut c)?;
        let mut next = (*c.0).clone();
        let out = f(&mut next)?;
        if next != *c.0 {
            fsx::write_json(&self.path, &next)?;
            *c = (Arc::new(next), stamp(&self.path));
        }
        Ok(out)
    }

    fn refresh(&self, c: &mut (Arc<AccountsFile>, Stamp)) -> Result<()> {
        let now = stamp(&self.path);
        if now == c.1 {
            return Ok(());
        }
        let file = match fsx::read_json_opt::<AccountsFile>(&self.path) {
            Ok(f) => f.unwrap_or_default(),
            Err(e) if e.code == ErrorCode::Corrupt => {
                tracing::error!("accounts.json is unreadable, setting it aside: {e}");
                fsx::rename_retry(&self.path, &self.path.with_extension("json.broken"))?;
                AccountsFile::default()
            }
            Err(e) => return Err(e),
        };
        *c = (Arc::new(file), stamp(&self.path));
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn sample(id: &str, name: &str, kind: AccountKind) -> Record {
    Record {
        id: id.into(),
        kind,
        name: name.into(),
        added_at: 1,
        last_used: None,
        token_expires_at: None,
        volatile: false,
        problem: None,
        skin: None,
        capes: vec![],
        skin_instances: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_id_and_name() {
        let mut f = AccountsFile::default();
        f.upsert(sample("b50ad385-829d-3141-a216-7e7d7539ba7f", "Notch", AccountKind::Offline));
        f.upsert(sample("11111111-1111-4111-8111-111111111111", "notch", AccountKind::Microsoft));
        f.upsert(sample("22222222-2222-4222-8222-222222222222", "Alex", AccountKind::Microsoft));
        assert_eq!(f.find("B50AD385829D3141A2167E7D7539BA7F").unwrap().name, "Notch");
        assert_eq!(f.find("notch").unwrap().kind, AccountKind::Microsoft, "an exact name wins");
        assert_eq!(f.find("NOTCH").unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(f.find("alex").unwrap().name, "Alex");
        assert_eq!(f.find("nobody").unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn follows_other_processes_and_survives_damage() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (Records::new(dir.path()), Records::new(dir.path()));
        a.update(|f| {
            f.upsert(sample("x", "One", AccountKind::Offline));
            Ok(())
        })
        .unwrap();
        assert_eq!(b.get().unwrap().accounts.len(), 1);
        b.update(|f| {
            f.upsert(sample("y", "Two", AccountKind::Offline));
            Ok(())
        })
        .unwrap();
        assert_eq!(a.get().unwrap().accounts.len(), 2);
        std::fs::write(dir.path().join("accounts.json"), "{").unwrap();
        assert!(a.get().unwrap().accounts.is_empty());
        assert!(dir.path().join("accounts.json.broken").exists());
    }
}
