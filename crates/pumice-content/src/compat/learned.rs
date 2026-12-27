//! What this computer has seen itself: sets of mods that started, sets that crashed, and findings that
//! somebody said to be wrong. None of it ever leaves the computer.

use super::Candidate;
use pumice_base::prelude::*;
use std::collections::{BTreeSet, HashSet};

/// What happened before with the same version of the game and the same loader.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Experience {
    pub good: Vec<Good>,
    pub bad: Vec<Trouble>,
}

/// Mods that ran together and reached the menu of the game.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Good {
    /// SHA-1 of the files.
    pub files: BTreeSet<String>,
    pub times: u32,
    pub last: i64,
}

/// Mods that were found to be the cause of a crash.
#[derive(Debug, Clone, PartialEq)]
pub struct Trouble {
    /// SHA-1 of the files to blame.
    pub files: Vec<String>,
    pub at: i64,
    /// Found by leaving mods out until the game started, which leaves no doubt. Otherwise it was read
    /// from a crash report.
    pub tested: bool,
}

impl Experience {
    /// How often the game started with all of these files, and perhaps others.
    pub fn together(&self, files: &[String]) -> u32 {
        self.good.iter().filter(|g| files.iter().all(|f| g.files.contains(f))).map(|g| g.times).sum()
    }

    /// How often the game started with exactly these mods.
    pub fn exact(&self, list: &[Candidate]) -> u32 {
        let on: HashSet<&str> = list.iter().filter(|c| c.entry.enabled).map(|c| c.entry.sha1.as_str()).collect();
        self.good.iter().filter(|g| g.files.len() == on.len() && g.files.iter().all(|f| on.contains(f.as_str()))).map(|g| g.times).sum()
    }

    /// Troubles that these files bring back: all of the culprits are here, and they have not been seen
    /// working together since.
    pub fn troubles<'a>(&'a self, on: &'a HashSet<&str>) -> impl Iterator<Item = &'a Trouble> {
        self.bad.iter().filter(|t| {
            t.files.iter().all(|f| on.contains(f.as_str()))
                && !self.good.iter().any(|g| g.last > t.at && t.files.iter().all(|f| g.files.contains(f)))
        })
    }
}

fn ready(ctx: &App) -> Result<()> {
    ctx.db.migrate("compat", &["CREATE TABLE compat_muted (finding TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;"])
}

pub fn muted(ctx: &App) -> Result<Vec<String>> {
    ready(ctx)?;
    ctx.db.with(|c| {
        let mut q = c.prepare("SELECT finding FROM compat_muted ORDER BY finding")?;
        let rows = q.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    })
}

pub fn set_muted(ctx: &App, finding: &str, on: bool) -> Result<()> {
    ready(ctx)?;
    ctx.db.with(|c| {
        if on {
            c.execute("INSERT OR IGNORE INTO compat_muted(finding, at) VALUES(?1, ?2)", (finding, now_ms()))?;
        } else {
            c.execute("DELETE FROM compat_muted WHERE finding = ?1", [finding])?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers() {
        let set = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<BTreeSet<String>>();
        let bad = |at| Trouble { files: vec!["a".into(), "c".into()], at, tested: true };
        let mut e = Experience {
            good: vec![Good { files: set(&["a", "b"]), times: 2, last: 10 }, Good { files: set(&["a", "b", "c"]), times: 1, last: 20 }],
            bad: vec![bad(30)],
        };
        assert_eq!(e.together(&["a".into(), "b".into()]), 3);
        assert_eq!(e.together(&["b".into(), "x".into()]), 0);
        let on: HashSet<&str> = ["a", "c", "d"].into();
        assert_eq!(e.troubles(&on).count(), 1);
        assert_eq!(e.troubles(&["a"].into()).count(), 0);
        e.bad = vec![bad(15)];
        assert_eq!(e.troubles(&on).count(), 0, "they worked together after that");

        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        set_muted(&ctx, "x", true).unwrap();
        set_muted(&ctx, "x", true).unwrap();
        assert_eq!(muted(&ctx).unwrap(), ["x"]);
        set_muted(&ctx, "x", false).unwrap();
        assert!(muted(&ctx).unwrap().is_empty());
    }
}
