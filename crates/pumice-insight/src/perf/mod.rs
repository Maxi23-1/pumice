//! `perf.*`: frame rate, memory cleaning and start-up time, without adding anything to the game.
//!
//! The JVM does the recording. [`jvm_args`] says with which options; files go to
//! `<instance>/insight/runs/<session>/`.

pub mod compare;
pub mod gclog;
pub mod jfr;
pub mod math;
pub mod startup;

use crate::stats::db as sessions;
use compare::{Comparison, PerfCompareParams};
use gclog::GcReport;
use jfr::{Recording, Sample};
use pumice_base::prelude::*;
use startup::StartupReport;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PerfRunParams {
    pub instance: String,
    /// The most recent run with data by default.
    #[serde(default)]
    pub session: Option<String>,
}

/// What the JVM recorded in one run.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PerfRecording {
    pub session: String,
    pub gc: Option<GcReport>,
    /// Null when the run was not recorded.
    pub recording: Option<Recording>,
    pub fps_avg: Option<f64>,
    /// The worst second in a hundred.
    pub fps_low: Option<f64>,
}

pub fn register(r: &mut Registry) {
    r.add(
        "perf.startup",
        Scope::GameLogs,
        "Split the start-up time into stages, with the longest silences and the slowest mods.",
        |ctx, p: PerfRunParams| async move {
            fsx::blocking(move || -> Result<StartupReport> {
                crate::store::ensure(&ctx)?;
                startup::load(&ctx, &ctx.instances.find(&p.instance)?.id, p.session.as_deref())
            })
            .await
        },
    );
    r.add(
        "perf.recording",
        Scope::GameLogs,
        "Frame rate history and memory cleaning of one run, with a recommended memory size.",
        |ctx, p: PerfRunParams| async move { fsx::blocking(move || recording(&ctx, &p)).await },
    );
    r.add(
        "perf.compare",
        Scope::GameLogs,
        "Compare two runs, or the runs of two sets of mods: start-up, frame rate, memory and pauses.",
        |ctx, p: PerfCompareParams| async move { fsx::blocking(move || -> Result<Comparison> { compare::compare(&ctx, &p) }).await },
    );
}

/// Folder with the recordings of a run.
pub fn run_dir(ctx: &App, instance: &str, session: &str) -> PathBuf {
    ctx.paths.instance(instance).join("insight/runs").join(fsx::sanitize_filename(session))
}

/// Only what [`jfr`] reads. Packet and chunk events are off: they are many and cost time.
const JFC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<configuration version="2.0" label="Pumice" description="Frame rate and memory" provider="Pumice">
  <event name="jdk.GCHeapSummary"><setting name="enabled">true</setting></event>
  <event name="jdk.GarbageCollection"><setting name="enabled">true</setting><setting name="threshold">0 ms</setting></event>
  <event name="jdk.CPULoad"><setting name="enabled">true</setting><setting name="period">5 s</setting></event>
  <event name="minecraft.ClientFps"><setting name="enabled">true</setting><setting name="period">1 s</setting></event>
  <event name="minecraft.ServerTickTime"><setting name="enabled">true</setting><setting name="period">1 s</setting></event>
  <event name="minecraft.PacketReceived"><setting name="enabled">false</setting></event>
  <event name="minecraft.PacketSent"><setting name="enabled">false</setting></event>
  <event name="minecraft.NetworkSummary"><setting name="enabled">false</setting></event>
  <event name="minecraft.ChunkGeneration"><setting name="enabled">false</setting></event>
  <event name="minecraft.StructureGeneration"><setting name="enabled">false</setting></event>
  <event name="minecraft.ChunkRegionRead"><setting name="enabled">false</setting></event>
  <event name="minecraft.ChunkRegionWrite"><setting name="enabled">false</setting></event>
</configuration>
"#;

/// JVM options that make a run measurable, and the files they need. Call it before each launch;
/// the process must start with the game folder as its working directory.
///
/// `record` is the "record performance" setting. The GC log is written always because it costs
/// nothing; Java 8 supports neither.
pub fn jvm_args(ctx: &App, instance: &str, session: &str, java_major: u32, record: bool) -> Result<Vec<String>> {
    if java_major < 11 {
        return Ok(vec![]);
    }
    let dir = run_dir(ctx, instance, session);
    std::fs::create_dir_all(&dir)?;
    // Relative, because `-Xlog` splits its argument on colons and the recorder on commas.
    let rel = format!("../insight/runs/{}", fsx::sanitize_filename(session));
    let mut out = vec![format!("-Xlog:gc*:file={rel}/gc.log:uptime,level,tags:filecount=0")];
    if record {
        fsx::write_atomic(&dir.join("rec.jfc"), JFC.as_bytes())?;
        // The repository holds the data of a game that dies before it can write the final file.
        // Without this the recorder greets the player in the log.
        out.push("-Xlog:jfr+startup=error".into());
        out.push(format!("-XX:FlightRecorderOptions=repository={rel}/repo"));
        out.push(format!("-XX:StartFlightRecording=settings={rel}/rec.jfc,filename={rel}/rec.jfr,dumponexit=true,maxsize=64m"));
    }
    Ok(out)
}

/// The final recording, or the pieces left by a process that was killed.
pub fn load_recording(dir: &Path) -> Result<Option<Recording>> {
    let whole = dir.join("rec.jfr");
    if whole.metadata().is_ok_and(|m| m.len() > 0) {
        return jfr::read_file(&whole).map(Some);
    }
    let mut all: Option<Recording> = None;
    let mut parts = vec![];
    for sub in std::fs::read_dir(dir.join("repo")).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(sub.path()).into_iter().flatten().flatten() {
            if f.path().extension().is_some_and(|e| e == "jfr") {
                parts.push(f.path());
            }
        }
    }
    parts.sort();
    for p in parts {
        // The last piece may be half written; keep what the others say.
        let Ok(r) = jfr::read_file(&p) else { continue };
        let a = all.get_or_insert_with(Recording::default);
        a.fps.extend(r.fps);
        a.tick_ms.extend(r.tick_ms);
        a.heap_after_gc.extend(r.heap_after_gc);
        a.gc_pause_ms.extend(r.gc_pause_ms);
        a.cpu_pct.extend(r.cpu_pct);
    }
    Ok(all)
}

/// Frames per second while the player was looking: zeros are the loading screen or a minimised
/// window.
fn played(fps: &[Sample]) -> Vec<f64> {
    fps.iter().map(|s| s.v).filter(|v| *v > 0.0).collect()
}

const KEEP_RUNS: usize = 10;

/// Read the recordings of a finished run into its session.
pub fn record(ctx: &App, instance: &str, session: &str) -> Result<()> {
    let dir = run_dir(ctx, instance, session);
    if dir.is_dir() {
        if let Ok(f) = std::fs::File::open(dir.join("gc.log")) {
            let g = gclog::parse(f)?;
            if g.pauses > 0 {
                let live = g.after_gc_mb.map(|m| (m * 1048576.0) as i64);
                ctx.db.with(|c| {
                    Ok(c.execute(
                        "UPDATE insight_sessions SET gc_p99_ms = ?2, gc_max_ms = ?3, gc_total_ms = ?4, live_set = ?5 WHERE session = ?1",
                        (session, g.p99_ms, g.max_ms, g.total_ms, live),
                    )?)
                })?;
            }
        }
        if let Some(r) = load_recording(&dir)? {
            let fps = played(&r.fps);
            if !fps.is_empty() {
                let series = serde_json::to_string(&fps[..fps.len().min(36_000)])?;
                ctx.db.with(|c| {
                    Ok(c.execute(
                        "UPDATE insight_sessions SET fps_avg = ?2, fps_low = ?3, fps_series = ?4 WHERE session = ?1",
                        (session, math::mean(&fps), math::low_1pct(&fps), series),
                    )?)
                })?;
            }
        }
    }
    prune(&ctx.paths.instance(instance).join("insight/runs"));
    Ok(())
}

/// Recordings are large and their summary is already in the database.
fn prune(runs: &Path) {
    let mut all: Vec<_> =
        std::fs::read_dir(runs).into_iter().flatten().flatten().map(|d| (fsx::mtime_ms(&d.path()).unwrap_or(0), d.path())).collect();
    all.sort();
    for (_, p) in all.iter().take(all.len().saturating_sub(KEEP_RUNS)) {
        let _ = fsx::remove_all(p);
    }
}

fn recording(ctx: &App, p: &PerfRunParams) -> Result<PerfRecording> {
    let id = ctx.instances.find(&p.instance)?.id.clone();
    let rows = match &p.session {
        Some(s) => sessions::get(ctx, s)?.filter(|r| r.instance == id).into_iter().collect(),
        None => sessions::select(ctx, "WHERE instance = ?1 ORDER BY started_at DESC LIMIT 20", &[&id])?,
    };
    let row = rows.into_iter().find(|r| run_dir(ctx, &id, &r.session).is_dir()).ok_or_else(|| {
        Error::not_found("There are no recordings for this instance")
            .hint("Turn on \"Record performance\" in the instance settings and play for a while.")
    })?;
    let dir = run_dir(ctx, &id, &row.session);
    let gc = match std::fs::File::open(dir.join("gc.log")) {
        Ok(f) => Some(gclog::parse(f)?),
        Err(_) => None,
    };
    let recording = load_recording(&dir)?;
    let fps = recording.as_ref().map(|r| played(&r.fps)).unwrap_or_default();
    Ok(PerfRecording { session: row.session, gc, recording, fps_avg: math::mean(&fps), fps_low: math::low_1pct(&fps) })
}
