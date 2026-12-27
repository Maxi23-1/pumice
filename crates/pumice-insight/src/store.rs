//! Tables of this crate.

use pumice_base::Result;
use pumice_base::app::App;
use std::sync::atomic::{AtomicBool, Ordering};

const STEPS: &[&str] = &[
    "
CREATE TABLE insight_sessions (
  session TEXT PRIMARY KEY, instance TEXT NOT NULL,
  started_at INTEGER NOT NULL, spawned_at INTEGER, ready_at INTEGER, ended_at INTEGER, last_beat INTEGER NOT NULL,
  active_ms INTEGER NOT NULL DEFAULT 0, exit_code INTEGER, crashed INTEGER NOT NULL DEFAULT 0, killed INTEGER NOT NULL DEFAULT 0,
  repaired INTEGER NOT NULL DEFAULT 0, counted INTEGER NOT NULL DEFAULT 0, rule_id TEXT, crash_report TEXT,
  rss_peak INTEGER, rss_avg INTEGER, heap_peak INTEGER, heap_avg INTEGER, heap_max INTEGER, cpu_avg REAL, cpu_peak REAL,
  fps_avg REAL, fps_low REAL, fps_series TEXT, gc_p99_ms REAL, gc_max_ms REAL, gc_total_ms REAL, live_set INTEGER,
  mod_count INTEGER NOT NULL DEFAULT 0, content_hash TEXT NOT NULL DEFAULT '', jvm_preset TEXT NOT NULL DEFAULT '',
  mc_version TEXT NOT NULL DEFAULT '', loader TEXT NOT NULL DEFAULT '', startup TEXT);
CREATE INDEX insight_sessions_by_instance ON insight_sessions(instance, started_at);
CREATE INDEX insight_sessions_by_start ON insight_sessions(started_at);
CREATE TABLE insight_visits (
  id INTEGER PRIMARY KEY, session TEXT NOT NULL REFERENCES insight_sessions(session) ON DELETE CASCADE,
  kind TEXT NOT NULL, name TEXT NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER);
CREATE INDEX insight_visits_by_session ON insight_visits(session);
CREATE TABLE insight_content (hash TEXT PRIMARY KEY, items TEXT NOT NULL);
CREATE TABLE insight_jars (key TEXT PRIMARY KEY, info TEXT NOT NULL);
",
    "
CREATE TABLE insight_troubles (
  files TEXT NOT NULL, mc_version TEXT NOT NULL, loader TEXT NOT NULL, at INTEGER NOT NULL, tested INTEGER NOT NULL,
  PRIMARY KEY (files, mc_version, loader)) WITHOUT ROWID;
",
];

#[derive(Default)]
struct Ready(AtomicBool);

/// Create the tables on first use, so that start-up never opens the database.
pub fn ensure(ctx: &App) -> Result<()> {
    let ready = ctx.ext::<Ready>();
    if !ready.0.load(Ordering::Acquire) {
        ctx.db.migrate("insight", STEPS)?;
        ready.0.store(true, Ordering::Release);
    }
    Ok(())
}
