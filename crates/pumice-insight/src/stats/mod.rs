//! `stats.*`: play time and what happened in each run.

pub mod db;
pub mod tracker;
pub mod trends;

use crate::perf::math::median;
use db::SessionRow;
use pumice_base::chrono::{DateTime, Local, NaiveDate, TimeZone};
use pumice_base::prelude::*;
use pumice_base::rusqlite;
use std::collections::BTreeMap;
use trends::{Trend, TrendMetric};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatsOverviewParams {
    /// Days of the heat map, counting today. 365 by default.
    #[serde(default = "year")]
    pub days: u32,
}
fn year() -> u32 {
    365
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub play_secs: u64,
    pub sessions: u32,
    pub crashes: u32,
    pub longest_secs: u64,
    /// Median of the time to the main menu.
    pub startup_ms: Option<i64>,
    pub first_at: Option<i64>,
    pub last_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Streaks {
    /// Days in a row up to today or yesterday.
    pub current: u32,
    pub longest: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DayStat {
    /// `2026-12-27`, in the time zone of this computer.
    pub date: String,
    pub secs: u64,
    pub sessions: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TopItem {
    /// Instance id, world folder or server address.
    pub id: String,
    pub name: String,
    /// Instance of a world. Null for instances and servers.
    pub instance: Option<String>,
    pub play_secs: u64,
    pub visits: u32,
    pub last_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatsOverview {
    pub totals: Totals,
    pub streaks: Streaks,
    /// Only days with play time, oldest first.
    pub days: Vec<DayStat>,
    pub instances: Vec<TopItem>,
    pub worlds: Vec<TopItem>,
    pub servers: Vec<TopItem>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct StatsInstanceParams {
    pub instance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatsInstance {
    pub instance: String,
    pub totals: Totals,
    pub streaks: Streaks,
    pub days: Vec<DayStat>,
    pub worlds: Vec<TopItem>,
    pub servers: Vec<TopItem>,
    /// Crash causes and how often each one happened.
    pub crash_causes: BTreeMap<String, u32>,
    /// Medians over the last runs.
    pub fps_avg: Option<f64>,
    pub rss_peak: Option<u64>,
    pub recent: Vec<SessionRow>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct StatsSessionsParams {
    pub instance: Option<String>,
    pub crashed_only: bool,
    pub offset: u32,
    /// 50 by default, 500 at most.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    /// `world` or `server`.
    pub kind: String,
    pub name: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SessionItem {
    #[serde(flatten)]
    pub session: SessionRow,
    pub visits: Vec<Visit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SessionPage {
    pub total: u32,
    /// Newest first.
    pub items: Vec<SessionItem>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct StatsTrendsParams {
    pub instance: String,
    /// Runs to look at. 60 by default, 500 at most.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StatsTrends {
    pub instance: String,
    pub trends: Vec<Trend>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    #[default]
    Json,
    Csv,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StatsExportParams {
    pub format: ExportFormat,
    pub instance: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatsExport {
    pub file_name: String,
    pub count: u32,
    /// Contents of the file.
    pub data: String,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StatsDeleteParams {
    pub session: Option<String>,
    pub instance: Option<String>,
    /// Only runs that started before this moment.
    pub before: Option<i64>,
    /// Required to delete everything.
    pub all: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StatsDeleted {
    pub deleted: u32,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StatsRecentParams {
    /// 8 by default, 50 at most.
    pub limit: Option<u32>,
}

/// A world or server and the instance it was last played with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecentTarget {
    pub instance: String,
    /// `world` or `server`.
    pub kind: String,
    /// World folder or server address.
    pub target: String,
    pub last_at: i64,
}

macro_rules! method {
    ($r:ident, $name:literal, $scope:ident, $doc:literal, $p:ty, $f:path) => {
        $r.add($name, Scope::$scope, $doc, |ctx, p: $p| async move {
            fsx::blocking(move || {
                tracker::repair_lazily(&ctx)?;
                $f(&ctx, p)
            })
            .await
        })
    };
}

pub fn register(r: &mut Registry) {
    method!(
        r,
        "stats.overview",
        GameLogs,
        "Play time totals, streaks, activity per day and most played instances, worlds and servers.",
        StatsOverviewParams,
        overview
    );
    method!(r, "stats.instance", GameLogs, "Statistics of one instance.", StatsInstanceParams, instance);
    method!(r, "stats.recent", GameLogs, "Worlds and servers played lately, newest first.", StatsRecentParams, recent);
    method!(r, "stats.sessions", GameLogs, "List recorded runs, newest first.", StatsSessionsParams, sessions);
    method!(
        r,
        "stats.trends",
        GameLogs,
        "How start-up time, frame rate and memory change over the runs of an instance, and which change of mods made them worse.",
        StatsTrendsParams,
        trends
    );
    method!(r, "stats.export", GameLogs, "Export recorded runs as JSON or CSV.", StatsExportParams, export);
    method!(
        r,
        "stats.delete",
        GameLogs,
        "Delete recorded runs: one, those of an instance, those before a date, or all.",
        StatsDeleteParams,
        delete
    )
    .destructive();
}

fn local(ms: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms).earliest().unwrap_or_else(Local::now)
}

/// Spread a run over the local days it touched, in proportion.
fn split_days(r: &SessionRow, days: &mut BTreeMap<NaiveDate, (f64, u32)>) {
    let from = r.spawned_at.unwrap_or(r.started_at);
    let to = r.ended_at.unwrap_or(r.last_beat).max(from + 1);
    let first = local(from).date_naive();
    days.entry(first).or_default().1 += 1;
    let mut start = from;
    let mut day = first;
    while start < to {
        let Some(next) = day.succ_opt() else { break };
        let end = next
            .and_hms_opt(0, 0, 0)
            .and_then(|m| Local.from_local_datetime(&m).earliest())
            // Midnight does not exist on some daylight saving days.
            .map_or(start + 86_400_000, |d| d.timestamp_millis())
            .max(start + 1)
            .min(to);
        days.entry(day).or_default().0 += r.active_secs as f64 * (end - start) as f64 / (to - from) as f64;
        (start, day) = (end, next);
    }
}

fn day_stats(rows: &[SessionRow]) -> BTreeMap<NaiveDate, (f64, u32)> {
    let mut m = BTreeMap::new();
    rows.iter().for_each(|r| split_days(r, &mut m));
    m
}

fn streaks(days: impl Iterator<Item = NaiveDate>, today: NaiveDate) -> Streaks {
    let mut s = Streaks::default();
    let (mut run, mut last) = (0, None::<NaiveDate>);
    for d in days {
        run = if last.and_then(|l| l.succ_opt()) == Some(d) { run + 1 } else { 1 };
        s.longest = s.longest.max(run);
        last = Some(d);
    }
    if last.is_some_and(|l| l == today || l.succ_opt() == Some(today)) {
        s.current = run;
    }
    s
}

fn to_days(m: &BTreeMap<NaiveDate, (f64, u32)>, limit: u32) -> Vec<DayStat> {
    let from = Local::now().date_naive() - pumice_base::chrono::Days::new(limit.clamp(1, 36_500) as u64 - 1);
    m.range(from..).map(|(d, (secs, n))| DayStat { date: d.to_string(), secs: secs.round() as u64, sessions: *n }).collect()
}

fn totals(rows: &[SessionRow]) -> Totals {
    let starts: Vec<f64> = rows.iter().filter_map(|r| r.startup_ms).map(|v| v as f64).collect();
    Totals {
        play_secs: rows.iter().map(|r| r.active_secs).sum(),
        sessions: rows.len() as u32,
        crashes: rows.iter().filter(|r| r.crashed).count() as u32,
        longest_secs: rows.iter().map(|r| r.active_secs).max().unwrap_or(0),
        startup_ms: median(&starts).map(|v| v as i64),
        first_at: rows.iter().map(|r| r.started_at).min(),
        last_at: rows.iter().map(|r| r.ended_at.unwrap_or(r.last_beat)).max(),
    }
}

fn places(ctx: &App, kind: &str, instance: Option<&str>) -> Result<Vec<TopItem>> {
    // A world belongs to its instance; a server is the same one from everywhere.
    let group = if kind == "world" { "v.name, s.instance" } else { "v.name" };
    let sql = format!(
        "SELECT v.name, s.instance, SUM(COALESCE(v.ended_at, s.last_beat) - v.started_at) / 1000, COUNT(*), MAX(COALESCE(v.ended_at, s.last_beat))
         FROM insight_visits v JOIN insight_sessions s USING(session)
         WHERE v.kind = ?1 AND v.name <> '' AND (?2 IS NULL OR s.instance = ?2) GROUP BY {group} ORDER BY 3 DESC LIMIT 20"
    );
    ctx.db.with(|c| {
        let mut q = c.prepare(&sql)?;
        let rows = q.query_map((kind, instance), |r| {
            let name: String = r.get(0)?;
            Ok(TopItem {
                id: name.clone(),
                name,
                instance: if kind == "world" { Some(r.get(1)?) } else { None },
                play_secs: r.get::<_, i64>(2)?.max(0) as u64,
                visits: r.get(3)?,
                last_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn recent(ctx: &App, p: StatsRecentParams) -> Result<Vec<RecentTarget>> {
    let limit = p.limit.unwrap_or(8).clamp(1, 50);
    // With a bare MAX, SQLite takes the other columns from the row that holds the maximum.
    let sql = "SELECT s.instance, v.kind, v.name, MAX(COALESCE(v.ended_at, s.last_beat)) FROM insight_visits v JOIN insight_sessions s USING(session)
         WHERE v.name <> '' GROUP BY v.kind, v.name, CASE v.kind WHEN 'world' THEN s.instance END ORDER BY 4 DESC LIMIT ?1";
    ctx.db.with(|c| {
        let mut q = c.prepare(sql)?;
        let rows =
            q.query_map([limit], |r| Ok(RecentTarget { instance: r.get(0)?, kind: r.get(1)?, target: r.get(2)?, last_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn overview(ctx: &App, p: StatsOverviewParams) -> Result<StatsOverview> {
    let rows = db::select(ctx, "ORDER BY started_at", &[])?;
    let days = day_stats(&rows);
    let mut by: BTreeMap<&str, TopItem> = BTreeMap::new();
    for r in &rows {
        let e = by.entry(&r.instance).or_insert_with(|| TopItem {
            id: r.instance.clone(),
            name: ctx.instances.get(&r.instance).map(|i| i.name.clone()).unwrap_or_else(|_| r.instance.clone()),
            instance: None,
            play_secs: 0,
            visits: 0,
            last_at: 0,
        });
        e.play_secs += r.active_secs;
        e.visits += 1;
        e.last_at = e.last_at.max(r.ended_at.unwrap_or(r.last_beat));
    }
    let mut instances: Vec<TopItem> = by.into_values().collect();
    instances.sort_by_key(|t| std::cmp::Reverse(t.play_secs));
    instances.truncate(20);
    Ok(StatsOverview {
        totals: totals(&rows),
        streaks: streaks(days.keys().copied(), Local::now().date_naive()),
        days: to_days(&days, p.days),
        instances,
        worlds: places(ctx, "world", None)?,
        servers: places(ctx, "server", None)?,
    })
}

pub fn instance(ctx: &App, p: StatsInstanceParams) -> Result<StatsInstance> {
    let id = ctx.instances.find(&p.instance)?.id.clone();
    let rows = db::select(ctx, "WHERE instance = ?1 ORDER BY started_at", &[&id])?;
    let days = day_stats(&rows);
    let mut causes = BTreeMap::new();
    for r in rows.iter().filter_map(|r| r.rule_id.as_ref()) {
        *causes.entry(r.clone()).or_insert(0) += 1;
    }
    let recent: Vec<SessionRow> = rows.iter().rev().take(10).cloned().collect();
    let med = |f: fn(&SessionRow) -> Option<f64>| median(&recent.iter().filter_map(f).collect::<Vec<_>>());
    Ok(StatsInstance {
        totals: totals(&rows),
        streaks: streaks(days.keys().copied(), Local::now().date_naive()),
        days: to_days(&days, 365),
        worlds: places(ctx, "world", Some(&id))?,
        servers: places(ctx, "server", Some(&id))?,
        crash_causes: causes,
        fps_avg: med(|r| r.fps_avg),
        rss_peak: med(|r| r.rss_peak.map(|v| v as f64)).map(|v| v as u64),
        recent,
        instance: id,
    })
}

fn visits(ctx: &App, session: &str) -> Result<Vec<Visit>> {
    ctx.db.with(|c| {
        let mut q = c.prepare_cached("SELECT kind, name, started_at, ended_at FROM insight_visits WHERE session = ?1 ORDER BY id")?;
        let rows =
            q.query_map([session], |r| Ok(Visit { kind: r.get(0)?, name: r.get(1)?, started_at: r.get(2)?, ended_at: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

pub fn sessions(ctx: &App, p: StatsSessionsParams) -> Result<SessionPage> {
    let id = p.instance.map(|i| ctx.instances.find(&i).map(|i| i.id.clone())).transpose()?;
    let filter = "(?1 IS NULL OR instance = ?1) AND (?2 = 0 OR crashed = 1)";
    let limit = p.limit.unwrap_or(50).min(500);
    let rows = db::select(
        ctx,
        &format!("WHERE {filter} ORDER BY started_at DESC LIMIT ?3 OFFSET ?4"),
        &[&id, &p.crashed_only, &limit, &p.offset],
    )?;
    let total = ctx.db.with(|c| {
        Ok(c.query_row(&format!("SELECT COUNT(*) FROM insight_sessions WHERE {filter}"), (&id, p.crashed_only), |r| r.get(0))?)
    })?;
    let items = rows.into_iter().map(|s| Ok(SessionItem { visits: visits(ctx, &s.session)?, session: s })).collect::<Result<_>>()?;
    Ok(SessionPage { total, items })
}

pub fn trends(ctx: &App, p: StatsTrendsParams) -> Result<StatsTrends> {
    let id = ctx.instances.find(&p.instance)?.id.clone();
    let limit = p.limit.unwrap_or(60).min(500);
    let mut rows = db::select(ctx, "WHERE instance = ?1 AND ended_at IS NOT NULL ORDER BY started_at DESC LIMIT ?2", &[&id, &limit])?;
    rows.reverse();
    let trends = [TrendMetric::Startup, TrendMetric::Fps, TrendMetric::Memory]
        .iter()
        .map(|m| trends::trend(ctx, *m, &rows))
        .collect::<Result<_>>()?;
    Ok(StatsTrends { instance: id, trends })
}

pub fn export(ctx: &App, p: StatsExportParams) -> Result<StatsExport> {
    let id = p.instance.map(|i| ctx.instances.find(&i).map(|i| i.id.clone())).transpose()?;
    let rows = db::select(ctx, "WHERE ?1 IS NULL OR instance = ?1 ORDER BY started_at", &[&id])?;
    let count = rows.len() as u32;
    let (ext, data) = match p.format {
        ExportFormat::Json => {
            let items =
                rows.into_iter().map(|s| Ok(SessionItem { visits: visits(ctx, &s.session)?, session: s })).collect::<Result<Vec<_>>>()?;
            ("json", serde_json::to_string_pretty(&items)?)
        }
        ExportFormat::Csv => ("csv", csv(&rows)?),
    };
    Ok(StatsExport { file_name: format!("pumice-stats.{ext}"), count, data })
}

fn csv(rows: &[SessionRow]) -> Result<String> {
    let cell = |v: &Value| {
        let s = match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        // A leading sign would be run as a formula by spreadsheets.
        let s = if v.is_string() && s.starts_with(['=', '+', '-', '@', '\t']) { format!("'{s}") } else { s };
        if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    let mut out = String::new();
    let head = serde_json::to_value(SessionRow::default())?;
    let keys: Vec<String> = head.as_object().into_iter().flat_map(|o| o.keys().cloned()).collect();
    out.push_str(&keys.join(","));
    out.push_str("\r\n");
    for r in rows {
        let v = serde_json::to_value(r)?;
        out.push_str(&keys.iter().map(|k| cell(&v[k])).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    Ok(out)
}

pub fn delete(ctx: &App, p: StatsDeleteParams) -> Result<StatsDeleted> {
    if p.session.is_none() && p.instance.is_none() && p.before.is_none() && !p.all {
        return Err(Error::invalid("Say what to delete").hint("Give a session, an instance or a date, or set `all`."));
    }
    // The instance may be gone already, so an unknown name is used as an id.
    let id = p.instance.map(|i| ctx.instances.find(&i).map(|x| x.id.clone()).unwrap_or(i));
    let deleted = ctx.db.with(|c| {
        let n = c.execute(
            "DELETE FROM insight_sessions WHERE ended_at IS NOT NULL AND (?1 IS NULL OR session = ?1) AND (?2 IS NULL OR instance = ?2) AND (?3 IS NULL OR started_at < ?3)",
            (&p.session, &id, p.before),
        )?;
        c.execute("DELETE FROM insight_content WHERE hash NOT IN (SELECT content_hash FROM insight_sessions)", [])?;
        Ok(n as u32)
    })?;
    Ok(StatsDeleted { deleted })
}

#[cfg(test)]
mod tests;
