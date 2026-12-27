//! Is an instance getting slower, and which change of mods started it?

use crate::perf::math::{MIN_SAMPLES, mann_whitney, median};
use crate::stats::db::{self, ContentDiff, SessionRow};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TrendMetric {
    /// Milliseconds from the start of the process to the main menu.
    Startup,
    /// Average frames per second.
    Fps,
    /// Highest memory of the process, in bytes.
    Memory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    NotEnoughData,
    Stable,
    Better,
    Worse,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub session: String,
    pub t: i64,
    pub value: f64,
    pub content_hash: String,
}

/// The change of content after which a metric got clearly worse.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Regression {
    /// First run with the new content.
    pub session: String,
    pub at: i64,
    /// Medians before and after.
    pub before: f64,
    pub after: f64,
    pub change_pct: f64,
    /// Chance that this is only noise, 0 to 1.
    pub p: f64,
    pub content: ContentDiff,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Trend {
    pub metric: TrendMetric,
    pub lower_is_better: bool,
    /// Oldest first.
    pub points: Vec<TrendPoint>,
    pub verdict: Verdict,
    /// Recent runs against the earliest ones, in percent.
    pub change_pct: Option<f64>,
    pub regression: Option<Regression>,
}

/// Smaller differences are not felt by a player.
const NOTICEABLE: f64 = 0.10;
const WINDOW: usize = 10;

fn pct(before: f64, after: f64) -> f64 {
    if before == 0.0 { 0.0 } else { ((after / before - 1.0) * 1000.0).round() / 10.0 }
}

pub fn trend(ctx: &App, metric: TrendMetric, rows: &[SessionRow]) -> Result<Trend> {
    let lower_is_better = metric != TrendMetric::Fps;
    let points: Vec<TrendPoint> = rows
        .iter()
        .filter_map(|r| {
            let value = match metric {
                TrendMetric::Startup => r.startup_ms? as f64,
                TrendMetric::Fps => r.fps_avg?,
                // Short runs never reach their real memory use.
                TrendMetric::Memory => r.rss_peak.filter(|_| r.active_secs >= 120)? as f64,
            };
            Some(TrendPoint { session: r.session.clone(), t: r.started_at, value, content_hash: r.content_hash.clone() })
        })
        .collect();
    let v: Vec<f64> = points.iter().map(|p| p.value).collect();
    let worse = |a: f64, b: f64| if lower_is_better { b > a } else { b < a };
    let (mut verdict, mut change_pct) = (Verdict::NotEnoughData, None);
    if v.len() >= 2 * MIN_SAMPLES {
        let n = (v.len() / 2).min(WINDOW);
        let (old, new) = (&v[..n], &v[v.len() - n..]);
        if let (Some(a), Some(b), Some(p)) = (median(old), median(new), mann_whitney(old, new)) {
            change_pct = Some(pct(a, b));
            verdict = if p < 0.05 && (b / a - 1.0).abs() >= NOTICEABLE {
                if worse(a, b) { Verdict::Worse } else { Verdict::Better }
            } else {
                Verdict::Stable
            };
        }
    }
    // The change point: only borders where the content changed are candidates.
    let mut best: Option<(f64, usize, f64, f64, f64)> = None;
    for i in 1..points.len() {
        if points[i].content_hash == points[i - 1].content_hash {
            continue;
        }
        let (old, new) = (&v[i.saturating_sub(WINDOW)..i], &v[i..(i + WINDOW).min(v.len())]);
        if old.len() < 3 || new.len() < 3 {
            continue;
        }
        let (Some(a), Some(b), Some(p)) = (median(old), median(new), mann_whitney(old, new)) else { continue };
        let size = (b / a - 1.0).abs();
        // 0.1 is the best that three runs against three can reach.
        if worse(a, b) && size >= NOTICEABLE && p <= 0.1001 && best.is_none_or(|x| size > x.0) {
            best = Some((size, i, a, b, p));
        }
    }
    let regression = match best {
        Some((_, i, before, after, p)) => Some(Regression {
            session: points[i].session.clone(),
            at: points[i].t,
            before,
            after,
            change_pct: pct(before, after),
            p,
            content: db::diff(&db::items(ctx, &points[i - 1].content_hash)?, &db::items(ctx, &points[i].content_hash)?),
        }),
        None => None,
    };
    Ok(Trend { metric, lower_is_better, points, verdict, change_pct, regression })
}
