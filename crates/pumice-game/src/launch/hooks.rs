//! Commands the user runs before and after the game.

use pumice_base::prelude::*;
use std::process::Stdio;
use std::time::Duration;

pub const BEFORE: Duration = Duration::from_secs(120);
pub const AFTER: Duration = Duration::from_secs(120);

/// Run one shell command to completion in the game folder. The error says which command failed and
/// how, with the end of its output.
pub async fn run(line: &str, cwd: &Path, env: &[(String, String)], limit: Duration) -> Result<()> {
    let mut cmd = crate::proc::shell(line);
    pumice_base::child::clean_env(&mut cmd);
    crate::proc::own_group(&mut cmd);
    cmd.current_dir(cwd).envs(env.iter().map(|(k, v)| (k, v))).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::external(format!("The command could not be started: {e}")))?;
    let pid = child.id();
    // Kept past the time limit: once the shell is gone, nothing leads to the programs it started.
    let mut end = std::pin::pin!(child.wait_with_output());
    let out = match tokio::time::timeout(limit, &mut end).await {
        Ok(r) => r?,
        Err(_) => {
            if let Some(pid) = pid {
                let _ = tokio::task::spawn_blocking(move || crate::proc::end_tree(pid)).await;
            }
            return Err(Error::external(format!("The command \"{line}\" did not finish within {} seconds", limit.as_secs()))
                .hint("Commands that keep running have to be started in the background."));
        }
    };
    if out.status.success() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(10)..].join("\n");
    let code = out.status.code().map_or("a signal".to_string(), |c| format!("code {c}"));
    let mut message = format!("The command \"{line}\" failed with {code}");
    if let Some(last) = lines.last() {
        message = format!("{message}: {last}");
    }
    Err(Error::external(message).details(json!({ "output": tail })))
}

/// The same variables as in other launchers, so that existing scripts work.
pub fn variables(ctx: &Ctx, inst: &Instance, java: &Path) -> Vec<(String, String)> {
    let show = |p: PathBuf| p.to_string_lossy().into_owned();
    vec![
        ("INST_NAME".into(), inst.name.clone()),
        ("INST_ID".into(), inst.id.clone()),
        ("INST_DIR".into(), show(ctx.paths.instance(&inst.id))),
        ("INST_MC_DIR".into(), show(ctx.paths.game_dir(&inst.id))),
        ("INST_JAVA".into(), show(java.to_path_buf())),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn success_failure_and_timeout() {
        let d = tempfile::tempdir().unwrap();
        let env = vec![("INST_NAME".to_string(), "My \"pack\"".to_string())];
        let touch = if cfg!(windows) { "echo %INST_NAME%> out.txt" } else { "echo \"$INST_NAME\" > out.txt" };
        run(touch, d.path(), &env, BEFORE).await.unwrap();
        assert!(std::fs::read_to_string(d.path().join("out.txt")).unwrap().contains("My \"pack\""));

        let e = run("echo broken thing&& exit 3", d.path(), &env, BEFORE).await.unwrap_err();
        assert!(e.message.contains("code 3") && e.message.contains("broken thing"), "{e}");
    }

    #[tokio::test]
    async fn a_timeout_ends_the_whole_tree() {
        let d = tempfile::tempdir().unwrap();
        // The second command would write the file if anything survived.
        let wait = if cfg!(windows) { "ping -n 3 127.0.0.1 >nul && echo x> late.txt" } else { "sleep 2; echo x > late.txt" };
        let e = run(wait, d.path(), &[], Duration::from_millis(300)).await.unwrap_err();
        assert!(e.message.contains("did not finish"));
        // Windows keeps the folder of a running program, so removing it proves that none is left.
        d.close().unwrap();
    }
}
