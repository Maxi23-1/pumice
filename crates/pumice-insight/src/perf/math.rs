//! The little statistics this crate needs. Everything is rank based, so one odd run does not
//! change the answer.

/// `q` between 0 and 1. The input must be sorted.
pub fn quantile(sorted: &[f64], q: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    let pos = q.clamp(0.0, 1.0) * last as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    Some(sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64))
}

pub fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    s.sort_by(f64::total_cmp);
    s
}

pub fn median(v: &[f64]) -> Option<f64> {
    quantile(&sorted(v), 0.5)
}

pub fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Fewest samples per side for which [`mann_whitney`] can reach p < 0.05.
pub const MIN_SAMPLES: usize = 4;

/// Two-sided p-value of the Mann-Whitney U test: how likely such a difference is by chance.
/// Exact for small samples without ties, normal approximation otherwise.
pub fn mann_whitney(a: &[f64], b: &[f64]) -> Option<f64> {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 {
        return None;
    }
    let mut ties = false;
    let mut u = 0.0f64;
    for x in a {
        for y in b {
            if x > y {
                u += 1.0;
            } else if x == y {
                u += 0.5;
                ties = true;
            }
        }
    }
    let nm = (n * m) as f64;
    if !ties && n <= 20 && m <= 20 {
        // Number of orderings that give each value of U, by the usual recurrence.
        let max = n * m;
        let mut f = vec![vec![0f64; max + 1]; m + 1];
        for row in f.iter_mut() {
            row[0] = 1.0;
        }
        for i in 1..=n {
            let mut next = vec![vec![0f64; max + 1]; m + 1];
            next[0][0] = 1.0;
            for j in 1..=m {
                for k in 0..=i * j {
                    next[j][k] = next[j - 1][k] + if k >= j { f[j][k - j] } else { 0.0 };
                }
            }
            f = next;
        }
        let total: f64 = f[m].iter().sum();
        let low = u.min(nm - u) as usize;
        let tail: f64 = f[m][..=low].iter().sum();
        return Some((2.0 * tail / total).min(1.0));
    }
    let big = (n + m) as f64;
    let mut all: Vec<f64> = a.iter().chain(b).copied().collect();
    all.sort_by(f64::total_cmp);
    let tie_term: f64 = all.chunk_by(|x, y| x == y).map(|c| (c.len() as f64).powi(3) - c.len() as f64).sum();
    let var = nm / 12.0 * (big + 1.0 - tie_term / (big * (big - 1.0)).max(1.0));
    if var <= 0.0 {
        return Some(1.0);
    }
    let z = ((u - nm / 2.0).abs() - 0.5).max(0.0) / var.sqrt();
    Some((2.0 * upper_tail(z)).min(1.0))
}

/// P(Z > z) for a standard normal variable (Abramowitz and Stegun 26.2.17).
fn upper_tail(z: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * z);
    let poly = t * (0.319381530 + t * (-0.356563782 + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
    (-z * z / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt() * poly
}

/// Average rate below which 1% of the samples fall. Game samples arrive once per second, so this
/// is the worst second in a hundred, not the worst frame.
pub fn low_1pct(fps: &[f64]) -> Option<f64> {
    quantile(&sorted(fps), 0.01)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(&[]), None);
        assert_eq!(quantile(&[0.0, 10.0], 0.25), Some(2.5));
    }

    #[test]
    fn mann_whitney_matches_tables() {
        // Complete separation: p = 2 / C(8, 4) and 2 / C(6, 3).
        let p = mann_whitney(&[1.0, 2.0, 3.0, 4.0], &[5.0, 6.0, 7.0, 8.0]).unwrap();
        assert!((p - 2.0 / 70.0).abs() < 1e-9, "{p}");
        let p = mann_whitney(&[4.0, 5.0, 6.0], &[1.0, 2.0, 3.0]).unwrap();
        assert!((p - 0.1).abs() < 1e-9, "{p}");
        // U = 1 with 3 and 4 samples: p = 2 * 2 / 35.
        let p = mann_whitney(&[1.0, 2.0, 4.0], &[3.0, 5.0, 6.0, 7.0]).unwrap();
        assert!((p - 4.0 / 35.0).abs() < 1e-9, "{p}");
        let a: Vec<f64> = (0..60).map(|i| 60.0 + (i % 7) as f64).collect();
        let b: Vec<f64> = (0..60).map(|i| 50.0 + (i % 7) as f64).collect();
        assert!(mann_whitney(&a, &b).unwrap() < 1e-6);
        assert!(mann_whitney(&a, &a).unwrap() > 0.9);
        assert_eq!(mann_whitney(&[1.0; 5], &[1.0; 5]), Some(1.0));
    }
}
