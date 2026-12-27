//! Getting every file of a pack into the object store, checked, before an instance is touched.

use crate::hosts;
use crate::merge::{BaseFile, name_key};
use crate::model::*;
use crate::privacy;
use crate::source::Opened;
use crate::util::{TmpDir, adopt, content_kind, matches_any, split_disabled};
use futures_util::StreamExt;
use pumice_base::content::{ContentKind, Origin};
use pumice_base::net::{Download, Hash, hash_file};
use pumice_base::prelude::*;
use pumice_base::zipx;
use pumice_content::{modfile, source as catalogue};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A file of the pack that is in the store.
#[derive(Debug, Clone)]
pub struct StagedFile {
    pub base: BaseFile,
    pub sha512: Option<String>,
    pub origin: Option<Origin>,
}

/// A file the player has to fetch by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManualFile {
    /// Where it goes. Empty when even the name is unknown.
    pub path: String,
    pub name: String,
    pub reason: BlockReason,
    /// Page to download it from.
    pub page_url: Option<String>,
    pub size: Option<u64>,
    pub sha1: Option<String>,
    pub origin: Option<Origin>,
    #[serde(default)]
    pub keys: Vec<String>,
}

#[derive(Default)]
pub struct Staged {
    pub files: BTreeMap<String, StagedFile>,
    pub manual: Vec<ManualFile>,
    /// Keys of the optional files that were not wanted.
    pub skipped: Vec<String>,
}

#[derive(Default)]
pub struct Choice {
    /// Optional files to install, by path. `None` takes all but the ones refused before.
    pub optional: Option<Vec<String>>,
    pub refused: Vec<String>,
    /// Hosts outside the usual list that the player agreed to.
    pub hosts: Vec<String>,
}

fn file_keys(f: &PackFile) -> Vec<String> {
    let mut k = f.keys.clone();
    k.extend(name_key(&f.path));
    k
}

fn wanted(f: &PackFile, c: &Choice) -> bool {
    !f.optional
        || match &c.optional {
            Some(list) => matches_any(list, &f.path) || f.keys.iter().any(|k| list.contains(k)),
            None => !file_keys(f).iter().any(|k| c.refused.contains(k)),
        }
}

pub async fn stage(ctx: &Ctx, opened: &Opened, choice: &Choice, task: &TaskCtx) -> Result<Staged> {
    let pack = &opened.pack;
    let mut out = Staged::default();
    let c = ctx.clone();
    let tmp = Arc::new(fsx::blocking(move || TmpDir::new(&c)).await?);
    // What each wanted file is and where its bytes will be.
    let mut ready: Vec<(&PackFile, PathBuf)> = vec![];
    let mut direct: Vec<Download> = vec![];
    let mut lookups = vec![];
    let mut unknown: Vec<String> = vec![];
    for (n, f) in pack.files.iter().enumerate() {
        if !wanted(f, choice) {
            out.skipped.extend(file_keys(f));
            continue;
        }
        let in_store = f.sha1.as_ref().is_some_and(|h| ctx.store.has(h));
        if let (Some(b), false) = (&f.blocked, in_store && !f.path.is_empty()) {
            out.manual.push(ManualFile {
                path: f.path.clone(),
                name: f.name.clone(),
                reason: b.reason,
                page_url: b.page.clone(),
                size: f.size,
                sha1: f.sha1.clone(),
                origin: f.origin.clone(),
                keys: f.keys.clone(),
            });
            continue;
        }
        if f.inline.is_some() || f.embedded.is_some() {
            continue;
        }
        let dest = f.sha1.as_ref().map_or_else(|| tmp.path().join(format!("d{n}")), |h| ctx.store.path(h));
        ready.push((f, dest.clone()));
        if in_store {
            continue;
        }
        if f.version.is_some() {
            lookups.push((f.clone(), dest));
            continue;
        }
        match hosts::allowed(&f.urls, &choice.hosts) {
            Ok(urls) => {
                let hash = f.sha1.clone().map(Hash::Sha1).or_else(|| f.sha512.clone().map(Hash::Sha512));
                let hash = hash.ok_or_else(|| Error::denied(format!("{} has no checksum, so it cannot be verified", f.path)))?;
                direct.push(Download { urls, dest, size: f.size, hash: Some(hash), executable: false });
            }
            Err(h) => unknown.extend(h),
        }
    }
    if !unknown.is_empty() {
        unknown.sort();
        unknown.dedup();
        return Err(Error::denied(format!("The pack downloads files from {}, which is not a known source of mods", unknown.join(", ")))
            .key("error.packs.unknownHosts")
            .hint("Only go on if you trust whoever made the pack.")
            .details(json!({ "unknownHosts": unknown })));
    }

    task.stage(text!("task.packs.download", "Downloading mods"));
    // CurseForge needs one question per file to tell the real address.
    let mut asks = futures_util::stream::iter(lookups).map(|(f, dest)| async move { prepare(ctx, &f, dest).await }).buffer_unordered(12);
    while let Some(d) = asks.next().await {
        task.check()?;
        direct.push(d?);
    }
    let fresh: Vec<PathBuf> = direct.iter().map(|d| d.dest.clone()).collect();
    ctx.net.fetch_all(direct, &task.phase(0.0, 0.85)).await?;
    task.check()?;

    task.stage(text!("task.packs.unpack", "Unpacking the pack"));
    let work: Vec<(PackFile, PathBuf, bool)> = ready
        .into_iter()
        .map(|(f, p)| {
            let new = fresh.contains(&p);
            (PackFile { version: None, ..f.clone() }, p, new)
        })
        .collect();
    let extra: Vec<PackFile> =
        pack.files.iter().filter(|f| wanted(f, choice) && (f.inline.is_some() || f.embedded.is_some())).cloned().collect();
    let (archive, layers, exclude) = (opened.archive.clone(), pack.layers.clone(), pack.exclude.clone());
    let (c, t, tm) = (ctx.clone(), task.clone(), tmp.clone());
    out.files = fsx::blocking(move || {
        let mut files = Files::default();
        for (f, disk, new) in work {
            t.check()?;
            // SHA-1 names the object, SHA-512 is what cannot be forged.
            if let (true, Some(want)) = (new, &f.sha512)
                && !hash_file(&disk, &Hash::Sha512(String::new()))?.eq_ignore_ascii_case(want)
            {
                let _ = std::fs::remove_file(&disk);
                return Err(Error::corrupt(format!("{} does not match its checksum", f.path)));
            }
            let (sha1, size) = match &f.sha1 {
                Some(h) => (h.clone(), std::fs::metadata(&disk)?.len()),
                None => adopt(&c, &disk)?,
            };
            files.insert(&f.path, f.enabled, sha1, size, Some(&f));
        }
        if let Some(a) = &archive {
            let mut zip = zipx::open(a)?;
            unpack(&c, &mut zip, &layers, &exclude, tm.path(), &mut files, &t)?;
            for f in extra.iter().filter(|f| f.inline.is_none()) {
                let entry = f.embedded.as_deref().unwrap_or_default();
                let bytes =
                    extract_one(&mut zip, entry, &tm.path().join("entry"))?.with_ctx(|| format!("{} is missing from the pack", f.path))?;
                let (sha1, size) = adopt(&c, &bytes)?;
                verify(f, &sha1)?;
                files.insert(&f.path, f.enabled, sha1, size, Some(f));
            }
        } else if let Some(f) = extra.iter().find(|f| f.inline.is_none()) {
            return Err(Error::corrupt(format!("{} is missing from the pack", f.path)));
        }
        for f in &extra {
            if let Some(b) = &f.inline {
                let sha1 = c.store.put_bytes(b)?;
                verify(f, &sha1)?;
                files.insert(&f.path, f.enabled, sha1, b.len() as u64, Some(f));
            }
        }
        name_mods(&c, &mut files.map);
        Ok(files.map)
    })
    .await?;
    task.finish_phase();
    Ok(out)
}

async fn prepare(ctx: &Ctx, f: &PackFile, dest: PathBuf) -> Result<Download> {
    let v = f.version.as_ref().ctx("The file was not looked up")?;
    let s = catalogue::get(ctx, &v.provider)?;
    let mut d = s.prepare(ctx, v).await?;
    catalogue::check_hosts(&d, &s.download_hosts())?;
    // The pack's own checksum counts, not the one the catalogue gives today.
    if let Some(h) = &f.sha1 {
        d.hash = Some(Hash::Sha1(h.clone()));
    }
    if d.hash.is_none() {
        return Err(Error::denied(format!("{} has no checksum, so it cannot be verified", f.path)));
    }
    d.dest = dest;
    Ok(d)
}

fn verify(f: &PackFile, sha1: &str) -> Result<()> {
    if f.sha1.as_ref().is_some_and(|w| w != sha1) {
        return Err(Error::corrupt(format!("{} does not match its checksum", f.path)));
    }
    Ok(())
}

/// One entry to a file, whatever its size.
fn extract_one(zip: &mut zipx::FileArchive, name: &str, to: &Path) -> Result<Option<PathBuf>> {
    let mut e = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut f = std::fs::File::create(to)?;
    // The declared size was checked when the pack was opened; do not trust it to be true.
    let limit = e.size();
    let n = std::io::copy(&mut std::io::Read::take(&mut e, limit + 1), &mut f)?;
    if n > limit {
        return Err(Error::corrupt("The archive lies about the size of its files"));
    }
    Ok(Some(to.to_path_buf()))
}

/// The files of a pack by path. `Config/a` and `config/a` are one file on Windows and macOS.
#[derive(Default)]
struct Files {
    map: BTreeMap<String, StagedFile>,
    folded: HashMap<String, String>,
}

impl Files {
    fn insert(&mut self, path: &str, enabled: bool, sha1: String, size: u64, f: Option<&PackFile>) {
        if cfg!(any(windows, target_os = "macos"))
            && let Some(twin) = self.folded.insert(path.to_lowercase(), path.to_string())
        {
            self.map.remove(&twin);
        }
        let mut keys = f.map(|f| f.keys.clone()).unwrap_or_default();
        let content = content_kind(path).is_some();
        if content {
            keys.extend(name_key(path));
        }
        self.map.insert(
            path.to_string(),
            StagedFile {
                base: BaseFile { sha1, size, enabled, content, keys },
                sha512: f.and_then(|f| f.sha512.clone()),
                origin: f.and_then(|f| f.origin.clone()),
            },
        );
    }
}

/// Put the folders of the archive that go over the game folder into the store, in order.
fn unpack(
    ctx: &Ctx,
    zip: &mut zipx::FileArchive,
    layers: &[String],
    exclude: &[String],
    tmp: &Path,
    files: &mut Files,
    t: &TaskCtx,
) -> Result<()> {
    for (n, layer) in layers.iter().enumerate() {
        let dir = tmp.join(format!("layer{n}"));
        let keep = |rel: &str| {
            !matches_any(exclude, rel) && !rel.starts_with("__MACOSX/") && !rel.ends_with(".DS_Store") && !privacy::is_credential(rel)
        };
        for rel in zipx::extract_prefix(zip, layer, &dir, keep)? {
            t.check()?;
            let path = crate::util::clean_path(&rel)?;
            let (sha1, size) = adopt(ctx, &fsx::safe_join(&dir, &rel)?)?;
            let (path, on) = split_disabled(&path);
            files.insert(&path, on, sha1, size, None);
        }
    }
    Ok(())
}

/// What a version of a pack consists of, without downloading its mods. This is the base of a merge
/// for an instance that was imported together with its link to a pack.
pub async fn outline(ctx: &Ctx, opened: &Opened) -> Result<BTreeMap<String, BaseFile>> {
    let (c, archive, pack) = (ctx.clone(), opened.archive.clone(), opened.pack.clone());
    fsx::blocking(move || {
        let mut files = Files::default();
        for f in pack.files.iter().filter(|f| !f.path.is_empty()) {
            if let Some(sha1) = &f.sha1 {
                files.insert(&f.path, f.enabled, sha1.clone(), f.size.unwrap_or(0), Some(f));
            }
        }
        if let Some(a) = archive {
            let tmp = TmpDir::new(&c)?;
            unpack(&c, &mut zipx::open(&a)?, &pack.layers, &pack.exclude, tmp.path(), &mut files, &TaskCtx::silent())?;
        }
        Ok(files.map.into_iter().map(|(p, f)| (p, f.base)).collect())
    })
    .await
}

/// Add the id each mod gives itself, which is how two catalogues' copies of it are matched.
fn name_mods(ctx: &Ctx, files: &mut BTreeMap<String, StagedFile>) {
    let mut jars: Vec<(&String, &mut StagedFile)> = files.iter_mut().filter(|(p, _)| content_kind(p) == Some(ContentKind::Mod)).collect();
    let paths: Vec<PathBuf> = jars.iter().map(|(_, f)| ctx.store.path(&f.base.sha1)).collect();
    let ids = par_map(&paths, |p| modfile::inspect(p).ok().and_then(|m| m.primary(None).map(|m| m.id.clone())));
    for ((_, f), id) in jars.iter_mut().zip(ids) {
        f.base.keys.extend(id.map(|id| format!("mod:{id}")));
    }
}

/// Run `f` over a list with a few threads, keeping the order.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(items.len());
    let out = parking_lot::Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(x) = items.get(i) else { break };
                    let r = f(x);
                    out.lock().push((i, r));
                }
            });
        }
    });
    let mut v = out.into_inner();
    v.sort_by_key(|(i, _)| *i);
    v.into_iter().map(|(_, r)| r).collect()
}
