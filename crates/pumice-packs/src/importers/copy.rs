//! Copying a game folder: what to take, what to leave, and links.

use super::Found;
use crate::privacy;
use crate::util::{content_kind, glob};
use pumice_base::content::DISABLED;
use pumice_base::prelude::*;
use std::collections::HashMap;

/// One file to copy.
#[derive(Debug, Clone)]
pub struct Entry {
    pub from: PathBuf,
    /// Path in the new game folder.
    pub to: String,
    pub size: u64,
    /// The folder a link led to, when the file was reached through one.
    pub shared: Option<PathBuf>,
}

/// Everything worth copying. Reads directory listings only.
pub fn plan(f: &Found, worlds: bool) -> Result<Vec<Entry>> {
    let mut out = vec![];
    for (dir, to) in &f.sources {
        if dir.is_dir() {
            walk(f, dir, to, None, worlds, &mut out)?;
        }
    }
    // The first source wins a name.
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(e.to.to_ascii_lowercase()));
    Ok(out)
}

fn walk(f: &Found, dir: &Path, prefix: &str, shared: Option<&Path>, worlds: bool, out: &mut Vec<Entry>) -> Result<()> {
    let off = f.disabled.iter().any(|d| d == dir);
    let mut it = walkdir::WalkDir::new(dir).min_depth(1).into_iter();
    while let Some(e) = it.next() {
        // A folder we may not read is not a reason to give up on the rest.
        let Ok(e) = e else { continue };
        let Some(rel) = fsx::rel_str(dir, e.path()) else { continue };
        let mut to = if prefix.is_empty() { rel.clone() } else { format!("{prefix}/{rel}") };
        let folder = e.file_type().is_dir();
        let skip = privacy::is_junk(&to)
            || (!folder && (privacy::is_credential(&rel) || privacy::is_personal(&rel) && !rel.ends_with("command_history.txt")))
            || (!worlds && (to == "saves" || to.starts_with("saves/")))
            || (shared.is_none() && excluded(f, &rel, folder));
        if skip {
            if folder {
                it.skip_current_dir();
            }
            continue;
        }
        if folder {
            continue;
        }
        if off && !to.ends_with(DISABLED) {
            to.push_str(DISABLED);
        }
        if e.file_type().is_file() {
            out.push(Entry {
                from: e.path().to_path_buf(),
                to,
                size: e.metadata().map(|m| m.len()).unwrap_or(0),
                shared: shared.map(Path::to_path_buf),
            });
            continue;
        }
        // A link. Files are copied as what they point to; folders once, and never deeper than one
        // link, so that a loop cannot trap us.
        let Ok(real) = std::fs::canonicalize(e.path()) else { continue };
        if real.is_file() {
            if !privacy::is_credential(&real.to_string_lossy()) {
                out.push(Entry { size: real.metadata().map(|m| m.len()).unwrap_or(0), from: real, to, shared: None });
            }
        } else if shared.is_none() && !dir.starts_with(&real) {
            walk(f, &real, &to, Some(&real), worlds, out)?;
        }
    }
    Ok(())
}

fn excluded(f: &Found, rel: &str, folder: bool) -> bool {
    f.exclude.iter().any(|p| match p.strip_suffix("/**") {
        // Skip the folder itself instead of every file in it.
        Some(d) => (folder && glob(d, rel)) || rel.split_once('/').is_some_and(|(top, _)| glob(d, top)),
        None => !folder && glob(p, rel),
    })
}

/// Folders already copied through a link, and the instance that got them.
pub type Shared = HashMap<PathBuf, String>;

/// Copy into the instance. Returns the bytes and the shared folders that were left out because an
/// earlier instance of this import has them.
pub fn run(
    ctx: &Ctx,
    plan: Vec<Entry>,
    instance: &str,
    name: &str,
    shared: &mut Shared,
    task: &TaskCtx,
) -> Result<(u64, Vec<(String, String)>)> {
    let game = ctx.paths.game_dir(instance);
    let mut bytes = 0;
    let mut left: Vec<(String, String)> = vec![];
    for e in plan {
        task.check()?;
        if let Some(s) = &e.shared {
            let owner = shared.entry(s.clone()).or_insert_with(|| name.to_string());
            if owner != name {
                let note = (e.to.split('/').next().unwrap_or(&e.to).to_string(), owner.clone());
                if !left.contains(&note) {
                    left.push(note);
                }
                task.advance(e.size);
                continue;
            }
        }
        let dest = fsx::safe_join(&game, &e.to).or_else(|_| {
            // Names from another system that this one cannot store.
            fsx::safe_join(&game, &e.to.split('/').map(fsx::sanitize_filename).collect::<Vec<_>>().join("/"))
        })?;
        if content_kind(&e.to).is_some() {
            // Through the store: ten instances with the same mod take its space once, and the link
            // is to our copy, never to the other launcher's file.
            let (sha1, _) = ctx.store.put_file(&e.from)?;
            ctx.store.link(&sha1, &dest)?;
        } else {
            if let Some(p) = dest.parent() {
                std::fs::create_dir_all(p)?;
            }
            fsx::copy_file(&e.from, &dest).with_ctx(|| format!("Copying {}", e.to))?;
        }
        bytes += e.size;
        task.advance(e.size);
    }
    Ok((bytes, left))
}
