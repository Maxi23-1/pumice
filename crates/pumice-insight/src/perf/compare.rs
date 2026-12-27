//! A against B: two runs, or two sets of mods.

use crate::perf::math::{MIN_SAMPLES, mann_whitney, median};
use crate::stats::db::{self, ContentDiff, SessionRow};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct CompareSide {
    /// One run.
    pub session: Option<String>,
    /// Every run with this content. See `contentHash` in `stats.sessions`.
    pub content_hash: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct PerfCompareParams {
    pub instance: String,
    /// Usually the older one.
    pub a: CompareSide,
    pub b: CompareSide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CompareMetric {
    Startup,
    Fps,
    FpsLow,
    Memory,
    GcPause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CompareVerdict {
    /// Fewer than four samples on one side. The values are shown, but they prove nothing.
    NotEnoughData,
    Same,
    ABetter,
    BBetter,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompareRow {
    pub metric: CompareMetric,
    /// `ms`, `fps` or `bytes`.
    pub unit: String,
    pub lower_is_better: bool,
    /// Medians.
    pub a: Option<f64>,
    pub b: Option<f64>,
    pub samples_a: u32,
    pub samples_b: u32,
    pub change_pct: Option<f64>,
    /// Chance that the difference is only noise, 0 to 1.
    pub p: Option<f64>,
    pub verdict: CompareVerdict,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub instance: String,
    pub sessions_a: u32,
    pub sessions_b: u32,
    pub rows: Vec<CompareRow>,
    /// What changed from A to B.
    pub content: ContentDiff,
}

fn side(ctx: &App, instance: &str, s: &CompareSide) -> Result<Vec<SessionRow>> {
    let rows = match (&s.session, &s.content_hash) {
        (Some(id), None) => db::select(ctx, "WHERE instance = ?1 AND session = ?2", &[&instance, id])?,
        (None, Some(h)) => db::select(
            ctx,
            "WHERE instance = ?1 AND content_hash = ?2 AND ended_at IS NOT NULL ORDER BY started_at DESC LIMIT 100",
            &[&instance, h],
        )?,
        _ => return Err(Error::invalid("Each side needs either a session or a content hash")),
    };
    if rows.is_empty() {
        return Err(Error::not_found("There are no recorded runs for one of the sides"));
    }
    Ok(rows)
}

/// Neighbouring seconds look alike, so counting each one would make noise look like proof. Blocks
/// of 20 seconds are close to independent.
fn blocks(series: &[f64]) -> Vec<f64> {
    // The first half minute is the menu and the world loading.
    let v = if series.len() > 90 { &series[30..] } else { series };
    v.chunks(20).filter(|c| c.len() >= 10).filter_map(median).collect()
}

fn fps_samples(ctx: &App, rows: &[SessionRow]) -> Result<Vec<f64>> {
    if let [one] = rows {
        let json: Option<String> = ctx
            .db
            .with(|c| Ok(c.query_row("SELECT fps_series FROM insight_sessions WHERE session = ?1", [&one.session], |r| r.get(0))?))?;
        if let Some(j) = json {
            return Ok(blocks(&serde_json::from_str::<Vec<f64>>(&j)?));
        }
    }
    Ok(rows.iter().filter_map(|r| r.fps_avg).collect())
}

fn row(metric: CompareMetric, unit: &str, a: &[f64], b: &[f64]) -> CompareRow {
    let lower_is_better = !matches!(metric, CompareMetric::Fps | CompareMetric::FpsLow);
    let (ma, mb) = (median(a), median(b));
    let change = ma.zip(mb).filter(|(a, _)| *a != 0.0).map(|(a, b)| b / a - 1.0);
    let enough = a.len() >= MIN_SAMPLES && b.len() >= MIN_SAMPLES;
    let p = if enough { mann_whitney(a, b) } else { None };
    let verdict = match (p, change) {
        (Some(p), Some(c)) if p < 0.05 && c.abs() >= 0.03 => {
            if (c < 0.0) == lower_is_better {
                CompareVerdict::BBetter
            } else {
                CompareVerdict::ABetter
            }
        }
        (Some(_), Some(_)) => CompareVerdict::Same,
        _ => CompareVerdict::NotEnoughData,
    };
    CompareRow {
        metric,
        unit: unit.into(),
        lower_is_better,
        a: ma,
        b: mb,
        samples_a: a.len() as u32,
        samples_b: b.len() as u32,
        change_pct: change.map(|c| (c * 1000.0).round() / 10.0),
        p,
        verdict,
    }
}

pub fn compare(ctx: &App, p: &PerfCompareParams) -> Result<Comparison> {
    let id = ctx.instances.find(&p.instance)?.id.clone();
    let (a, b) = (side(ctx, &id, &p.a)?, side(ctx, &id, &p.b)?);
    let of = |rows: &[SessionRow], f: fn(&SessionRow) -> Option<f64>| rows.iter().filter_map(f).collect::<Vec<f64>>();
    let both = |m, unit, f: fn(&SessionRow) -> Option<f64>| row(m, unit, &of(&a, f), &of(&b, f));
    let rows = vec![
        both(CompareMetric::Startup, "ms", |r| r.startup_ms.map(|v| v as f64)),
        row(CompareMetric::Fps, "fps", &fps_samples(ctx, &a)?, &fps_samples(ctx, &b)?),
        both(CompareMetric::FpsLow, "fps", |r| r.fps_low),
        both(CompareMetric::Memory, "bytes", |r| r.rss_peak.map(|v| v as f64)),
        both(CompareMetric::GcPause, "ms", |r| r.gc_p99_ms),
    ];
    let content = db::diff(&db::items(ctx, &a[0].content_hash)?, &db::items(ctx, &b[0].content_hash)?);
    Ok(Comparison { instance: id, sessions_a: a.len() as u32, sessions_b: b.len() as u32, rows, content })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_need_proof() {
        let r = row(CompareMetric::Startup, "ms", &[30_000.0], &[10_000.0]);
        assert_eq!((r.verdict, r.change_pct), (CompareVerdict::NotEnoughData, Some(-66.7)));
        let r = row(CompareMetric::Startup, "ms", &[30.0, 31.0, 32.0, 33.0], &[20.0, 21.0, 22.0, 23.0]);
        assert_eq!(r.verdict, CompareVerdict::BBetter);
        let r = row(CompareMetric::Fps, "fps", &[60.0, 61.0, 62.0, 63.0], &[50.0, 51.0, 52.0, 53.0]);
        assert_eq!(r.verdict, CompareVerdict::ABetter);
        let r = row(CompareMetric::Fps, "fps", &[60.0, 50.0, 62.0, 53.0], &[61.0, 51.0, 52.0, 63.0]);
        assert_eq!(r.verdict, CompareVerdict::Same);
    }

    #[test]
    fn seconds_are_grouped() {
        assert_eq!(blocks(&[60.0; 130]).len(), 5);
        assert!(blocks(&[60.0; 5]).is_empty());
    }
}
