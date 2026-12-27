//! Files that only a person may download: the browser fetches them, Pumice notices and goes on.

use crate::curseforge::murmur2;
use crate::install::Pick;
use crate::model::*;
use crate::resolve::{self, InstallItem};
use crate::source;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use std::time::{Duration, Instant};

/// How often the folder is looked at.
const EVERY: Duration = Duration::from_millis(1200);
/// People get distracted, but nobody expects this to go on for ever.
const FOR: Duration = Duration::from_secs(30 * 60);

/// A file to look for. Its name does not matter: browsers add numbers to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ManualFile {
    pub name: String,
    pub size: u64,
    pub sha1: Option<String>,
    pub fingerprint: Option<u32>,
}

impl ManualFile {
    /// None when nothing would tell the right file from another one.
    pub fn of(v: &Version) -> Option<Self> {
        let f = v.primary()?;
        let certain = f.size > 0 && (f.sha1.is_some() || f.fingerprint.is_some());
        certain.then(|| Self { name: f.name.clone(), size: f.size, sha1: f.sha1.clone(), fingerprint: f.fingerprint })
    }

    fn is(&self, disk: &Path) -> bool {
        match (&self.sha1, self.fingerprint) {
            (Some(h), _) => sha1_file(disk).is_ok_and(|(x, _)| x.eq_ignore_ascii_case(h)),
            (None, Some(p)) => std::fs::read(disk).is_ok_and(|b| murmur2(&b) == p),
            _ => false,
        }
    }
}

pub fn folder() -> Result<PathBuf> {
    directories::UserDirs::new().and_then(|d| d.download_dir().map(Path::to_path_buf)).ctx("The Downloads folder was not found")
}

/// Files in the folder that are one of the wanted ones, by position. Only those of the right size are read.
pub fn look(dir: &Path, want: &[ManualFile]) -> Result<Vec<(usize, PathBuf)>> {
    let mut out: Vec<(usize, PathBuf)> = vec![];
    for e in std::fs::read_dir(dir).with_ctx(|| format!("Opening {}", dir.display()))?.flatten() {
        let Some(size) = e.metadata().ok().filter(|m| m.is_file()).map(|m| m.len()) else { continue };
        for (i, w) in want.iter().enumerate() {
            if w.size == size && !out.iter().any(|(n, _)| *n == i) && w.is(&e.path()) {
                out.push((i, e.path()));
            }
        }
    }
    Ok(out)
}

/// The time between two looks at the folder.
pub async fn pause() {
    tokio::time::sleep(EVERY).await;
}

/// Wait until something in the folder has the size of a wanted file and is one.
pub async fn wait(dir: &Path, want: &[ManualFile], task: &TaskCtx) -> Result<Vec<(usize, PathBuf)>> {
    let began = Instant::now();
    loop {
        task.check()?;
        let (d, w) = (dir.to_path_buf(), want.to_vec());
        let found = fsx::blocking(move || look(&d, &w)).await?;
        if !found.is_empty() {
            return Ok(found);
        }
        if began.elapsed() > FOR {
            return Err(Error::not_found("The file did not appear in the Downloads folder")
                .key("error.content.notDownloaded")
                .hint("Download it from its page, or drop it on the instance."));
        }
        tokio::select! {
            _ = pause() => {}
            _ = task.cancelled() => return Err(Error::cancelled()),
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AwaitDownloadParams {
    pub instance: String,
    /// What to install once the files are there, as for `content.install`.
    pub items: Vec<InstallItem>,
    /// The versions that have to come through the browser.
    pub files: Vec<Pick>,
    /// Folder to look in. Defaults to the Downloads folder.
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

pub fn await_download(ctx: &Ctx, p: AwaitDownloadParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    let dir = p.folder.map_or_else(folder, Ok)?;
    if p.files.is_empty() || p.items.is_empty() {
        return Err(Error::invalid("Nothing to wait for"));
    }
    let title = text!("task.content.await", "Waiting for your download");
    Ok(ctx.tasks.spawn(ctx, TaskSpec::new("content.awaitDownload", title).subject(&inst.id), move |ctx, task| async move {
        let files = collect(&ctx, &p.files, &dir, &task).await?;
        // Nothing sweeps the store while the files in it belong to nobody yet.
        let _hold = ctx.store.hold().await;
        let c = ctx.clone();
        fsx::blocking(move || files.iter().try_for_each(|p| c.store.put_file(p).map(|_| ()))).await?;
        // The waiting ends at once when Pumice is closed. The change itself is a task that does not.
        let title = text!("task.content.install", "Installing content in {name}", name = inst.name);
        let spec = TaskSpec::new("content.install", title).subject(&inst.id);
        let work =
            ctx.tasks.spawn(&ctx, spec, move |ctx, task| async move { resolve::run(&ctx, &inst, &p.items, false, false, &task).await });
        ctx.tasks.wait_ok(&work.id).await
    }))
}

/// Wait for every file, in whatever order they arrive, and tell where they are.
async fn collect(ctx: &Ctx, picks: &[Pick], dir: &Path, task: &TaskCtx) -> Result<Vec<PathBuf>> {
    let mut want: Vec<ManualFile> = vec![];
    for p in picks {
        let found = source::get(ctx, &p.provider)?.exact(ctx, &[(p.project_id.clone(), p.version_id.clone())]).await?;
        let v = found.into_iter().next().ctx("This version does not exist any more")?;
        want.push(ManualFile::of(&v).ok_or_else(|| {
            Error::unsupported(format!("Nothing tells which file {} is", v.name)).hint("Drop the downloaded file on the instance.")
        })?);
    }
    want.retain(|w| !w.sha1.as_deref().is_some_and(|h| ctx.store.has(h)));
    let mut files = vec![];
    while !want.is_empty() {
        let names = want.iter().map(|w| w.name.clone()).collect::<Vec<_>>().join(", ");
        task.stage(text!("task.content.awaitFile", "Download {name} in the browser", name = names));
        let found = wait(dir, &want, task).await?;
        files.extend(found.iter().map(|(_, p)| p.clone()));
        let got: Vec<usize> = found.into_iter().map(|(i, _)| i).collect();
        want = want.into_iter().enumerate().filter(|(i, _)| !got.contains(i)).map(|(_, w)| w).collect();
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_content_and_not_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let put = |n: &str, b: &[u8]| std::fs::write(dir.path().join(n), b).unwrap();
        put("mod (2).jar", b"the real one");
        put("mod.jar", b"the fake one");
        put("mod.jar.crdownload", b"the real");
        let sha1 = sha1_file(&dir.path().join("mod (2).jar")).unwrap().0;
        let want = |sha1: Option<String>, print| ManualFile { name: "mod.jar".into(), size: 12, sha1, fingerprint: print };
        let hit = |w: ManualFile| look(dir.path(), &[want(Some("0".repeat(40)), None), w]).unwrap();
        let real = vec![(1, dir.path().join("mod (2).jar"))];
        assert_eq!(hit(want(Some(sha1.to_uppercase()), None)), real);
        assert_eq!(hit(want(None, Some(murmur2(b"the real one")))), real);
        assert!(hit(want(None, None)).is_empty());
    }
}
