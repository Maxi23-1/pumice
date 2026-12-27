//! Caches of this crate. Everything here can be rebuilt from the files themselves.

use crate::mixins::{ModPatches, PARSER_VERSION};
use crate::modfile::{ModFile, READER_VERSION};
use parking_lot::Mutex;
use pumice_base::prelude::*;
use pumice_base::rusqlite::OptionalExtension;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

/// What a file looked like the last time it was read.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub size: u64,
    pub mtime: i64,
    /// SHA-1 of a file. For a folder, a `dir:` key that changes with it.
    pub key: String,
}

type SeenMap = HashMap<String, Seen>;

#[derive(Default)]
pub struct State {
    ready: AtomicBool,
    seen: Mutex<HashMap<String, Arc<SeenMap>>>,
    meta: Mutex<HashMap<String, Arc<ModFile>>>,
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

/// Metadata kept in memory: enough for a dozen big modpacks, a few megabytes.
const MAX_META: usize = 3000;

impl State {
    pub fn ready(&self, ctx: &Ctx) -> Result<()> {
        if !self.ready.load(Ordering::Acquire) {
            ctx.db.migrate(
                "content",
                &["CREATE TABLE content_files (instance TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL,
                       mtime INTEGER NOT NULL, key TEXT NOT NULL, PRIMARY KEY (instance, path)) WITHOUT ROWID;
                   CREATE TABLE content_meta (key TEXT PRIMARY KEY, reader INTEGER NOT NULL, json TEXT NOT NULL);
                   CREATE TABLE content_mixins (key TEXT PRIMARY KEY, parser INTEGER NOT NULL, json TEXT NOT NULL);"],
            )?;
            self.ready.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// Only one operation at a time may change the content of an instance.
    pub async fn guard(&self, instance: &str) -> OwnedMutexGuard<()> {
        let m = self.locks.lock().entry(instance.to_string()).or_default().clone();
        m.lock_owned().await
    }

    pub fn seen(&self, ctx: &Ctx, instance: &str) -> Result<Arc<SeenMap>> {
        if let Some(m) = self.seen.lock().get(instance) {
            return Ok(m.clone());
        }
        let map = ctx.db.with(|c| {
            // What an older reader wrote down is not enough: such files count as new and are read again.
            let mut q = c.prepare(
                "SELECT path, size, mtime, key FROM content_files f WHERE instance = ?1
                 AND EXISTS (SELECT 1 FROM content_meta m WHERE m.key = f.key AND m.reader = ?2)",
            )?;
            let rows = q.query_map((instance, READER_VERSION), |r| {
                Ok((r.get::<_, String>(0)?, Seen { size: r.get::<_, i64>(1)? as u64, mtime: r.get(2)?, key: r.get(3)? }))
            })?;
            Ok(rows.collect::<std::result::Result<SeenMap, _>>()?)
        })?;
        let map = Arc::new(map);
        self.seen.lock().insert(instance.to_string(), map.clone());
        Ok(map)
    }

    /// Replace what is known about an instance. Writes only the difference.
    pub fn set_seen(&self, ctx: &Ctx, instance: &str, new: SeenMap) -> Result<()> {
        let old = self.seen(ctx, instance)?;
        if *old == new {
            return Ok(());
        }
        ctx.db.with(|c| {
            let tx = c.transaction()?;
            for p in old.keys().filter(|p| !new.contains_key(*p)) {
                tx.execute("DELETE FROM content_files WHERE instance = ?1 AND path = ?2", (instance, p))?;
            }
            for (p, s) in new.iter().filter(|(p, s)| old.get(*p) != Some(*s)) {
                tx.execute(
                    "INSERT OR REPLACE INTO content_files(instance, path, size, mtime, key) VALUES(?1, ?2, ?3, ?4, ?5)",
                    (instance, p, s.size as i64, s.mtime, &s.key),
                )?;
            }
            Ok(tx.commit()?)
        })?;
        self.seen.lock().insert(instance.to_string(), Arc::new(new));
        Ok(())
    }

    /// Metadata by key, for as many keys as are known.
    pub fn metas<'a>(&self, ctx: &Ctx, keys: impl Iterator<Item = &'a str>) -> Result<HashMap<String, Arc<ModFile>>> {
        let mut out = HashMap::new();
        let mut missing = Vec::new();
        {
            let mem = self.meta.lock();
            for k in keys.filter(|k| !k.is_empty()) {
                match mem.get(k) {
                    Some(m) => {
                        out.insert(k.to_string(), m.clone());
                    }
                    None => missing.push(k),
                }
            }
        }
        if missing.is_empty() {
            return Ok(out);
        }
        let rows = select(ctx, "SELECT json FROM content_meta WHERE key = ?1 AND reader = ?2", &missing, READER_VERSION)?;
        let mut mem = self.meta.lock();
        for (k, text) in rows {
            if let Ok(m) = serde_json::from_str::<ModFile>(&text) {
                let m = Arc::new(m);
                mem.insert(k.clone(), m.clone());
                out.insert(k, m);
            }
        }
        Ok(out)
    }

    pub fn meta(&self, ctx: &Ctx, key: &str) -> Result<Option<Arc<ModFile>>> {
        Ok(self.metas(ctx, std::iter::once(key))?.remove(key))
    }

    pub fn put_metas(&self, ctx: &Ctx, new: &[(String, Arc<ModFile>)]) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO content_meta(key, reader, json) VALUES(?1, ?2, ?3)";
        insert(ctx, sql, READER_VERSION, new)?;
        let mut mem = self.meta.lock();
        if mem.len() + new.len() > MAX_META {
            mem.clear();
        }
        mem.extend(new.iter().cloned());
        Ok(())
    }

    pub fn mixins<'a>(&self, ctx: &Ctx, keys: impl Iterator<Item = &'a str>) -> Result<HashMap<String, Arc<Vec<ModPatches>>>> {
        let keys: Vec<_> = keys.collect();
        let rows = select(ctx, "SELECT json FROM content_mixins WHERE key = ?1 AND parser = ?2", &keys, PARSER_VERSION)?;
        Ok(rows.into_iter().filter_map(|(k, t)| Some((k, Arc::new(serde_json::from_str(&t).ok()?)))).collect())
    }

    pub fn put_mixins(&self, ctx: &Ctx, new: &[(String, Arc<Vec<ModPatches>>)]) -> Result<()> {
        insert(ctx, "INSERT OR REPLACE INTO content_mixins(key, parser, json) VALUES(?1, ?2, ?3)", PARSER_VERSION, new)
    }
}

fn select(ctx: &Ctx, sql: &str, keys: &[&str], version: i64) -> Result<Vec<(String, String)>> {
    ctx.db.with(|c| {
        let mut q = c.prepare_cached(sql)?;
        let mut out = Vec::new();
        for k in keys {
            if let Some(t) = q.query_row((k, version), |r| r.get::<_, String>(0)).optional()? {
                out.push((k.to_string(), t));
            }
        }
        Ok(out)
    })
}

fn insert<T: Serialize>(ctx: &Ctx, sql: &str, version: i64, new: &[(String, Arc<T>)]) -> Result<()> {
    if new.is_empty() {
        return Ok(());
    }
    // Serialise before taking the connection, which every other crate shares.
    let rows = new.iter().map(|(k, v)| Ok((k, serde_json::to_string(&**v)?))).collect::<Result<Vec<_>>>()?;
    ctx.db.with(|c| {
        let tx = c.transaction()?;
        for (k, json) in &rows {
            tx.execute(sql, (k, version, json))?;
        }
        Ok(tx.commit()?)
    })
}
