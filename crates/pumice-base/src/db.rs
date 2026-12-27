//! SQLite for things that are queried: sessions, caches, tags. Instance configuration stays in
//! plain JSON next to the instance so it can be moved, diffed and repaired by hand.

use crate::error::Result;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

pub struct Db {
    path: Option<PathBuf>,
    conn: Mutex<Option<Connection>>,
}

impl Db {
    /// Does not touch the disk; the file is opened on first use.
    pub fn new(path: &Path) -> Self {
        Self { path: Some(path.to_path_buf()), conn: Mutex::new(None) }
    }

    pub fn in_memory() -> Self {
        Self { path: None, conn: Mutex::new(None) }
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut guard = self.conn.lock();
        if guard.is_none() {
            *guard = Some(self.open()?);
        }
        f(guard.as_mut().expect("connection was just opened"))
    }

    fn open(&self) -> Result<Connection> {
        let conn = match &self.path {
            Some(p) => {
                if let Some(dir) = p.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                Connection::open(p)?
            }
            None => Connection::open_in_memory()?,
        };
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -2000;
             CREATE TABLE IF NOT EXISTS schema_versions (module TEXT PRIMARY KEY, version INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS kv_cache (key TEXT PRIMARY KEY, value TEXT NOT NULL, etag TEXT, expires_at INTEGER NOT NULL);",
        )?;
        Ok(conn)
    }

    /// Apply the migrations of a module that have not run yet. Append only; never edit old ones.
    pub fn migrate(&self, module: &str, steps: &[&str]) -> Result<()> {
        self.with(|c| {
            let tx = c.transaction()?;
            let current: usize = tx
                .query_row("SELECT version FROM schema_versions WHERE module = ?1", [module], |r| r.get::<_, i64>(0))
                .optional()?
                .unwrap_or(0) as usize;
            if current < steps.len() {
                for step in &steps[current..] {
                    tx.execute_batch(step)?;
                }
                tx.execute(
                    "INSERT INTO schema_versions(module, version) VALUES(?1, ?2)
                     ON CONFLICT(module) DO UPDATE SET version = excluded.version",
                    (module, steps.len() as i64),
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// Cached text with its freshness: `(value, etag, is_fresh)`.
    pub fn cache_get(&self, key: &str) -> Result<Option<(String, Option<String>, bool)>> {
        let now = crate::now_ms();
        self.with(|c| {
            Ok(c.query_row("SELECT value, etag, expires_at FROM kv_cache WHERE key = ?1", [key], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? > now))
            })
            .optional()?)
        })
    }

    pub fn cache_put(&self, key: &str, value: &str, etag: Option<&str>, ttl_ms: i64) -> Result<()> {
        self.with(|c| {
            c.execute(
                "INSERT INTO kv_cache(key, value, etag, expires_at) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, etag = excluded.etag, expires_at = excluded.expires_at",
                (key, value, etag, crate::now_ms() + ttl_ms),
            )?;
            Ok(())
        })
    }

    pub fn cache_clear(&self) -> Result<()> {
        self.with(|c| Ok(c.execute_batch("DELETE FROM kv_cache; VACUUM;")?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_run_once_and_cache_expires() {
        let db = Db::in_memory();
        let steps = ["CREATE TABLE a (x INTEGER)", "ALTER TABLE a ADD COLUMN y INTEGER"];
        db.migrate("m", &steps[..1]).unwrap();
        db.migrate("m", &steps).unwrap();
        db.migrate("m", &steps).unwrap();
        db.cache_put("k", "v", Some("e"), 60_000).unwrap();
        assert_eq!(db.cache_get("k").unwrap(), Some(("v".into(), Some("e".into()), true)));
        db.cache_put("k", "v2", None, -1).unwrap();
        assert_eq!(db.cache_get("k").unwrap(), Some(("v2".into(), None, false)));
    }
}
