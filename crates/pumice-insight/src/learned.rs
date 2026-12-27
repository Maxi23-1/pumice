//! What happened to sets of mods on this computer: which ones started, and which were found to be the
//! cause of a crash. The compatibility check builds on it. It never leaves the computer.

use crate::stats::db;
use crate::store;
use pumice_base::content::{ContentKind, ContentLock};
use pumice_base::prelude::*;
use pumice_base::rusqlite::params;

/// Older runs say little about the mods of today, and every set takes memory while it is compared.
const MAX_SETS: u32 = 60;

/// Mods that reached the menu of the game together, by SHA-1.
#[derive(Debug, Clone, PartialEq)]
pub struct Good {
    pub files: Vec<String>,
    pub times: u32,
    pub last: i64,
}

/// Mods that made the game crash.
#[derive(Debug, Clone, PartialEq)]
pub struct Bad {
    pub files: Vec<String>,
    pub at: i64,
    /// The search for the broken mod ended here. Otherwise a crash report named them.
    pub tested: bool,
}

/// Runs with the same game and kind of loader, newest first.
pub fn good(ctx: &App, inst: &Instance) -> Result<Vec<Good>> {
    store::ensure(ctx)?;
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str()).unwrap_or_default();
    let sets: Vec<(String, u32, i64)> = ctx.db.with(|c| {
        let mut q = c.prepare(
            "SELECT content_hash, COUNT(*), MAX(ready_at) FROM insight_sessions
             WHERE ready_at IS NOT NULL AND crashed = 0 AND content_hash <> '' AND mc_version = ?1 AND (loader = ?2 OR loader LIKE ?2 || ' %')
             GROUP BY content_hash ORDER BY MAX(ready_at) DESC LIMIT ?3",
        )?;
        let rows = q.query_map(params![inst.mc_version, loader, MAX_SETS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    })?;
    sets.into_iter()
        .map(|(hash, times, last)| {
            // Files that were never hashed are marked with their size.
            let files = db::items(ctx, &hash)?.into_iter().filter(|i| i.path.starts_with("mods/")).map(|i| i.mark).collect();
            Ok(Good { files, times, last })
        })
        .collect()
}

pub fn bad(ctx: &App, inst: &Instance) -> Result<Vec<Bad>> {
    store::ensure(ctx)?;
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str()).unwrap_or_default();
    ctx.db.with(|c| {
        let mut q =
            c.prepare("SELECT files, at, tested FROM insight_troubles WHERE mc_version = ?1 AND loader = ?2 ORDER BY at DESC LIMIT 200")?;
        let rows = q.query_map([inst.mc_version.as_str(), loader], |r| {
            Ok(Bad { files: r.get::<_, String>(0)?.split(',').map(str::to_string).collect(), at: r.get(1)?, tested: r.get(2)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    })
}

/// Remember that these mods, given by path, are to blame for a crash.
pub fn blame(ctx: &App, instance: &str, paths: &[String], tested: bool) -> Result<()> {
    let inst = ctx.instances.get(instance)?;
    let lock = ContentLock::load(ctx, instance)?;
    let mut files: Vec<String> = vec![];
    for p in paths {
        // A set with an unknown file in it could never be recognised again.
        let Some(e) = lock.get(p).filter(|e| e.kind == ContentKind::Mod && !e.sha1.is_empty()) else { return Ok(()) };
        files.push(e.sha1.clone());
    }
    if files.is_empty() {
        return Ok(());
    }
    files.sort();
    files.dedup();
    store::ensure(ctx)?;
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str()).unwrap_or_default();
    ctx.db.with(|c| {
        c.execute(
            "INSERT INTO insight_troubles(files, mc_version, loader, at, tested) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(files, mc_version, loader) DO UPDATE SET at = excluded.at, tested = MAX(tested, excluded.tested)",
            params![files.join(","), inst.mc_version, loader, now_ms(), tested],
        )?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumice_base::content::{ContentEntry, Side};
    use pumice_base::instance::{Loader, LoaderKind};

    #[test]
    fn remembers_runs_and_culprits() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let loader = Loader { kind: LoaderKind::Fabric, version: "0.16.0".into() };
        ctx.instances.create(Instance::new("i".into(), "I".into(), "1.21.1".into(), Some(loader))).unwrap();
        let inst = ctx.instances.get("i").unwrap();
        let mut lock = ContentLock::load(&ctx, "i").unwrap();
        let mods = ctx.paths.game_dir("i").join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        for (id, sha1) in [("a", "aa"), ("b", "bb")] {
            std::fs::write(mods.join(format!("{id}.jar")), "x").unwrap();
            lock.upsert(ContentEntry {
                path: format!("mods/{id}.jar"),
                kind: ContentKind::Mod,
                enabled: true,
                name: id.into(),
                version: "1".into(),
                size: 1,
                sha1: sha1.into(),
                sha512: None,
                origin: None,
                mod_ids: vec![id.into()],
                authors: vec![],
                icon: None,
                side: Side::Both,
                pinned: false,
                dependency: false,
                from_pack: false,
                added_at: 0,
            });
        }
        lock.save(&ctx, "i").unwrap();

        assert!(good(&ctx, &inst).unwrap().is_empty() && bad(&ctx, &inst).unwrap().is_empty());
        for (session, crashed) in [("1", false), ("2", false), ("3", true)] {
            db::begin(&ctx, session, &inst, 10, Some(11), 12).unwrap();
            db::beat(&ctx, session, &db::Beat { at: 20, ready_at: Some(15), ..Default::default() }).unwrap();
            let end = db::End { at: 30, exit_code: Some(0), crashed, killed: false, crash_report: None, repaired: false };
            db::finish(&ctx, session, &end).unwrap();
        }
        assert_eq!(good(&ctx, &inst).unwrap(), [Good { files: vec!["aa".into(), "bb".into()], times: 2, last: 15 }]);

        blame(&ctx, "i", &["mods/b.jar".into(), "mods/a.jar".into()], false).unwrap();
        blame(&ctx, "i", &["mods/a.jar".into(), "mods/b.jar".into()], true).unwrap();
        blame(&ctx, "i", &["mods/a.jar".into(), "mods/gone.jar".into()], true).unwrap();
        let b = bad(&ctx, &inst).unwrap();
        assert_eq!((b.len(), b[0].files.as_slice(), b[0].tested), (1, ["aa".to_string(), "bb".to_string()].as_slice(), true));
        assert!(bad(&ctx, &Instance::new("j".into(), "J".into(), "1.20.1".into(), inst.loader.clone())).unwrap().is_empty());
    }
}
