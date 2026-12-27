//! The way back after a pack was put into an instance and switched on.

use crate::cache;
use parking_lot::Mutex;
use pumice_base::hooks;
use pumice_base::prelude::*;
use std::collections::VecDeque;

/// A message with "Undo" is only visible for a while, so a few steps in memory are enough.
const KEEP: usize = 5;

struct Step {
    token: String,
    instance: String,
    file: PathBuf,
    /// The pack that was replaced, copied away.
    before: Option<PathBuf>,
    /// `options.txt` before and after.
    options: Option<(Vec<u8>, Vec<u8>)>,
}

#[derive(Default)]
struct Steps(Mutex<VecDeque<Step>>);

/// What there was before a pack is written.
pub struct Before {
    instance: String,
    file: PathBuf,
    copy: Option<PathBuf>,
    options: Option<Vec<u8>>,
}

fn options(ctx: &Ctx, instance: &str) -> PathBuf {
    ctx.paths.game_dir(instance).join("options.txt")
}

/// Call it before anything is written. Blocking.
pub fn before(ctx: &Ctx, instance: &str, file: &Path) -> Result<Before> {
    let copy = if file.is_file() {
        let folder = ctx.paths.tmp().join("replaced-packs");
        std::fs::create_dir_all(&folder)?;
        let to = folder.join(format!("{:x}.zip", now_ms()));
        fsx::copy_file(file, &to)?;
        Some(to)
    } else {
        None
    };
    Ok(Before { instance: instance.into(), file: file.into(), copy, options: std::fs::read(options(ctx, instance)).ok() })
}

/// Call it when everything is in place. Returns the token for [`undo`].
pub fn after(ctx: &Ctx, b: Before) -> String {
    let steps = ctx.ext::<Steps>();
    let mut list = steps.0.lock();
    let token = format!("{:x}-{}", now_ms(), list.len());
    let now = std::fs::read(options(ctx, &b.instance)).ok();
    let options = now.map(|n| (b.options.unwrap_or_default(), n)).filter(|(a, b)| a != b);
    list.push_back(Step { token: token.clone(), instance: b.instance, file: b.file, before: b.copy, options });
    if list.len() > KEEP
        && let Some(old) = list.pop_front().and_then(|s| s.before)
    {
        let _ = std::fs::remove_file(old);
    }
    token
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(rename = "RespackUndoParams")]
pub struct UndoParams {
    /// `undo` from the result of a build or an installation.
    pub token: String,
}

/// Take the pack out again and select the packs that were selected before.
pub async fn undo(ctx: Ctx, p: UndoParams) -> Result<Ok_> {
    let steps = ctx.ext::<Steps>();
    let step = {
        let mut list = steps.0.lock();
        let at = list.iter().position(|s| s.token == p.token);
        at.and_then(|i| list.remove(i))
    };
    let step =
        step.ok_or_else(|| Error::not_found("This can no longer be undone").hint("Remove the pack from the list of the instance."))?;
    hooks::not_running(&ctx, &step.instance)?;
    let c = ctx.clone();
    let instance = step.instance.clone();
    fsx::blocking(move || {
        cache::forget(&c, &step.file);
        match &step.before {
            Some(copy) => {
                fsx::copy_file(copy, &step.file)?;
                let _ = std::fs::remove_file(copy);
            }
            // It was made from things that are still there, and can be made again.
            None => fsx::trash_or_remove(&step.file)?,
        }
        if let Some((before, after)) = step.options {
            let path = options(&c, &step.instance);
            // Only when the game or the user did not change the file since.
            if std::fs::read(&path).is_ok_and(|now| now == after) {
                fsx::write_atomic(&path, &before)?;
            }
        }
        Ok(())
    })
    .await?;
    ctx.events.emit(Event::ContentChanged { instance });
    Ok(Ok_::Yes)
}
