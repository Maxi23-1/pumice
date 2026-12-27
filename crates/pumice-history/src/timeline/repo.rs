//! What the timeline writes to disk.
//!
//! ```text
//! instances/<id>/timeline/
//!   state.json           current branch and the tip of each branch
//!   snapshots/<id>.json  one point in time: parent, reason, setup, and one list per folder
//!   trees/<sha1>.json    files of one top folder, named after the hash of the list itself
//!   index.json           cache of file hashes by size and time
//!   journal.json         only while files are being put back; finished on the next access
//!   bisect.json          only while a search over the history is open
//! ```
//!
//! File contents are objects of the shared store. A folder that did not change between two
//! snapshots is the same list, so a snapshot costs its own small file plus what is new.

use super::diff::Changes;
use crate::files::{FileRef, Tree, keep_bytes};
use pumice_base::content::ContentLock;
use pumice_base::instance::{GameKind, JavaChoice, Loader, Overrides, PackLink};
use pumice_base::prelude::*;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;

pub const MAIN: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    User,
    Automatic,
    Plugin,
}

/// The part of `instance.json` that decides how the game runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    #[serde(default)]
    pub game: GameKind,
    pub mc_version: String,
    #[serde(default)]
    pub loader: Option<Loader>,
    #[serde(default)]
    pub java: JavaChoice,
    #[serde(default)]
    pub overrides: Overrides,
    #[serde(default)]
    pub pack: Option<PackLink>,
}

impl Setup {
    pub fn of(i: &Instance) -> Self {
        // Which account plays is not part of what an instance is.
        let overrides = Overrides { account: None, ..i.overrides.clone() };
        Self {
            game: i.game,
            mc_version: i.mc_version.clone(),
            loader: i.loader.clone(),
            java: i.java.clone(),
            overrides,
            pack: i.pack.clone(),
        }
    }

    pub fn apply(&self, i: &mut Instance) {
        if (i.game, &i.mc_version, &i.loader) != (self.game, &self.mc_version, &self.loader) {
            // The next launch installs what is missing.
            i.state = pumice_base::instance::InstallState::NotInstalled;
        }
        let account = i.overrides.account.take();
        i.game = self.game;
        i.mc_version = self.mc_version.clone();
        i.loader = self.loader.clone();
        i.java = self.java.clone();
        i.overrides = Overrides { account, ..self.overrides.clone() };
        i.pack = self.pack.clone();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeResult {
    Running,
    /// Reached the menu or a world and ended normally.
    Worked,
    Crashed,
    /// Stopped before it was clear whether it works.
    Unclear,
}

/// How one run of the game on a snapshot went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub session: String,
    pub at: i64,
    pub result: OutcomeResult,
    pub startup_ms: Option<i64>,
    pub play_secs: u64,
    pub fps_avg: Option<f64>,
}

/// A point in the history, as saved.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub id: String,
    pub parent: Option<String>,
    pub branch: String,
    pub at: i64,
    pub reason: Text,
    pub author: Author,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    /// The older snapshot this one is a copy of, after a restore.
    #[serde(default)]
    pub restored_from: Option<String>,
    pub setup: Setup,
    /// Object with `content.json` at that moment.
    #[serde(default)]
    pub content: Option<String>,
    /// Folder to list of files.
    pub trees: BTreeMap<String, String>,
    pub files: u32,
    pub bytes: u64,
    /// Compared with the parent.
    pub changes: Changes,
    #[serde(default)]
    pub outcomes: Vec<Outcome>,
}

impl Snapshot {
    pub fn worked(&self) -> bool {
        self.outcomes.iter().any(|o| o.result == OutcomeResult::Worked)
    }
    pub fn worlds(&self) -> Vec<String> {
        self.trees.keys().filter_map(|k| k.strip_prefix("saves/").map(str::to_string)).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub tip: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub version: u32,
    pub branch: String,
    pub branches: BTreeMap<String, Branch>,
}

impl Default for State {
    fn default() -> Self {
        let main = Branch { tip: None, created_at: now_ms() };
        Self { version: 1, branch: MAIN.into(), branches: [(MAIN.to_string(), main)].into() }
    }
}

impl State {
    pub fn head(&self) -> Option<&str> {
        self.branches.get(&self.branch)?.tip.as_deref()
    }
    pub fn set_head(&mut self, id: Option<String>) {
        let b = self.branches.entry(self.branch.clone()).or_insert_with(|| Branch { tip: None, created_at: now_ms() });
        b.tip = id;
    }
}

pub struct Repo<'a> {
    pub ctx: &'a Ctx,
    pub id: &'a str,
    pub dir: PathBuf,
}

impl<'a> Repo<'a> {
    pub fn new(ctx: &'a Ctx, id: &'a str) -> Self {
        Self { ctx, id, dir: ctx.paths.instance(id).join("timeline") }
    }

    pub fn state(&self) -> Result<State> {
        let mut s: State = fsx::read_json_opt(&self.dir.join("state.json"))?.unwrap_or_default();
        if !s.branches.contains_key(&s.branch) {
            s.set_head(None);
        }
        Ok(s)
    }

    pub fn save_state(&self, s: &State) -> Result<()> {
        fsx::write_json(&self.dir.join("state.json"), s)
    }

    pub fn index_file(&self) -> PathBuf {
        self.dir.join("index.json")
    }

    fn file(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::invalid(format!("\"{id}\" is not a snapshot")));
        }
        Ok(self.dir.join("snapshots").join(format!("{id}.json")))
    }

    pub fn get(&self, id: &str) -> Result<Snapshot> {
        fsx::read_json_opt(&self.file(id)?)?.ok_or_else(|| Error::not_found("This point in the history does not exist any more"))
    }

    pub fn save(&self, s: &Snapshot) -> Result<()> {
        fsx::write_atomic(&self.file(&s.id)?, &serde_json::to_vec(s)?)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        fsx::remove_all(&self.file(id)?)
    }

    /// Sorts by time and is not taken.
    pub fn free_id(&self, at: i64) -> Result<String> {
        for n in at.. {
            let id = format!("{n:x}");
            if !self.file(&id)?.exists() {
                return Ok(id);
            }
        }
        Err(Error::internal("No free snapshot id"))
    }

    /// Every snapshot, oldest first. Unreadable ones are skipped and logged.
    pub fn all(&self) -> Result<Vec<Snapshot>> {
        let files: Vec<PathBuf> = match std::fs::read_dir(self.dir.join("snapshots")) {
            Ok(d) => d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e).ctx("Reading the history"),
        };
        let mut out = vec![];
        for r in crate::files::parallel(&files, |f| fsx::read_json::<Snapshot>(f)) {
            match r {
                Ok(s) => out.push(s),
                Err(e) => tracing::warn!("skipping a snapshot: {e}"),
            }
        }
        out.sort_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Name a list of files after its own hash.
    pub fn encode(tree: &Tree) -> Result<(String, Vec<u8>)> {
        let bytes = serde_json::to_vec(tree)?;
        let hash = Sha1::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        Ok((hash, bytes))
    }

    pub fn tree_file(&self, hash: &str) -> PathBuf {
        self.dir.join("trees").join(format!("{hash}.json"))
    }

    pub fn put_tree(&self, hash: &str, bytes: &[u8]) -> Result<()> {
        let f = self.tree_file(hash);
        if f.exists() { Ok(()) } else { fsx::write_atomic(&f, bytes) }
    }

    pub fn tree(&self, hash: &str) -> Result<Tree> {
        fsx::read_json(&self.tree_file(hash)).ctx("The list of files of this snapshot is damaged")
    }

    /// Every file of a snapshot.
    pub fn files(&self, s: &Snapshot) -> Result<Tree> {
        let mut out = Tree::new();
        for h in s.trees.values() {
            out.append(&mut self.tree(h)?);
        }
        Ok(out)
    }

    pub fn lock_of(&self, s: &Snapshot) -> ContentLock {
        let read = |h: &String| serde_json::from_slice(&self.ctx.store.read(h).ok()?).ok();
        s.content.as_ref().and_then(read).unwrap_or_default()
    }

    /// Keep `content.json` as an object.
    pub fn keep_lock(&self) -> Result<Option<String>> {
        match std::fs::read(ContentLock::path(self.ctx, self.id)) {
            Ok(b) => Ok(Some(keep_bytes(self.ctx, &b)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).ctx("Reading content.json"),
        }
    }

    /// From `id` back to the first snapshot. Stops at a gap or a loop in damaged data.
    pub fn ancestors(&self, all: &[Snapshot], id: &str) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut at = Some(id.to_string());
        while let Some(s) = at.and_then(|i| all.iter().find(|s| s.id == i)) {
            if out.contains(&s.id) {
                break;
            }
            out.push(s.id.clone());
            at = s.parent.clone();
        }
        out
    }
}

/// The state of an instance at one moment, from disk or from a snapshot.
#[derive(Debug, Clone)]
pub struct Moment {
    pub files: Tree,
    pub lock: ContentLock,
    pub setup: Setup,
}

impl Moment {
    pub fn load(repo: &Repo, s: &Snapshot) -> Result<Self> {
        Ok(Self { files: repo.files(s)?, lock: repo.lock_of(s), setup: s.setup.clone() })
    }
    pub fn get(&self, path: &str) -> Option<&FileRef> {
        self.files.get(path)
    }
}
