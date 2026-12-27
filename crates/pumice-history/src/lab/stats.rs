//! Is the difference real? Every run of the game gives one number per metric, because seconds of
//! the same run resemble each other and would make noise look like proof.

use pumice_base::prelude::*;
use pumice_insight::perf::math::{mann_whitney, median, quantile, sorted};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Frames per second, typical second.
    Fps,
    /// Frames per second in the worst second of a hundred.
    FpsLow,
    /// From starting the process to the menu or the world, in milliseconds.
    Startup,
    /// Work of the built-in server per tick, in milliseconds.
    Tick,
    /// Longest pauses for memory cleaning (99th percentile), in milliseconds.
    GcPause,
    /// Time stopped for memory cleaning, in percent.
    GcTime,
    /// Memory of the whole process at its highest, in megabytes.
    Memory,
    /// Memory really needed after cleaning, in megabytes.
    LiveMemory,
}

impl Metric {
    pub const ALL: [Metric; 8] =
        [Self::Fps, Self::FpsLow, Self::Startup, Self::Tick, Self::GcPause, Self::GcTime, Self::Memory, Self::LiveMemory];

    pub fn higher_is_better(self) -> bool {
        matches!(self, Self::Fps | Self::FpsLow)
    }
    pub fn title(self) -> Text {
        match self {
            Self::Fps => text!("lab.metric.fps", "Frame rate"),
            Self::FpsLow => text!("lab.metric.fpsLow", "Frame rate in the worst moments"),
            Self::Startup => text!("lab.metric.startup", "Start-up time"),
            Self::Tick => text!("lab.metric.tick", "World simulation time"),
            Self::GcPause => text!("lab.metric.gcPause", "Longest pauses for memory cleaning"),
            Self::GcTime => text!("lab.metric.gcTime", "Time lost to memory cleaning"),
            Self::Memory => text!("lab.metric.memory", "Memory used by the game"),
            Self::LiveMemory => text!("lab.metric.liveMemory", "Memory really needed"),
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Self::Fps | Self::FpsLow => "fps",
            Self::Startup | Self::Tick | Self::GcPause => "ms",
            Self::GcTime => "percent",
            Self::Memory | Self::LiveMemory => "mb",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// Fewer than three runs on one side. The numbers are shown, but they prove nothing.
    NotEnoughRuns,
    /// The difference could be chance.
    Unclear,
    /// If there is a difference, it is smaller than anyone would notice.
    Equal,
    /// Unlikely to be chance.
    Likely,
    /// Very unlikely to be chance.
    VeryLikely,
}

/// One metric of one variant against the first variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub metric: Metric,
    /// Change of the median in percent. Positive means a higher number, not a better one.
    pub change_pct: f64,
    /// The true change lies in this range with 95% confidence, in percent.
    pub low_pct: f64,
    pub high_pct: f64,
    /// Null when there is no clear difference.
    pub better: Option<bool>,
    pub certainty: Certainty,
    pub verdict: Text,
}

/// Values of one metric over the runs of a variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Spread {
    pub median: f64,
    /// Half of the runs lie between these two.
    pub q1: f64,
    pub q3: f64,
    pub min: f64,
    pub max: f64,
    pub runs: u32,
}

pub fn spread(v: &[f64]) -> Option<Spread> {
    let s = sorted(v);
    Some(Spread {
        median: quantile(&s, 0.5)?,
        q1: quantile(&s, 0.25)?,
        q3: quantile(&s, 0.75)?,
        min: *s.first()?,
        max: *s.last()?,
        runs: s.len() as u32,
    })
}

/// SplitMix64: small, and the same on every machine, so a report can be repeated.
pub struct Rng(pub u64);

impl Rng {
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Below `n`, which is small compared with 2^64.
    pub fn below(&mut self, n: usize) -> usize {
        (self.bits() % n.max(1) as u64) as usize
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

const RESAMPLES: usize = 4000;
/// Differences below this are not worth mentioning, however certain.
const NOTICEABLE: f64 = 0.02;

/// Two-sided 97.5% points of Student's t for 1 to 30 degrees of freedom.
const T: [f64; 30] = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093,
    2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
];

/// Resampling a handful of runs understates the uncertainty. This widens the range as much as
/// Student's t does for the same number of runs.
fn widen(n: usize) -> f64 {
    let t = T.get(n.saturating_sub(2)).copied().unwrap_or(1.96);
    t / 1.96 * (n as f64 / (n as f64 - 1.0).max(1.0)).sqrt()
}

/// Relative change of the median from `a` to `b` with its 95% and 99% ranges.
fn bootstrap(a: &[f64], b: &[f64], seed: u64) -> Option<(f64, [f64; 2], [f64; 2])> {
    let (ma, mb) = (median(a).filter(|m| *m > 0.0)?, median(b)?);
    let change = mb / ma - 1.0;
    let mut rng = Rng(seed);
    let mut pick = |v: &[f64]| median(&(0..v.len()).map(|_| v[rng.below(v.len())]).collect::<Vec<_>>()).unwrap_or(0.0);
    let mut d: Vec<f64> = (0..RESAMPLES).map(|_| (pick(a), pick(b))).filter(|(x, _)| *x > 0.0).map(|(x, y)| y / x - 1.0).collect();
    d.sort_by(f64::total_cmp);
    let k = widen(a.len().min(b.len()));
    let range = |tail: f64| {
        let (lo, hi) = (quantile(&d, tail).unwrap_or(change), quantile(&d, 1.0 - tail).unwrap_or(change));
        [change - (change - lo).max(0.0) * k, change + (hi - change).max(0.0) * k]
    };
    Some((change, range(0.025), range(0.005)))
}

pub fn compare(metric: Metric, a: &[f64], b: &[f64], a_name: &str, b_name: &str) -> Option<Compared> {
    let seed = a.iter().chain(b).fold(17u64, |h, v| (h ^ v.to_bits()).wrapping_mul(0x100_0000_01B3));
    let (change, r95, r99) = bootstrap(a, b, seed)?;
    let out = |r: [f64; 2]| r[0] > 0.0 || r[1] < 0.0;
    // The ranks give a second opinion that does not depend on how the runs are spread.
    let p = mann_whitney(a, b).unwrap_or(1.0);
    let certainty = if a.len().min(b.len()) < 3 {
        Certainty::NotEnoughRuns
    } else if r95[0].abs().max(r95[1].abs()) < NOTICEABLE * 1.5 {
        Certainty::Equal
    } else if out(r99) && p < 0.05 && change.abs() >= NOTICEABLE {
        Certainty::VeryLikely
    } else if out(r95) && p <= 0.1 && change.abs() >= NOTICEABLE {
        Certainty::Likely
    } else {
        Certainty::Unclear
    };
    let sure = matches!(certainty, Certainty::Likely | Certainty::VeryLikely);
    let better = sure.then_some((change > 0.0) == metric.higher_is_better());
    let pct = |v: f64| (v * 1000.0).round() / 10.0;
    let verdict = words(metric, better, certainty, pct(change.abs()), [pct(r95[0]), pct(r95[1])], a_name, b_name);
    Some(Compared { metric, change_pct: pct(change), low_pct: pct(r95[0]), high_pct: pct(r95[1]), better, certainty, verdict })
}

fn words(metric: Metric, better: Option<bool>, c: Certainty, pct: f64, range: [f64; 2], a: &str, b: &str) -> Text {
    let very = c == Certainty::VeryLikely;
    // 12, not 12.0.
    let num = |v: f64| if v.fract() == 0.0 { json!(v as i64) } else { json!(v) };
    let (pct, range) = (num(pct), range.map(num));
    // Twice as fast is 100% faster, and half the time is also twice as fast.
    let speed = matches!(metric, Metric::Fps | Metric::FpsLow | Metric::Startup | Metric::Tick);
    let memory = matches!(metric, Metric::Memory | Metric::LiveMemory);
    match (c, better) {
        (Certainty::NotEnoughRuns, _) => text!("lab.verdict.few", "Too few runs to say anything about {b}.", b = b),
        (Certainty::Equal, _) => text!("lab.verdict.equal", "{b} and {a} perform the same.", a = a, b = b),
        (_, None) => text!(
            "lab.verdict.unclear",
            "No clear difference: {b} is somewhere between {low}% and {high}% compared with {a}.",
            a = a,
            b = b,
            low = range[0],
            high = range[1]
        ),
        (_, Some(true)) if speed && very => {
            text!("lab.verdict.faster.very", "{b} is {pct}% faster than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(true)) if speed => text!("lab.verdict.faster", "{b} is {pct}% faster than {a}, probably real.", a = a, b = b, pct = pct),
        (_, Some(false)) if speed && very => {
            text!("lab.verdict.slower.very", "{b} is {pct}% slower than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(false)) if speed => text!("lab.verdict.slower", "{b} is {pct}% slower than {a}, probably real.", a = a, b = b, pct = pct),
        (_, Some(true)) if memory && very => {
            text!("lab.verdict.less.very", "{b} needs {pct}% less memory than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(true)) if memory => {
            text!("lab.verdict.less", "{b} needs {pct}% less memory than {a}, probably real.", a = a, b = b, pct = pct)
        }
        (_, Some(false)) if memory && very => {
            text!("lab.verdict.more.very", "{b} needs {pct}% more memory than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(false)) if memory => {
            text!("lab.verdict.more", "{b} needs {pct}% more memory than {a}, probably real.", a = a, b = b, pct = pct)
        }
        (_, Some(true)) if very => {
            text!("lab.verdict.shorter.very", "{b} stops {pct}% less than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(true)) => text!("lab.verdict.shorter", "{b} stops {pct}% less than {a}, probably real.", a = a, b = b, pct = pct),
        (_, Some(false)) if very => {
            text!("lab.verdict.longer.very", "{b} stops {pct}% more than {a}, very likely real.", a = a, b = b, pct = pct)
        }
        (_, Some(false)) => text!("lab.verdict.longer", "{b} stops {pct}% more than {a}, probably real.", a = a, b = b, pct = pct),
    }
}

/// Order of the runs: in every round each variant runs once, and each second round goes backwards.
/// A computer that slowly gets hotter then harms all variants alike.
pub fn schedule(variants: usize, rounds: u32, seed: u64) -> Vec<(usize, u32)> {
    let mut rng = Rng(seed);
    let mut order: Vec<usize> = (0..variants).collect();
    let mut out = vec![];
    for round in 0..rounds {
        if round % 2 == 0 {
            rng.shuffle(&mut order)
        } else {
            order.reverse()
        }
        out.extend(order.iter().map(|v| (*v, round)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(rng: &mut Rng, n: usize, mean: f64, sd: f64) -> Vec<f64> {
        let u = |rng: &mut Rng| (rng.bits() >> 11) as f64 / (1u64 << 53) as f64;
        (0..n).map(|_| mean + sd * ((-2.0 * u(rng).max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * u(rng)).cos())).collect()
    }

    #[test]
    fn clear_differences_are_found() {
        let c = compare(Metric::Fps, &[100.0, 101.0, 99.0, 102.0, 100.0], &[112.0, 113.0, 111.0, 114.0, 112.0], "A", "B").unwrap();
        assert_eq!((c.certainty, c.better, c.change_pct), (Certainty::VeryLikely, Some(true), 12.0));
        assert_eq!(c.verdict.en, "B is 12% faster than A, very likely real.");
        let c = compare(Metric::Startup, &[20.0, 20.5, 19.8, 20.1], &[30.0, 31.0, 30.2, 29.9], "A", "B").unwrap();
        assert_eq!(c.better, Some(false));
        let c = compare(Metric::Memory, &[4000.0, 4010.0, 3990.0], &[2000.0, 2010.0, 2005.0], "A", "B").unwrap();
        assert_eq!((c.certainty, c.better), (Certainty::Likely, Some(true)), "three runs never prove more than this");
    }

    #[test]
    fn noise_is_not_a_result() {
        let c = compare(Metric::Fps, &[60.0, 90.0, 75.0, 66.0], &[70.0, 88.0, 80.0, 64.0], "A", "B").unwrap();
        assert_eq!((c.certainty, c.better), (Certainty::Unclear, None));
        assert!(c.verdict.en.starts_with("No clear difference"));
        assert_eq!(compare(Metric::Fps, &[60.0], &[90.0], "A", "B").unwrap().certainty, Certainty::NotEnoughRuns);
        let same = [100.0, 100.4, 99.8, 100.1, 100.2, 99.9];
        assert_eq!(compare(Metric::Fps, &same, &same, "A", "B").unwrap().certainty, Certainty::Equal);
        assert!(compare(Metric::Fps, &[], &[1.0], "A", "B").is_none());
        assert!(compare(Metric::GcTime, &[0.0, 0.0, 0.0], &[1.0, 1.0, 1.0], "A", "B").is_none(), "no percentage of zero");
    }

    #[test]
    fn false_alarms_are_rare_and_real_effects_are_seen() {
        let mut rng = Rng(7);
        // With 4% of noise, how many of 200 real effects of 20% must be found. Three runs miss many:
        // that is the price of not claiming what they cannot show.
        for (n, found) in [(3, 100), (4, 180), (5, 190), (8, 198)] {
            let (mut alarms, mut hits, mut covered) = (0, 0, 0);
            for _ in 0..200 {
                let (a, b) = (noisy(&mut rng, n, 100.0, 4.0), noisy(&mut rng, n, 100.0, 4.0));
                alarms += compare(Metric::Fps, &a, &b, "A", "B").unwrap().better.is_some() as u32;
                let (a, b) = (noisy(&mut rng, n, 100.0, 4.0), noisy(&mut rng, n, 120.0, 4.0));
                let c = compare(Metric::Fps, &a, &b, "A", "B").unwrap();
                hits += (c.better == Some(true)) as u32;
                covered += (c.low_pct <= 20.0 && 20.0 <= c.high_pct) as u32;
            }
            eprintln!("{n} runs: {alarms} false alarms, {hits} found, {covered} covered, of 200");
            assert!(alarms <= 12, "{alarms} false alarms in 200 with {n} runs");
            assert!(hits >= found, "{hits} of 200 found with {n} runs");
            assert!(covered >= 186, "the range held the truth {covered} times of 200 with {n} runs");
        }
    }

    #[test]
    fn schedule_is_balanced() {
        let s = schedule(3, 4, 1);
        assert_eq!(s.len(), 12);
        for round in 0..4 {
            let mut v: Vec<usize> = s.iter().filter(|x| x.1 == round).map(|x| x.0).collect();
            v.sort();
            assert_eq!(v, [0, 1, 2]);
        }
        let order = |r: u32| s.iter().filter(|x| x.1 == r).map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(order(0), order(1).into_iter().rev().collect::<Vec<_>>());
        assert_eq!(schedule(3, 4, 1), s);
    }
}
