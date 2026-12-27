//! The project's own launcher, used as a tool without a window.
//!
//! Some mods come as source code that has to be compiled on the player's computer against the exact
//! build of the game. The project documents a command line that does this and everything around it
//! (`docs/launcher-commands.md`), so nothing of it is repeated here. It is the official program,
//! checked by checksum and two signatures, and it only sees a folder of Pumice: never the data, the
//! accounts or the settings of a Horizon launcher that the player installed.

use super::{lists, root};
use crate::launch::session::ProcId;
use crate::platform::{Arch, Os, Platform};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Installed {
    tag: String,
    /// Relative to the folder of the tool.
    program: String,
}

fn asset(p: &Platform) -> Option<&'static str> {
    Some(match (p.os, p.arch) {
        (Os::Windows, Arch::X64) => "horizon-launcher-windows-x64.zip",
        (Os::Windows, Arch::Arm64) => "horizon-launcher-windows-arm64.zip",
        (Os::Macos, Arch::Arm64) => "horizon-launcher-macos-arm64.zip",
        (Os::Macos, Arch::X64) => "horizon-launcher-macos-x64.zip",
        (Os::Linux, Arch::X64) if !p.musl => "horizon-launcher-linux-x86_64.tar.gz",
        _ => return None,
    })
}

pub(super) fn supported() -> bool {
    asset(&Platform::current()).is_some()
}

fn dir(ctx: &Ctx) -> PathBuf {
    root(ctx).join("tool")
}

/// Where the tool keeps its data: builds of the game, compilers and settings.
pub(super) fn home(ctx: &Ctx) -> PathBuf {
    root(ctx).join("home")
}

fn installed(ctx: &Ctx) -> Option<(Installed, PathBuf)> {
    let i: Installed = fsx::read_json_opt(&dir(ctx).join("tool.json")).ok().flatten()?;
    let program = fsx::safe_join(&dir(ctx), &i.program).ok()?;
    program.is_file().then_some((i, program))
}

/// The program, downloaded when it is missing. It is only replaced when `newest` is asked for: a new
/// one appears several times a day, and is only needed together with a new build of the game.
async fn program(ctx: &Ctx, newest: bool, task: &TaskCtx) -> Result<PathBuf> {
    let have = installed(ctx);
    if let (Some((_, p)), false) = (&have, newest) {
        return Ok(p.clone());
    }
    let name = asset(&Platform::current())
        .ok_or_else(|| Error::unsupported("Rust Edition has no version for this computer").key("error.horizon.unsupported"))?;
    let list = match (lists::releases(ctx, false).await, &have) {
        (Ok(l), _) => l,
        (Err(e), None) => return Err(e),
        (Err(_), Some((_, p))) => return Ok(p.clone()),
    };
    let found =
        list.tags.iter().filter(|t| t.tag.starts_with("launcher@")).find_map(|t| Some((t, t.files.iter().find(|f| f.name == name)?)));
    let Some((tag, file)) = found else {
        return have.map(|(_, p)| p).ok_or_else(|| Error::unsupported("Rust Edition has no version for this computer"));
    };
    if let Some((i, p)) = &have
        && i.tag == tag.tag
    {
        return Ok(p.clone());
    }
    task.stage(text!("horizon.stage.tool", "Getting the tools of Rust Edition"));
    lists::check_launcher(ctx, &list, tag, file).await?;
    let archive = ctx.paths.cache().join("horizon").join(&file.name);
    ctx.net.fetch_all(vec![lists::download(&list.bases, &tag.tag, file, &archive)?], task).await?;
    let (base, tag) = (dir(ctx), tag.tag.clone());
    fsx::blocking(move || {
        let sub = fsx::sanitize_filename(&tag);
        let (target, staging) = (base.join(&sub), base.join(format!(".new-{sub}")));
        fsx::remove_all(&staging)?;
        std::fs::create_dir_all(&staging)?;
        if archive.extension().is_some_and(|e| e == "zip") {
            zipx::extract_all(&mut zipx::open(&archive)?, &staging)?;
        } else {
            crate::java::download::untar_gz(&archive, &staging)?;
        }
        let exe = if cfg!(windows) { "horizon-launcher.exe" } else { "horizon-launcher" };
        let at = super::walkdir(&staging, 5).into_iter().map(|d| d.join(exe)).find(|p| p.is_file()).ctx("The download has no program")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755))?;
        }
        let rel = fsx::rel_str(&staging, &at).ctx("The download has no program")?;
        fsx::remove_all(&target)?;
        fsx::rename_retry(&staging, &target)?;
        let i = Installed { tag, program: format!("{sub}/{rel}") };
        fsx::write_json(&base.join("tool.json"), &i)?;
        let _ = std::fs::remove_file(&archive);
        // An older one may still be running in another process. Then it goes the next time.
        for e in std::fs::read_dir(&base).into_iter().flatten().flatten().filter(|e| e.path().is_dir() && e.file_name() != sub.as_str()) {
            let _ = fsx::remove_all(&e.path());
        }
        Ok(target.join(rel))
    })
    .await
}

/// The variables every program of the project gets from us. Its game reports "somebody is playing" to a
/// server unless told not to, and Pumice promises that nothing is sent.
pub(super) fn quiet(cmd: &mut std::process::Command) {
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("HORIZON_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("HORIZON_TELEMETRY_URL", "off").env("HORIZON_NO_HEARTBEAT", "1");
}

/// The right to use the tool. It has one selected instance, so a sequence of commands for one
/// instance must not mix with those for another.
pub(super) struct Tool<'a> {
    ctx: &'a Ctx,
    program: PathBuf,
    _turn: tokio::sync::OwnedMutexGuard<()>,
    _file: std::fs::File,
}

/// One at a time in this process. The lock file does the same between processes.
#[derive(Default)]
struct Shared(Arc<tokio::sync::Mutex<()>>);

pub(super) async fn open<'a>(ctx: &'a Ctx, newest: bool, task: &TaskCtx) -> Result<Tool<'a>> {
    let turn = ctx.ext::<Shared>().0.clone();
    let guard = match turn.clone().try_lock_owned() {
        Ok(g) => g,
        Err(_) => {
            task.stage(text!("horizon.stage.waiting", "Waiting for another Rust Edition task"));
            tokio::select! {
                g = turn.lock_owned() => g,
                _ = task.cancelled() => return Err(Error::cancelled()),
            }
        }
    };
    std::fs::create_dir_all(home(ctx))?;
    let file = std::fs::File::options().create(true).truncate(false).write(true).open(root(ctx).join("tool.lock"))?;
    while file.try_lock().is_err() {
        task.stage(text!("horizon.stage.waiting", "Waiting for another Rust Edition task"));
        task.check()?;
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let program = program(ctx, newest, task).await?;
    let tool = Tool { ctx, program, _turn: guard, _file: file };
    tool.set_up(task).await?;
    Ok(tool)
}

impl Tool<'_> {
    /// Settings that keep it from doing things on its own. Written once.
    async fn set_up(&self, task: &TaskCtx) -> Result<()> {
        const VERSION: &str = "1";
        let mark = home(self.ctx).join(".pumice");
        if std::fs::read_to_string(&mark).is_ok_and(|v| v == VERSION) {
            return Ok(());
        }
        // English: Pumice recognises some of its messages.
        for (k, v) in [
            ("language", "en"),
            ("prune-old-versions", "off"),
            ("install-new-versions", "off"),
            ("while-playing", "stay"),
            ("cache-limit-gib", "0"),
        ] {
            self.run(&home(self.ctx), &["settings", k, v], task, |_| {}).await?;
        }
        Ok(std::fs::write(mark, VERSION)?)
    }

    /// Run a command for the instance that has this game folder. Returns what it printed.
    pub async fn run(&self, game_dir: &Path, args: &[&str], task: &TaskCtx, mut line: impl FnMut(&str)) -> Result<String> {
        let home = home(self.ctx);
        let mut cmd = std::process::Command::new(&self.program);
        cmd.args(args).current_dir(&home).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        crate::proc::hide_window(&mut cmd);
        pumice_base::child::clean_env(&mut cmd);
        quiet(&mut cmd);
        cmd.env("HORIZON_LAUNCHER_HOME", &home)
            .env("HORIZON_HOME", game_dir)
            .env("HORIZON_LAUNCHER_LOCATION_FILE", home.join("location.json"))
            .env("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1");
        let mut child = tokio::process::Command::from(cmd)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| Error::external(format!("The tools of Rust Edition do not start on this computer: {e}")))?;
        let process = child.id().and_then(ProcId::of);
        let mut stdout = child.stdout.take().ctx("Reading the tools of Rust Edition")?;
        let mut stderr = tokio::io::BufReader::new(child.stderr.take().ctx("Reading the tools of Rust Edition")?).lines();
        let reader = tokio::spawn(async move {
            let mut out = vec![];
            let _ = stdout.read_to_end(&mut out).await;
            String::from_utf8_lossy(&out).into_owned()
        });
        let mut said = vec![];
        loop {
            tokio::select! {
                l = stderr.next_line() => match l {
                    Ok(Some(l)) => {
                        line(&l);
                        said.push(l);
                    }
                    _ => break,
                },
                _ = task.cancelled() => {
                    // A compiler runs below it, and has to end with it.
                    if let Some(p) = process {
                        let _ = tokio::task::spawn_blocking(move || crate::launch::end(p)).await;
                    }
                    let _ = child.kill().await;
                    return Err(Error::cancelled());
                }
            }
        }
        let status = child.wait().await?;
        let out = reader.await.unwrap_or_default();
        if status.success() {
            return Ok(out);
        }
        Err(Error::external(problem(&said)))
    }

    pub async fn json(&self, game_dir: &Path, args: &[&str], task: &TaskCtx) -> Result<Value> {
        let out = self.run(game_dir, &[args, &["--json"]].concat(), task, |_| {}).await?;
        serde_json::from_str(&out).ctx("Reading the answer of the tools of Rust Edition")
    }
}

/// The message after `error:`, which can have several lines.
fn problem(said: &[String]) -> String {
    let from = said.iter().rposition(|l| l.starts_with("error: ")).unwrap_or(said.len().saturating_sub(1));
    let text = said[from..].join("\n");
    let text = text.strip_prefix("error: ").unwrap_or(&text).trim();
    if text.is_empty() { "The tools of Rust Edition stopped without a reason".into() } else { text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_of_a_failure() {
        let said = |l: &[&str]| problem(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(said(&["Checking 1 mod", "error: It does not fit.", "Because."]), "It does not fit.\nBecause.");
        assert_eq!(said(&["odd end"]), "odd end");
        assert!(!said(&[]).is_empty());
    }
}
