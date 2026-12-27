//! Queries on the session tables.

use crate::store;
use pumice_base::content::{ContentKind, ContentLock, DISABLED};
use pumice_base::prelude::*;
use pumice_base::rusqlite::{self, OptionalExtension, Row, params};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionRow {
    pub session: String,
    pub instance: String,
    pub started_at: i64,
    pub spawned_at: Option<i64>,
    /// When the main menu or a world was reached.
    pub ready_at: Option<i64>,
    /// Null while the game runs.
    pub ended_at: Option<i64>,
    #[serde(skip)]
    pub last_beat: i64,
    pub active_secs: u64,
    /// From the start of the process to the main menu.
    pub startup_ms: Option<i64>,
    pub exit_code: Option<i32>,
    pub crashed: bool,
    pub killed: bool,
    /// The launcher was closed before the game, so the end is an estimate.
    pub repaired: bool,
    /// Best crash diagnosis.
    pub rule_id: Option<String>,
    pub crash_report: Option<String>,
    pub rss_peak: Option<u64>,
    pub rss_avg: Option<u64>,
    pub heap_peak: Option<u64>,
    pub heap_avg: Option<u64>,
    pub heap_max: Option<u64>,
    pub cpu_avg: Option<f64>,
    pub cpu_peak: Option<f64>,
    pub fps_avg: Option<f64>,
    /// The worst second in a hundred.
    pub fps_low: Option<f64>,
    pub gc_p99_ms: Option<f64>,
    pub gc_max_ms: Option<f64>,
    pub gc_total_ms: Option<f64>,
    /// Memory still in use after cleaning, in bytes.
    pub live_set: Option<u64>,
    pub mod_count: u32,
    /// Same hash, same files. Lets two runs be compared.
    pub content_hash: String,
    pub jvm_preset: String,
    pub mc_version: String,
    pub loader: String,
}

const COLS: &str = "session, instance, started_at, spawned_at, ready_at, ended_at, last_beat, active_ms, exit_code, crashed, killed, repaired, rule_id, crash_report, rss_peak, rss_avg, heap_peak, heap_avg, heap_max, cpu_avg, cpu_peak, fps_avg, fps_low, gc_p99_ms, gc_max_ms, gc_total_ms, live_set, mod_count, content_hash, jvm_preset, mc_version, loader";

fn map(r: &Row) -> rusqlite::Result<SessionRow> {
    let u = |i: usize| -> rusqlite::Result<Option<u64>> { Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64)) };
    let (spawned_at, ready_at): (Option<i64>, Option<i64>) = (r.get(3)?, r.get(4)?);
    Ok(SessionRow {
        session: r.get(0)?,
        instance: r.get(1)?,
        started_at: r.get(2)?,
        spawned_at,
        ready_at,
        ended_at: r.get(5)?,
        last_beat: r.get(6)?,
        active_secs: r.get::<_, i64>(7)?.max(0) as u64 / 1000,
        startup_ms: spawned_at.zip(ready_at).map(|(s, r)| r - s).filter(|d| *d > 0),
        exit_code: r.get(8)?,
        crashed: r.get(9)?,
        killed: r.get(10)?,
        repaired: r.get(11)?,
        rule_id: r.get(12)?,
        crash_report: r.get(13)?,
        rss_peak: u(14)?,
        rss_avg: u(15)?,
        heap_peak: u(16)?,
        heap_avg: u(17)?,
        heap_max: u(18)?,
        cpu_avg: r.get(19)?,
        cpu_peak: r.get(20)?,
        fps_avg: r.get(21)?,
        fps_low: r.get(22)?,
        gc_p99_ms: r.get(23)?,
        gc_max_ms: r.get(24)?,
        gc_total_ms: r.get(25)?,
        live_set: u(26)?,
        mod_count: r.get(27)?,
        content_hash: r.get(28)?,
        jvm_preset: r.get(29)?,
        mc_version: r.get(30)?,
        loader: r.get(31)?,
    })
}

/// Rows with a `WHERE ... ORDER BY ... LIMIT ...` tail.
pub fn select(ctx: &App, tail: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<SessionRow>> {
    store::ensure(ctx)?;
    ctx.db.with(|c| {
        let mut q = c.prepare_cached(&format!("SELECT {COLS} FROM insight_sessions {tail}"))?;
        let rows = q.query_map(args, map)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    })
}

pub fn get(ctx: &App, session: &str) -> Result<Option<SessionRow>> {
    Ok(select(ctx, "WHERE session = ?1", &[&session])?.pop())
}

pub fn latest(ctx: &App, instance: &str) -> Result<Option<SessionRow>> {
    Ok(select(ctx, "WHERE instance = ?1 ORDER BY started_at DESC LIMIT 1", &[&instance])?.pop())
}

/// Folder of the last world played in an instance.
pub fn last_world(ctx: &App, instance: &str) -> Option<String> {
    store::ensure(ctx).ok()?;
    ctx.db
        .with(|c| {
            Ok(c.query_row(
                "SELECT v.name FROM insight_visits v JOIN insight_sessions s USING(session) WHERE s.instance = ?1 AND v.kind = 'world' ORDER BY v.id DESC LIMIT 1",
                [instance],
                |r| r.get(0),
            )
            .optional()?)
        })
        .ok()?
}

/// One file in the fingerprint of an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContentItem {
    pub path: String,
    pub name: String,
    pub version: String,
    /// Hash, or size when the launcher has not hashed the file.
    pub mark: String,
}

/// What is switched on in an instance, and a hash of it. Reads the lock file and one directory,
/// never the jars.
pub fn content_of(ctx: &App, inst: &Instance) -> (String, Vec<ContentItem>) {
    let lock = ContentLock::load(ctx, &inst.id).unwrap_or_default();
    let mut items: BTreeMap<String, ContentItem> = BTreeMap::new();
    for e in &lock.entries {
        if e.enabled && matches!(e.kind, ContentKind::Mod | ContentKind::Shaderpack | ContentKind::Resourcepack) {
            items.insert(
                e.path.clone(),
                ContentItem { path: e.path.clone(), name: e.name.clone(), version: e.version.clone(), mark: e.sha1.clone() },
            );
        }
    }
    // The folder decides which mods load, whatever the lock says.
    let mut on_disk = std::collections::HashSet::new();
    for f in std::fs::read_dir(ctx.paths.game_dir(&inst.id).join("mods")).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.ends_with(DISABLED) || !name.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let path = format!("mods/{name}");
        items.entry(path.clone()).or_insert_with(|| ContentItem {
            path: path.clone(),
            name: name.trim_end_matches(".jar").into(),
            version: String::new(),
            mark: f.metadata().map(|m| m.len()).unwrap_or(0).to_string(),
        });
        on_disk.insert(path);
    }
    items.retain(|p, _| !p.starts_with("mods/") || on_disk.contains(p));
    // FNV-1a: only equality matters, and only between runs of one user.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |s: &str| {
        for b in s.bytes().chain([0]) {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    eat(&inst.mc_version);
    if let Some(l) = &inst.loader {
        eat(l.kind.as_str());
        eat(&l.version);
    }
    for i in items.values() {
        eat(&i.path);
        eat(&i.mark);
    }
    (format!("{h:016x}"), items.into_values().collect())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ContentDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// `Sodium 0.6.0 → 0.6.1`
    pub updated: Vec<String>,
}

pub fn items(ctx: &App, hash: &str) -> Result<Vec<ContentItem>> {
    store::ensure(ctx)?;
    let json: Option<String> =
        ctx.db.with(|c| Ok(c.query_row("SELECT items FROM insight_content WHERE hash = ?1", [hash], |r| r.get(0)).optional()?))?;
    Ok(json.map(|j| serde_json::from_str(&j)).transpose()?.unwrap_or_default())
}

pub fn diff(before: &[ContentItem], after: &[ContentItem]) -> ContentDiff {
    let label = |i: &ContentItem| format!("{} {}", i.name, i.version).trim().to_string();
    let key = |i: &ContentItem| (i.path.split('/').next().unwrap_or("").to_string(), i.name.to_lowercase());
    let mut d = ContentDiff::default();
    let mut old: Vec<&ContentItem> = before.iter().filter(|b| !after.contains(b)).collect();
    for a in after.iter().filter(|a| !before.contains(a)) {
        match old.iter().position(|b| b.path == a.path || key(b) == key(a)) {
            Some(i) => {
                let b = old.remove(i);
                d.updated.push(if b.version == a.version { label(a) } else { format!("{} {} → {}", a.name, b.version, a.version) });
            }
            None => d.added.push(label(a)),
        }
    }
    d.removed = old.into_iter().map(label).collect();
    d
}

/// Numbers known at one moment of a run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Beat {
    pub at: i64,
    pub active_ms: i64,
    pub ready_at: Option<i64>,
    pub rss: (Option<u64>, Option<u64>),
    pub heap: (Option<u64>, Option<u64>),
    pub heap_max: Option<u64>,
    pub cpu: (Option<f64>, Option<f64>),
}

pub fn begin(ctx: &App, session: &str, inst: &Instance, started: i64, spawned: Option<i64>, now: i64) -> Result<()> {
    store::ensure(ctx)?;
    let (hash, items) = content_of(ctx, inst);
    let mods = items.iter().filter(|i| i.path.starts_with("mods/")).count() as i64;
    let preset = inst.overrides.jvm_preset.clone().unwrap_or_else(|| ctx.settings.get().game.jvm_preset.clone());
    let loader = inst.loader.as_ref().map(|l| format!("{} {}", l.kind.as_str(), l.version).trim().to_string()).unwrap_or_default();
    let json = serde_json::to_string(&items)?;
    ctx.db.with(|c| {
        let tx = c.transaction()?;
        tx.execute("INSERT OR IGNORE INTO insight_content(hash, items) VALUES(?1, ?2)", (&hash, &json))?;
        tx.execute(
            "INSERT OR IGNORE INTO insight_sessions(session, instance, started_at, spawned_at, last_beat, mod_count, content_hash, jvm_preset, mc_version, loader)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![session, inst.id, started, spawned, now, mods, hash, preset, inst.mc_version, loader],
        )?;
        Ok(tx.commit()?)
    })
}

pub fn beat(ctx: &App, session: &str, b: &Beat) -> Result<()> {
    let i = |v: Option<u64>| v.map(|v| v as i64);
    ctx.db.with(|c| {
        c.prepare_cached(
            "UPDATE insight_sessions SET last_beat = ?2, active_ms = ?3, ready_at = COALESCE(ready_at, ?4), rss_peak = ?5, rss_avg = ?6,
             heap_peak = ?7, heap_avg = ?8, heap_max = ?9, cpu_peak = ?10, cpu_avg = ?11 WHERE session = ?1",
        )?
        .execute(params![
            session,
            b.at,
            b.active_ms,
            b.ready_at,
            i(b.rss.0),
            i(b.rss.1),
            i(b.heap.0),
            i(b.heap.1),
            i(b.heap_max),
            b.cpu.0,
            b.cpu.1
        ])?;
        Ok(())
    })
}

#[derive(Debug, Clone, Default)]
pub struct End {
    pub at: i64,
    pub exit_code: Option<i32>,
    pub crashed: bool,
    pub killed: bool,
    pub crash_report: Option<String>,
    pub repaired: bool,
}

/// Close a run and add its time to the instance. Safe to call twice: only the first call counts.
pub fn finish(ctx: &App, session: &str, e: &End) -> Result<()> {
    let row = ctx.db.with(|c| {
        let tx = c.transaction()?;
        let first = tx.execute(
            "UPDATE insight_sessions SET ended_at = ?2, exit_code = ?3, crashed = ?4, killed = ?5, crash_report = ?6, repaired = ?7, counted = 1
             WHERE session = ?1 AND ended_at IS NULL",
            params![session, e.at, e.exit_code, e.crashed, e.killed, e.crash_report, e.repaired],
        )?;
        tx.execute("UPDATE insight_visits SET ended_at = MAX(started_at, ?2) WHERE session = ?1 AND ended_at IS NULL", (session, e.at))?;
        let row: Option<(String, i64)> = if first == 1 {
            Some(tx.query_row("SELECT instance, active_ms FROM insight_sessions WHERE session = ?1", [session], |r| Ok((r.get(0)?, r.get(1)?)))?)
        } else {
            None
        };
        tx.commit()?;
        Ok(row)
    })?;
    if let Some((instance, ms)) = row {
        // The instance may have been deleted while the game was running.
        let _ = ctx.instances.update(&instance, |i| {
            i.play_time_secs += ms.max(0) as u64 / 1000;
            i.last_played = Some(i.last_played.unwrap_or(0).max(e.at));
            i.launches += 1;
        });
    }
    Ok(())
}

/// Close runs whose launcher went away. `live` are the ones this process is following.
pub fn repair(ctx: &App, live: &[String], now: i64) -> Result<usize> {
    let open = select(ctx, "WHERE ended_at IS NULL AND last_beat < ?1", &[&(now - 3 * 60_000)])?;
    let mut n = 0;
    for r in open.iter().filter(|r| !live.contains(&r.session)) {
        finish(ctx, &r.session, &End { at: r.last_beat, repaired: true, ..Default::default() })?;
        n += 1;
    }
    Ok(n)
}

pub fn visit_begin(ctx: &App, session: &str, kind: &str, name: &str, at: i64) -> Result<i64> {
    ctx.db.with(|c| {
        c.execute("INSERT INTO insight_visits(session, kind, name, started_at) VALUES(?1, ?2, ?3, ?4)", (session, kind, name, at))?;
        Ok(c.last_insert_rowid())
    })
}

/// `name` replaces the first guess when a better one was found. A world without any name is dropped.
pub fn visit_end(ctx: &App, id: i64, name: Option<&str>, at: i64) -> Result<()> {
    ctx.db.with(|c| {
        c.execute("UPDATE insight_visits SET ended_at = MAX(started_at, ?2), name = COALESCE(?3, name) WHERE id = ?1", (id, at, name))?;
        c.execute("DELETE FROM insight_visits WHERE id = ?1 AND name = ''", [id])?;
        Ok(())
    })
}
