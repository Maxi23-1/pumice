//! Copies of a server: its worlds, settings, plugins and mods, without what can be downloaded again.

use crate::live::{self, Live};
use crate::model::{Server, ServerPhase, Software};
use crate::process;
use crate::{software, store};
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use pumice_base::zipx;
use std::time::Duration;

const SAVE_LIMIT: Duration = Duration::from_secs(60);
const STAGING: &str = ".pumice-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HostBackupReason {
    Manual,
    Scheduled,
    /// The server was stopped after somebody played.
    Stopped,
    BeforeUpdate,
    /// What was there before another backup was restored.
    BeforeRestore,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HostBackup {
    pub id: String,
    pub server: String,
    pub created_at: i64,
    pub reason: HostBackupReason,
    /// Backups with a name are never removed automatically.
    pub label: Option<String>,
    /// Bytes on disk.
    pub size: u64,
    pub software: Software,
    pub mc_version: String,
    /// Files that could not be read, for example because a plugin holds them open.
    #[serde(default)]
    pub skipped: Vec<String>,
    /// A plain folder instead of a zip file.
    #[serde(default)]
    pub folder: bool,
}

pub fn dir(ctx: &App, server: &str) -> PathBuf {
    // The dot keeps it apart from the backups of an instance with the same name.
    ctx.paths.backups().join(".servers").join(server)
}

/// Whether a file or folder at the top of the server belongs into a backup.
fn in_scope(name: &str) -> bool {
    const LEFT_OUT: &[&str] = &[
        "libraries",
        "versions",
        "cache",
        "bundler",
        "logs",
        "crash-reports",
        "debug",
        "run.json",
        "server.json",
        ".fabric",
        ".mixin.out",
    ];
    let lower = name.to_ascii_lowercase();
    !LEFT_OUT.contains(&lower.as_str())
        && !lower.ends_with(".jar")
        && !lower.ends_with(".jar.new")
        && !lower.starts_with(STAGING)
        && !lower.starts_with("hs_err_pid")
}

fn top_level(dir: &Path) -> Result<Vec<String>> {
    Ok(std::fs::read_dir(dir)?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| in_scope(n)).collect())
}

fn new_id(dir: &Path) -> String {
    let base = pumice_base::chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.json")).exists() || dir.join(&id).exists() {
        id = format!("{base}_{n}");
        n += 1;
    }
    id
}

pub fn list(ctx: &App, server: &str) -> Vec<HostBackup> {
    let dir = dir(ctx, server);
    let mut out: Vec<HostBackup> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| fsx::read_json::<HostBackup>(&e.path()).ok())
        .filter(|b| data(&dir, b).exists())
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse((b.created_at, b.id.clone())));
    out
}

fn data(dir: &Path, b: &HostBackup) -> PathBuf {
    if b.folder { dir.join(&b.id) } else { dir.join(format!("{}.zip", b.id)) }
}

fn find(ctx: &App, server: &str, id: &str) -> Result<HostBackup> {
    list(ctx, server).into_iter().find(|b| b.id == id).ok_or_else(|| Error::not_found("This backup does not exist any more"))
}

/// To the trash, or for good when `permanent`.
pub fn delete(ctx: &App, server: &str, id: &str, permanent: bool) -> Result<()> {
    let b = find(ctx, server, id)?;
    let dir = dir(ctx, server);
    fsx::dispose(&data(&dir, &b), permanent)?;
    fsx::remove_all(&dir.join(format!("{id}.json")))
}

pub fn set_label(ctx: &App, server: &str, id: &str, label: Option<String>) -> Result<HostBackup> {
    let mut b = find(ctx, server, id)?;
    b.label = clean(label);
    fsx::write_json(&dir(ctx, server).join(format!("{id}.json")), &b)?;
    Ok(b)
}

fn clean(label: Option<String>) -> Option<String> {
    label.map(|l| l.trim().chars().take(100).collect::<String>()).filter(|l| !l.is_empty())
}

/// Remove the oldest automatic backups. The ones made by hand and the named ones stay.
fn retain(ctx: &App, server: &str, keep: u32) {
    if keep == 0 {
        return;
    }
    let old = list(ctx, server).into_iter().filter(|b| b.reason != HostBackupReason::Manual && b.label.is_none()).skip(keep as usize);
    for b in old {
        let dir = dir(ctx, server);
        // Not to the trash: that would fill it with a server a day.
        if let Err(e) = fsx::remove_all(&data(&dir, &b)).and_then(|()| fsx::remove_all(&dir.join(format!("{}.json", b.id)))) {
            tracing::warn!("an old backup could not be removed: {e}");
        }
    }
}

// ---------------------------------------------------------------- create

/// Tells the server to stop writing, and to go on when this is over, whatever happens.
struct Quiet(Option<Arc<Live>>);

impl Quiet {
    async fn ask(live: &Arc<Live>) -> Result<Self> {
        let mut saves = live.saves();
        saves.mark_unchanged();
        process::send(live, "save-off").await?;
        let quiet = Self(Some(live.clone()));
        let answered = process::send(live, "save-all flush").await?.is_some();
        // The remote console only answers when the work is done.
        if !answered && tokio::time::timeout(SAVE_LIMIT, saves.changed()).await.is_err() {
            return Err(Error::external("The server did not save its world in time").hint("Try again, or stop the server first."));
        }
        Ok(quiet)
    }

    async fn end(mut self) {
        if let Some(live) = self.0.take() {
            let _ = process::send(&live, "save-on").await;
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        if let Some(live) = self.0.take() {
            tokio::spawn(async move { process::send(&live, "save-on").await });
        }
    }
}

pub async fn create(ctx: &Ctx, s: &Server, reason: HostBackupReason, label: Option<String>, task: &TaskCtx) -> Result<HostBackup> {
    let live = live::of(ctx, &s.id);
    let quiet = match live.phase() {
        ServerPhase::Running => {
            task.stage(text!("hosting.stage.saving", "Saving the world"));
            Some(Quiet::ask(&live).await?)
        }
        ServerPhase::Starting | ServerPhase::Stopping => {
            return Err(Error::conflict("The server is starting or stopping").hint("Wait a moment and try again."));
        }
        _ => None,
    };
    task.stage(text!("hosting.stage.backup", "Copying the world and the settings"));
    let (c, t, server) = (ctx.clone(), task.clone(), s.clone());
    let made = fsx::blocking(move || zip(&c, &server, reason, clean(label), &t)).await;
    if let Some(q) = quiet {
        q.end().await;
    }
    let made = made?;
    live.set(ctx, |st| st.played = !st.players.is_empty());
    let (c, id, keep) = (ctx.clone(), s.id.clone(), s.backups.keep);
    fsx::blocking(move || {
        retain(&c, &id, keep);
        Ok(())
    })
    .await?;
    Ok(made)
}

fn zip(ctx: &App, s: &Server, reason: HostBackupReason, label: Option<String>, task: &TaskCtx) -> Result<HostBackup> {
    let from = store::dir(ctx, &s.id);
    let to = dir(ctx, &s.id);
    std::fs::create_dir_all(&to)?;
    let id = new_id(&to);
    let tmp = to.join(format!("{id}.zip.tmp"));
    let run = || -> Result<Vec<String>> {
        let mut files = vec![];
        let mut total = 0;
        for name in top_level(&from)? {
            for e in walkdir::WalkDir::new(from.join(&name)) {
                // Files come and go while the server runs.
                let Ok(e) = e else { continue };
                if e.file_type().is_file() && e.file_name() != "session.lock" {
                    total += e.metadata().map_or(0, |m| m.len());
                    files.push(e.into_path());
                }
            }
        }
        task.total(total, Unit::Bytes);
        let mut skipped = vec![];
        let mut out = zipx::Writer::create(&tmp)?;
        out.add_bytes("server.json", &serde_json::to_vec_pretty(s)?)?;
        for f in files {
            task.check()?;
            let Some(rel) = fsx::rel_str(&from, &f) else { continue };
            if !readable(&f) {
                if f.exists() {
                    skipped.push(rel);
                }
                continue;
            }
            task.advance(out.add_file(&rel, &f)?);
        }
        out.finish()?;
        Ok(skipped)
    };
    let skipped = run().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    let file = to.join(format!("{id}.zip"));
    fsx::rename_retry(&tmp, &file)?;
    let made = HostBackup {
        id: id.clone(),
        server: s.id.clone(),
        created_at: now_ms(),
        reason,
        label,
        size: std::fs::metadata(&file)?.len(),
        software: s.software,
        mc_version: s.mc_version.clone(),
        skipped,
        folder: false,
    };
    fsx::write_json(&to.join(format!("{id}.json")), &made)?;
    Ok(made)
}

/// Try both ends: Windows reports a locked part of a file only when it is read, and by then the
/// archive would hold half of it.
fn readable(f: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let test = || -> std::io::Result<()> {
        let mut f = std::fs::File::open(f)?;
        let mut b = [0];
        let _ = f.read(&mut b)?;
        if f.metadata()?.len() > 0 {
            f.seek(SeekFrom::End(-1))?;
            let _ = f.read(&mut b)?;
        }
        Ok(())
    };
    test().is_ok()
}

pub fn spawn(ctx: &Ctx, s: &Server, reason: HostBackupReason, label: Option<String>) -> Result<TaskInfo> {
    process::ensure_free(ctx, s)?;
    let spec = TaskSpec::new("hosting.files.backup", text!("hosting.task.backup", "Backing up {name}", name = s.name)).subject(&s.id);
    let s = s.clone();
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { create(&ctx, &s, reason, label, &t).await }))
}

/// After the server stopped by itself or by hand.
pub fn automatic(ctx: &Ctx, id: &str) -> Result<()> {
    spawn(ctx, &store::get(ctx, id)?, HostBackupReason::Stopped, None).map(|_| ())
}

/// Runs next to a server. Copies nothing when nobody played, because then nothing changed.
pub async fn schedule(ctx: Ctx, live: Arc<Live>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let started = {
            let s = live.state.lock();
            if s.phase != ServerPhase::Running || !s.played {
                continue;
            }
            s.started_at.unwrap_or(0)
        };
        let (c, id) = (ctx.clone(), live.id.clone());
        let look = fsx::blocking(move || {
            let last = list(&c, &id).first().map_or(0, |b| b.created_at);
            Ok((store::get(&c, &id)?, last))
        });
        let Ok((s, last)) = look.await else { continue };
        if due(s.backups.every_hours, last.max(started), now_ms())
            && let Err(e) = spawn(&ctx, &s, HostBackupReason::Scheduled, None)
        {
            tracing::info!("a scheduled backup has to wait: {e}");
        }
    }
}

pub fn due(every_hours: u32, last: i64, now: i64) -> bool {
    every_hours > 0 && now - last >= i64::from(every_hours) * 3_600_000
}

// ---------------------------------------------------------------- restore

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct HostRestored {
    pub restored: HostBackup,
    /// What was there before. Restore it to undo.
    pub previous: HostBackup,
}

pub async fn restore(ctx: &Ctx, server: &str, id: &str, task: &TaskCtx) -> Result<HostRestored> {
    let s = store::get(ctx, server)?;
    process::ensure_stopped(ctx, &s).await?;
    let b = find(ctx, server, id)?;
    task.stage(text!("hosting.stage.restore", "Putting the backup in place"));
    let (c, t) = (ctx.clone(), task.phase(0.0, 0.8));
    let (b2, s2) = (b.clone(), s.clone());
    let (old, previous) = fsx::blocking(move || swap(&c, &s2, &b2, &t)).await?;
    // A world from before an update needs the software from before the update.
    let now = store::update(ctx, server, |s| {
        s.content = old.content.clone();
    })?;
    if (now.software, &now.mc_version) != (old.software, &old.mc_version) {
        let dir = store::dir(ctx, server);
        let i = software::install(ctx, &dir, old.software, &old.mc_version, old.build.as_deref(), &task.phase(0.8, 1.0)).await?;
        store::update(ctx, server, |s| crate::create::apply_install(s, old.software, i))?;
    }
    let (c, id, keep) = (ctx.clone(), server.to_string(), s.backups.keep);
    fsx::blocking(move || {
        retain(&c, &id, keep);
        Ok(())
    })
    .await?;
    Ok(HostRestored { restored: b, previous })
}

/// Unpack next to the server first, then move folders: the time in which something can go wrong
/// is a few renames long, and those can be undone.
fn swap(ctx: &App, s: &Server, b: &HostBackup, task: &TaskCtx) -> Result<(Server, HostBackup)> {
    swap_with(ctx, s, b, task, &mut |from, to| fsx::rename_retry(from, to))
}

type Rename<'a> = &'a mut dyn FnMut(&Path, &Path) -> std::io::Result<()>;

/// Everything of the server from `base` to `aside`, and everything from `staged` to `base`. After an
/// error everything is back; when even that fails, the error says so and names the place.
fn exchange(base: &Path, staged: &Path, aside: &Path, rename: Rename) -> Result<()> {
    let mut moved: Vec<(PathBuf, PathBuf)> = vec![];
    let mut all = || -> Result<()> {
        for (from, to) in [(base, aside), (staged, base)] {
            for n in top_level(from)? {
                let (from, to) = (from.join(&n), to.join(&n));
                rename(&from, &to).with_ctx(|| format!("Moving {}", from.display()))?;
                moved.push((from, to));
            }
        }
        Ok(())
    };
    let Err(e) = all() else { return Ok(()) };
    let mut stuck = 0;
    for (from, to) in moved.iter().rev() {
        if let Err(e) = rename(to, from) {
            tracing::error!("{} could not go back to {}: {e}", to.display(), from.display());
            stuck += 1;
        }
    }
    if stuck == 0 {
        return Err(e.hint("Nothing was changed. Close programs that use the folder of the server and try again."));
    }
    Err(Error::io(format!("Restoring failed ({}) and {stuck} files or folders could not be put back", e.message))
        .key(HALF_DONE)
        .hint(format!("Nothing was deleted. They are safe in {}", aside.display()))
        .details(json!({ "path": aside })))
}

const HALF_DONE: &str = "error.hosting.halfRestored";

fn swap_with(ctx: &App, s: &Server, b: &HostBackup, task: &TaskCtx, rename: Rename) -> Result<(Server, HostBackup)> {
    let base = store::dir(ctx, &s.id);
    let to = dir(ctx, &s.id);
    let staged = base.join(format!("{STAGING}{}", uuid::Uuid::new_v4()));
    let from = data(&to, b);
    let unpack = || -> Result<()> {
        if b.folder {
            fsx::copy_dir(&from, &staged)?;
        } else {
            zipx::extract_all(&mut zipx::open(&from)?, &staged)?;
        }
        Ok(())
    };
    let outcome = unpack().and_then(|()| {
        task.check()?;
        let old: Server = fsx::read_json(&staged.join("server.json"))?;
        let id = new_id(&to);
        let aside = to.join(&id);
        std::fs::create_dir_all(&aside)?;
        fsx::write_json(&aside.join("server.json"), s)?;
        let record = to.join(format!("{id}.json"));
        let mut previous = HostBackup {
            id: id.clone(),
            server: s.id.clone(),
            created_at: now_ms(),
            reason: HostBackupReason::BeforeRestore,
            label: None,
            size: 0,
            software: s.software,
            mc_version: s.mc_version.clone(),
            skipped: vec![],
            folder: true,
        };
        // Before the first move: after a crash halfway the files are in the list of backups.
        fsx::write_json(&record, &previous)?;
        if let Err(e) = exchange(&base, &staged, &aside, rename) {
            if e.key.as_deref() != Some(HALF_DONE) {
                // Only the copy of server.json is in there.
                fsx::remove_all(&aside)?;
                fsx::remove_all(&record)?;
            }
            return Err(e);
        }
        previous.size = fsx::dir_size(&aside);
        fsx::write_json(&record, &previous)?;
        Ok((old, previous))
    });
    let _ = fsx::remove_all(&staged);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{app, server};

    /// Fails for the moves that `bad` picks.
    fn picky<'a>(bad: impl Fn(&Path, &Path) -> bool + 'a) -> impl FnMut(&Path, &Path) -> std::io::Result<()> + 'a {
        move |a, b| if bad(a, b) { Err(std::io::Error::other("in use")) } else { std::fs::rename(a, b) }
    }

    #[tokio::test]
    async fn a_failed_restore_never_loses_the_server() {
        let (_d, ctx) = app();
        let s = server(&ctx, "a", Software::Paper);
        let base = store::dir(&ctx, "a");
        std::fs::create_dir_all(base.join("world")).unwrap();
        std::fs::write(base.join("world/level.dat"), "old").unwrap();
        std::fs::write(base.join("ops.json"), "[]").unwrap();
        let t = TaskCtx::silent();
        let b = create(&ctx, &s, HostBackupReason::Manual, None, &t).await.unwrap();
        std::fs::write(base.join("world/level.dat"), "now").unwrap();
        let level = |p: &Path| std::fs::read_to_string(p.join("world/level.dat")).unwrap_or_default();

        // The new world cannot be put in place: all goes back.
        let from_staging = |p: &Path| p.parent().is_some_and(|d| d.to_string_lossy().contains(STAGING));
        let e = swap_with(&ctx, &s, &b, &t, &mut picky(|a, _| from_staging(a) && a.ends_with("world"))).unwrap_err();
        assert!(e.hint.unwrap().starts_with("Nothing was changed"));
        assert_eq!((level(&base).as_str(), base.join("ops.json").exists()), ("now", true));
        assert_eq!(list(&ctx, "a").len(), 1, "no trace of the attempt");
        assert_eq!(std::fs::read_dir(dir(&ctx, "a")).unwrap().count(), 2);

        // And the old one cannot go back either: it stays where it is, and is listed.
        let aside = |p: &Path| p.starts_with(dir(&ctx, "a"));
        let e = swap_with(&ctx, &s, &b, &t, &mut picky(|a, _| a.ends_with("world") && (from_staging(a) || aside(a)))).unwrap_err();
        assert_eq!(e.key.as_deref(), Some(HALF_DONE));
        let kept = list(&ctx, "a").into_iter().find(|b| b.reason == HostBackupReason::BeforeRestore).unwrap();
        assert_eq!(level(&data(&dir(&ctx, "a"), &kept)), "now", "the only copy survives");

        let (_, previous) = swap(&ctx, &s, &kept, &t).unwrap();
        assert_eq!(level(&base), "now");
        assert!(previous.size > 0);
    }

    #[tokio::test]
    async fn too_big_for_the_trash() {
        let (d, ctx) = app();
        let s = server(&ctx, "a", Software::Paper);
        let b = create(&ctx, &s, HostBackupReason::Manual, None, &TaskCtx::silent()).await.unwrap();
        fsx::TRASH_REFUSES.lock().push(d.path().to_path_buf());
        assert_eq!(delete(&ctx, "a", &b.id, false).unwrap_err().code, ErrorCode::TrashUnavailable);
        assert_eq!(crate::create::delete(&ctx, "a", true, false).await.unwrap_err().code, ErrorCode::TrashUnavailable);
        assert!(store::get(&ctx, "a").is_ok() && list(&ctx, "a").len() == 1);
        delete(&ctx, "a", &b.id, true).unwrap();
        crate::create::delete(&ctx, "a", true, true).await.unwrap();
        assert!(store::get(&ctx, "a").is_err());
    }
}
