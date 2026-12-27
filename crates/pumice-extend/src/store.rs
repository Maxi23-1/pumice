//! Installed plugins on disk.
//!
//! `plugins/state.json` says what is installed and approved, `plugins/packages/<id>/` holds the
//! files, `plugins/data/<id>/` what the plugin saved. Packages wait in `tmp/plugins/` between
//! `plugins.inspect` and `plugins.install`, named by their hash, so what gets installed is exactly
//! what was inspected.

use crate::check::Check;
use crate::manifest::{self, Manifest};
use crate::{index, package};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_ZIP: u64 = 24 * 1024 * 1024;
pub const MAX_UNPACKED: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "PluginSignatureState")]
pub enum SignatureState {
    /// Listed in the signed community index.
    Verified,
    /// Signed by its author, whom nobody vouches for.
    Author,
    #[default]
    Unsigned,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PluginSignature")]
pub struct SignatureInfo {
    pub state: SignatureState,
    /// Public key of the author. Updates must be signed with it too.
    pub key: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    pub enabled: bool,
    /// Hash of the installed files. Empty for linked folders.
    pub hash: String,
    /// Folder of a plugin under development.
    pub dev: Option<PathBuf>,
    pub approved: BTreeSet<String>,
    /// Permissions the user took back. They no longer count as missing.
    pub refused: BTreeSet<String>,
    pub signature: SignatureInfo,
    pub installed_at: i64,
    pub updated_at: i64,
    pub last_error: Option<String>,
    /// Reason the project withdrew the installed version.
    pub withdrawn: Option<String>,
}

impl Record {
    /// Permissions the manifest asks for and nobody decided about yet.
    pub fn missing(&self, m: &Manifest) -> Vec<String> {
        m.permissions.ids().into_iter().filter(|p| !self.approved.contains(p) && !self.refused.contains(p)).collect()
    }

    pub fn active(&self, m: &Manifest) -> bool {
        self.enabled && self.withdrawn.is_none() && self.missing(m).is_empty()
    }
}

pub type State = BTreeMap<String, Record>;

#[derive(Default)]
pub struct Store(Mutex<Option<State>>);

fn state_file(ctx: &Ctx) -> PathBuf {
    ctx.paths.plugins().join("state.json")
}

pub fn data_dir(ctx: &Ctx, id: &str) -> PathBuf {
    ctx.paths.plugins().join("data").join(id)
}

fn package_dir(ctx: &Ctx, id: &str) -> PathBuf {
    ctx.paths.plugins().join("packages").join(id)
}

/// Look at the state, loading it on first use.
pub fn state<T>(ctx: &Ctx, f: impl FnOnce(&State) -> T) -> Result<T> {
    let store = ctx.ext::<Store>();
    let mut guard = store.0.lock();
    if guard.is_none() {
        *guard = Some(fsx::read_json_opt(&state_file(ctx)).ctx("The list of plugins is damaged")?.unwrap_or_default());
    }
    Ok(f(guard.get_or_insert_default()))
}

/// Change the state and save it. Nothing changes when `f` or the disk fails.
pub fn change<T>(ctx: &Ctx, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
    let mut next = state(ctx, State::clone)?;
    let store = ctx.ext::<Store>();
    let mut guard = store.0.lock();
    if let Some(s) = guard.as_ref() {
        next.clone_from(s);
    }
    let out = f(&mut next)?;
    fsx::write_json(&state_file(ctx), &next)?;
    *guard = Some(next);
    drop(guard);
    ctx.ext::<crate::plugins::Plugins>().forget_activations();
    ctx.events.emit(Event::PluginsChanged);
    Ok(out)
}

pub fn record(ctx: &Ctx, id: &str) -> Result<Record> {
    state(ctx, |s| s.get(id).cloned())?.ok_or_else(|| Error::not_found(format!("There is no plugin called \"{id}\"")))
}

pub fn dir_of(ctx: &Ctx, id: &str, r: &Record) -> PathBuf {
    r.dev.clone().unwrap_or_else(|| package_dir(ctx, id))
}

pub fn read_manifest(dir: &Path) -> Result<(Manifest, Check)> {
    let v: Value = fsx::read_json(&dir.join("plugin.json"))?;
    accept(manifest::validate(&v, &|f| dir.join(f).is_file()))
}

fn accept((m, mut check): (Option<Manifest>, Check)) -> Result<(Manifest, Check)> {
    match m {
        Some(m) => Ok((m, check)),
        None => {
            std::mem::take(&mut check).into_result("plugin.json has a problem")?;
            Err(Error::invalid("plugin.json has a problem"))
        }
    }
}

/// Manifest and folder of an installed plugin.
pub fn installed(ctx: &Ctx, id: &str, r: &Record) -> Result<(Manifest, PathBuf)> {
    let dir = dir_of(ctx, id, r);
    let (m, _) = read_manifest(&dir)?;
    if m.id != id {
        return Err(Error::corrupt(format!("The folder of \"{id}\" holds another plugin, \"{}\"", m.id)));
    }
    Ok((m, dir))
}

/// Files changed after the installation were not approved by anyone.
pub fn check_intact(r: &Record, dir: &Path) -> Result<()> {
    if r.dev.is_none() && package::hash_tree(dir)? != r.hash {
        return Err(Error::corrupt("The files of the plugin were changed").hint("Install it again."));
    }
    Ok(())
}

/// Theme files of active plugins, with the id of their plugin.
pub fn contributed_themes(ctx: &Ctx) -> Vec<(String, PathBuf)> {
    active(ctx)
        .into_iter()
        .flat_map(|(m, dir)| m.contributes.themes.iter().map(|t| (m.id.clone(), dir.join(t))).collect::<Vec<_>>())
        .collect()
}

/// Every plugin that may run now.
pub fn active(ctx: &Ctx) -> Vec<(Manifest, PathBuf)> {
    if ctx.ext::<crate::plugins::Plugins>().is_off() {
        return vec![];
    }
    let records: Vec<(String, Record)> =
        state(ctx, |s| s.iter().filter(|(_, r)| r.enabled).map(|(i, r)| (i.clone(), r.clone())).collect()).unwrap_or_default();
    records.into_iter().filter_map(|(id, r)| installed(ctx, &id, &r).ok().filter(|(m, _)| r.active(m))).collect()
}

// ---- packages ---------------------------------------------------------------------------------

/// A package that was read and checked but not installed.
pub struct Candidate {
    pub manifest: Manifest,
    pub check: Check,
    pub files: Vec<(String, Vec<u8>)>,
    pub signature: SignatureInfo,
}

pub fn open(bytes: Vec<u8>, signature: SignatureInfo) -> Result<Candidate> {
    let files = package::unzip_all(bytes, MAX_UNPACKED)?;
    let (_, json) = files.iter().find(|(n, _)| n == "plugin.json").ctx("This is not a Pumice plugin: it has no plugin.json")?;
    let text = json.strip_prefix(b"\xef\xbb\xbf").unwrap_or(json);
    let v: Value = serde_json::from_slice(text).ctx("Reading plugin.json")?;
    let (manifest, check) = accept(manifest::validate(&v, &|f| files.iter().any(|(n, _)| n == f)))?;
    Ok(Candidate { manifest, check, files, signature })
}

/// Signature of a package file on disk: `<file>.minisig` next to it, made with the key that the
/// manifest names. A signature that does not match is an error, not a missing signature.
pub fn local_signature(path: &Path, bytes: &[u8], m: &Manifest) -> Result<SignatureInfo> {
    let mut sig = path.as_os_str().to_os_string();
    sig.push(".minisig");
    let (Some(key), Ok(sig)) = (&m.public_key, std::fs::read_to_string(sig)) else { return Ok(SignatureInfo::default()) };
    index::verify(bytes, &sig, key)?;
    Ok(SignatureInfo { state: SignatureState::Author, key: Some(key.clone()) })
}

fn staged(ctx: &Ctx, sha: &str) -> Result<PathBuf> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::invalid("This is not the hash of an inspected plugin"));
    }
    Ok(ctx.paths.tmp().join("plugins").join(sha.to_ascii_lowercase()))
}

/// Keep a package for the installation that may follow. Returns its hash.
pub fn stage(ctx: &Ctx, bytes: &[u8], signature: &SignatureInfo) -> Result<String> {
    let dir = ctx.paths.tmp().join("plugins");
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if fsx::mtime_ms(&e.path()).is_some_and(|t| now_ms() - t > 86_400_000) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let sha = package::sha256(bytes);
    let path = staged(ctx, &sha)?;
    fsx::write_atomic(&path, bytes)?;
    fsx::write_json(&path.with_extension("json"), signature)?;
    Ok(sha)
}

pub fn unstage(ctx: &Ctx, sha: &str) -> Result<Candidate> {
    let path = staged(ctx, sha)?;
    let bytes = std::fs::read(&path)
        .map_err(|_| Error::not_found("This plugin was not inspected, or too long ago").hint("Open the file again."))?;
    if !package::sha256(&bytes).eq_ignore_ascii_case(sha) {
        return Err(Error::corrupt("The plugin file was changed while it waited to be installed"));
    }
    let c = open(bytes, fsx::read_json(&path.with_extension("json"))?)?;
    let _ = std::fs::remove_file(path.with_extension("json"));
    let _ = std::fs::remove_file(path);
    Ok(c)
}

/// An author who signs once must keep signing: otherwise anybody could publish an "update".
pub fn check_author(old: &Record, new: &SignatureInfo) -> Result<()> {
    match &old.signature.key {
        Some(k) if new.key.as_ref() != Some(k) => Err(Error::denied("This version is not signed by the author of the installed plugin")
            .hint("If you trust it, uninstall the plugin first and install it again.")),
        _ => Ok(()),
    }
}

/// Put the files in place, replacing an older version, and return their hash. The plugin must not
/// be running.
pub fn put_files(ctx: &Ctx, c: &Candidate) -> Result<String> {
    let id = &c.manifest.id;
    let dir = package_dir(ctx, id);
    let (new, old) = (dir.with_file_name(format!(".new-{id}")), dir.with_file_name(format!(".old-{id}")));
    fsx::remove_all(&new)?;
    fsx::remove_all(&old)?;
    for (name, bytes) in &c.files {
        let p = fsx::safe_join(&new, name)?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&p, bytes).with_ctx(|| format!("Writing {name}"))?;
    }
    let hash = package::hash_tree(&new)?;
    if dir.exists() {
        fsx::rename_retry(&dir, &old)?;
    }
    if let Err(e) = fsx::rename_retry(&new, &dir) {
        // Better the old version than none.
        let _ = fsx::rename_retry(&old, &dir);
        return Err(e.into());
    }
    let _ = fsx::remove_all(&old);
    Ok(hash)
}

pub fn remove(ctx: &Ctx, id: &str, r: &Record, keep_data: bool) -> Result<()> {
    if r.dev.is_none() {
        fsx::trash_or_remove(&package_dir(ctx, id))?;
    }
    if !keep_data {
        fsx::trash_or_remove(&data_dir(ctx, id))?;
    }
    change(ctx, |s| {
        s.remove(id);
        Ok(())
    })
}
