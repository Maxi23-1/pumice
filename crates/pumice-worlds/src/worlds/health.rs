//! Finding and repairing damage left by crashes.

use super::{ChunkPart, World};
use crate::nbt::NbtFile;
use crate::region::{self, Region};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorldFix {
    /// Use level.dat_old, the copy the game keeps of the previous save.
    LevelFromOld,
    /// Use the previous copy of the player files that cannot be read.
    PlayersFromOld,
    /// Forget chunks that cannot be read. The game generates them again.
    DropDamagedChunks,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorldIssue {
    /// The world cannot be opened, or loses data, because of this.
    pub serious: bool,
    pub message: Text,
    /// File inside the world folder.
    pub path: String,
    /// What `worlds.repair` can do about it.
    pub fix: Option<WorldFix>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorldHealth {
    pub ok: bool,
    pub issues: Vec<WorldIssue>,
}

fn readable(path: &Path) -> bool {
    NbtFile::load(path).is_ok_and(|f| f.compound().is_ok_and(|c| !c.is_empty()))
}

fn level_ok(path: &Path) -> bool {
    NbtFile::load(path).is_ok_and(|f| f.compound().is_ok_and(|c| c.compound("Data").is_some()))
}

fn old_of(path: &Path) -> PathBuf {
    path.with_extension("dat_old")
}

/// `deep` also looks at the first bytes of every chunk instead of only the region headers.
pub fn check(w: &World, deep: bool) -> WorldHealth {
    let mut issues = vec![];
    let level = w.level_file();
    if !level_ok(&level) {
        let fix = level_ok(&w.dir.join("level.dat_old")).then_some(WorldFix::LevelFromOld);
        let message = if fix.is_some() {
            text!("worlds.health.levelRecoverable", "level.dat cannot be read, but the copy from the previous save can.")
        } else {
            text!("worlds.health.levelLost", "level.dat cannot be read and there is no usable copy. Restore a backup.")
        };
        issues.push(WorldIssue { serious: true, message, path: "level.dat".into(), fix });
    }
    for (id, path) in w.player_files() {
        if !readable(&path) {
            issues.push(WorldIssue {
                serious: true,
                message: text!("worlds.health.player", "The data of player {id} cannot be read.", id = id),
                path: fsx::rel_str(&w.dir, &path).unwrap_or_default(),
                fix: readable(&old_of(&path)).then_some(WorldFix::PlayersFromOld),
            });
        }
    }
    for (path, bad) in damaged(w, deep) {
        let rel = fsx::rel_str(&w.dir, &path).unwrap_or_default();
        issues.push(match bad {
            Some(chunks) => WorldIssue {
                serious: true,
                message: text!("worlds.health.chunks", "{count} chunks in this region are damaged.", count = chunks.len()),
                path: rel,
                fix: Some(WorldFix::DropDamagedChunks),
            },
            None => WorldIssue {
                serious: true,
                message: text!("worlds.health.region", "This region file is cut short. All its chunks are lost."),
                path: rel,
                fix: Some(WorldFix::DropDamagedChunks),
            },
        });
    }
    WorldHealth { ok: issues.is_empty(), issues }
}

/// Damaged chunks of a region file; `None` when the whole file is unreadable.
type Damage = Option<Vec<(i32, i32)>>;

fn damaged(w: &World, deep: bool) -> Vec<(PathBuf, Damage)> {
    let mut out = vec![];
    for dim in w.dimensions() {
        for part in ChunkPart::ALL {
            for (.., path) in region::list(&dim.dir.join(part.folder())) {
                match Region::open(&path) {
                    Err(e) if e.code == ErrorCode::Corrupt => out.push((path, None)),
                    Err(e) => tracing::warn!("health check skipped {}: {e}", path.display()),
                    Ok(mut r) => {
                        let len = path.metadata().map_or(0, |m| m.len());
                        let bad: Vec<_> = r
                            .chunks()
                            .copied()
                            .collect::<Vec<_>>()
                            .into_iter()
                            .filter(|e| e.is_out_of(len) || deep && r.check(*e).is_err())
                            .map(|e| (e.x, e.z))
                            .collect();
                        if !bad.is_empty() {
                            out.push((path, Some(bad)));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Apply fixes. Damaged files are kept next to the repaired ones with `.damaged` in the name.
pub fn repair(ctx: &App, w: &World, fixes: &[WorldFix]) -> Result<WorldHealth> {
    let _lock = w.lock(ctx)?;
    let stamp = now_ms();
    let aside = |p: &Path| -> Result<()> {
        if p.is_file() {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            fsx::copy_file(p, &p.with_file_name(format!("{name}.damaged-{stamp}")))?;
        }
        Ok(())
    };
    for fix in fixes {
        match fix {
            WorldFix::LevelFromOld => {
                let (level, old) = (w.level_file(), w.dir.join("level.dat_old"));
                if level_ok(&level) {
                    continue;
                }
                if !level_ok(&old) {
                    return Err(Error::corrupt("level.dat_old cannot be read either").hint("Restore a backup of this world."));
                }
                aside(&level)?;
                fsx::write_atomic(&level, &std::fs::read(&old)?)?;
            }
            WorldFix::PlayersFromOld => {
                for (_, path) in w.player_files() {
                    if !readable(&path) && readable(&old_of(&path)) {
                        aside(&path)?;
                        fsx::write_atomic(&path, &std::fs::read(old_of(&path))?)?;
                    }
                }
            }
            WorldFix::DropDamagedChunks => {
                for (path, bad) in damaged(w, true) {
                    aside(&path)?;
                    match bad {
                        Some(chunks) => {
                            Region::open(&path)?.write(chunks.into_iter().map(|c| (c, None)).collect())?;
                        }
                        None => fsx::remove_all(&path)?,
                    }
                }
            }
        }
    }
    Ok(check(w, true))
}

#[cfg(test)]
mod tests {
    use super::super::{level, testing};
    use super::*;

    #[test]
    fn detects_and_repairs() {
        let (_d, ctx, id) = testing::app();
        let w = testing::new_world(&ctx, &id, "w");
        assert!(check(&w, true).ok);
        let good = std::fs::read(w.level_file()).unwrap();
        std::fs::write(w.level_file(), vec![0; good.len()]).unwrap();
        assert_eq!(check(&w, false).issues[0].fix, None);
        assert!(repair(&ctx, &w, &[WorldFix::LevelFromOld]).is_err());
        std::fs::write(w.dir.join("level.dat_old"), &good).unwrap();

        let region = w.dir.join("dimensions/minecraft/overworld/region/r.0.0.mca");
        let mut bytes = std::fs::read(&region).unwrap();
        bytes[8..12].copy_from_slice(&(500u32 << 8 | 1).to_be_bytes());
        std::fs::write(&region, bytes).unwrap();
        std::fs::write(region.with_file_name("r.1.0.mca"), b"short").unwrap();

        let h = check(&w, false);
        assert_eq!(h.issues.len(), 3);
        let h = repair(&ctx, &w, &[WorldFix::LevelFromOld, WorldFix::DropDamagedChunks]).unwrap();
        assert!(h.ok, "{h:?}");
        assert_eq!(level::info(&w).name, "New World");
        assert!(Region::open(&region).unwrap().read(0, 0).unwrap().is_some(), "good chunks survive");
    }
}
