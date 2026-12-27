//! Reads `-Xlog:gc*` files of G1, ZGC, Shenandoah, Parallel and Serial.

use crate::logs;
use crate::perf::math::{quantile, sorted};
use pumice_base::prelude::*;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GcVerdict {
    NotEnoughData,
    Healthy,
    /// The game is short of memory and cleans too often.
    HeapTooSmall,
    /// Much more memory than needed; pauses may be longer for nothing.
    HeapTooLarge,
    /// The size is fine, but single pauses are long enough to be seen.
    LongPauses,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GcReport {
    /// `G1`, `ZGC`, `Shenandoah`, `Parallel` or `Serial`.
    pub collector: String,
    pub duration_secs: f64,
    /// Times the game was stopped.
    pub pauses: u32,
    pub p50_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub total_ms: f64,
    /// Share of the time spent stopped, in percent.
    pub pause_pct: f64,
    pub full_collections: u32,
    pub heap_max_mb: Option<f64>,
    /// Typical and highest memory still in use after cleaning.
    pub after_gc_mb: Option<f64>,
    pub after_gc_peak_mb: Option<f64>,
    pub allocation_mb_per_sec: Option<f64>,
    pub verdict: GcVerdict,
    pub explanation: Text,
    pub recommended_mb: Option<u32>,
}

struct Patterns {
    uptime: Regex,
    pause: Regex,
    heap: Regex,
    zheap: Regex,
    max: Regex,
}

static P: LazyLock<Patterns> = LazyLock::new(|| {
    let re = |s: &str| Regex::new(s).expect("built-in pattern");
    Patterns {
        uptime: re(r"^(?:\[[^\]]*\])*?\[([0-9]+[.,][0-9]+)s\]"),
        // `GC(12) Pause Young (Normal) (G1 Evacuation Pause) 512M->128M(2048M) 5.123ms`, and the
        // ZGC and Shenandoah forms that have no sizes.
        pause: re(r"GC\([0-9]+\) (?:[YyOo]: )?(Pause [A-Za-z][A-Za-z ]*).*?([0-9]+[.,][0-9]+)ms\s*$"),
        heap: re(r"([0-9]+)([KMG])->([0-9]+)([KMG])\(([0-9]+)([KMG])\)"),
        // `Garbage Collection (Allocation Rate) 1024M(25%)->256M(6%)`, also `Major Collection`.
        zheap: re(r"(?:Garbage|Major|Minor) Collection \([^)]*\) ([0-9]+)([KMG])\([0-9]+%\)->([0-9]+)([KMG])\([0-9]+%\)"),
        max: re(r"(?:Heap Max Capacity|Max Capacity|Heap Region Max|Maximum heap size|Max heap size|Heap Max): ([0-9]+)([KMG])"),
    }
});

fn mb(n: &str, unit: &str) -> f64 {
    let n: f64 = n.parse().unwrap_or(0.0);
    match unit {
        "K" => n / 1024.0,
        "G" => n * 1024.0,
        _ => n,
    }
}

#[derive(Default)]
struct Reader {
    collector: Option<&'static str>,
    first: Option<f64>,
    last: f64,
    pauses: Vec<f64>,
    full: u32,
    after: Vec<f64>,
    /// Memory after the previous cycle, to measure what was allocated since.
    previous_after: Option<f64>,
    allocated: f64,
    max: Option<f64>,
    capacity: Option<f64>,
}

impl Reader {
    fn line(&mut self, l: &str) {
        let p = &*P;
        if let Some(t) = p.uptime.captures(l).and_then(|c| c[1].replace(',', ".").parse::<f64>().ok()) {
            self.first.get_or_insert(t);
            self.last = self.last.max(t);
        }
        if self.collector.is_none() {
            self.collector = [
                ("Using G1", "G1"),
                ("Using The Z", "ZGC"),
                ("Using ZGC", "ZGC"),
                ("Initializing The Z", "ZGC"),
                ("Using Shenandoah", "Shenandoah"),
                ("Using Parallel", "Parallel"),
                ("Using Serial", "Serial"),
            ]
            .iter()
            .find(|(k, _)| l.contains(k))
            .map(|(_, v)| *v);
        }
        if self.max.is_none()
            && let Some(c) = p.max.captures(l)
        {
            self.max = Some(mb(&c[1], &c[2]));
        }
        if let Some(c) = p.zheap.captures(l) {
            self.cycle(mb(&c[1], &c[2]), mb(&c[3], &c[4]));
            return;
        }
        if !l.contains("ms") {
            return;
        }
        if let Some(c) = p.pause.captures(l) {
            // `Pause Young (Normal) (...)` also has a start line without a duration, which does
            // not match, and phase lines, which do not say Pause.
            if let Ok(ms) = c[2].replace(',', ".").parse::<f64>() {
                self.pauses.push(ms);
            }
            if c[1].starts_with("Pause Full") {
                self.full += 1;
            }
            if let Some(h) = p.heap.captures(l) {
                self.capacity = Some(mb(&h[5], &h[6]).max(self.capacity.unwrap_or(0.0)));
                // Remark and cleanup pauses do not free the young generation.
                if !c[1].starts_with("Pause Remark") && !c[1].starts_with("Pause Cleanup") {
                    self.cycle(mb(&h[1], &h[2]), mb(&h[3], &h[4]));
                }
            }
        } else if l.contains("Concurrent cleanup") || l.contains("Concurrent Cleanup") {
            // Shenandoah frees memory here.
            if let Some(h) = p.heap.captures(l) {
                self.capacity = Some(mb(&h[5], &h[6]).max(self.capacity.unwrap_or(0.0)));
                self.cycle(mb(&h[1], &h[2]), mb(&h[3], &h[4]));
            }
        }
    }

    fn cycle(&mut self, before: f64, after: f64) {
        if let Some(prev) = self.previous_after {
            self.allocated += (before - prev).max(0.0);
        }
        self.previous_after = Some(after);
        self.after.push(after);
    }

    fn report(self) -> GcReport {
        let pauses = sorted(&self.pauses);
        let after = sorted(&self.after);
        let duration = (self.last - self.first.unwrap_or(0.0)).max(0.0);
        let total: f64 = pauses.iter().sum();
        let heap_max = self.max.or(self.capacity);
        let round = |v: f64| (v * 100.0).round() / 100.0;
        // Start-up garbage hides the real need, so look at the later three quarters.
        let settled = sorted(&self.after[self.after.len() / 4..]);
        let live = quantile(&settled, 0.9);
        let pause_pct = if duration > 0.0 { total / 10.0 / duration } else { 0.0 };
        let mut r = GcReport {
            collector: self.collector.unwrap_or("unknown").into(),
            duration_secs: round(duration),
            pauses: pauses.len() as u32,
            p50_ms: round(quantile(&pauses, 0.5).unwrap_or(0.0)),
            p99_ms: round(quantile(&pauses, 0.99).unwrap_or(0.0)),
            max_ms: round(pauses.last().copied().unwrap_or(0.0)),
            total_ms: round(total),
            pause_pct: round(pause_pct),
            full_collections: self.full,
            heap_max_mb: heap_max.map(round),
            after_gc_mb: quantile(&settled, 0.5).map(round),
            after_gc_peak_mb: after.last().copied().map(round),
            allocation_mb_per_sec: (duration > 1.0 && self.after.len() > 1).then(|| round(self.allocated / duration)),
            verdict: GcVerdict::NotEnoughData,
            explanation: text!("perf.gc.notEnough", "Play for at least two minutes so that there is something to measure."),
            recommended_mb: None,
        };
        let (Some(max), Some(live)) = (heap_max.filter(|m| *m > 0.0), live) else { return r };
        if self.after.len() < 5 || duration < 60.0 {
            return r;
        }
        // Room for what stays in memory plus as much again for new objects, and never less than
        // what a modern version needs to load a world.
        let want = ((live * 2.0 + 512.0).max(2048.0) / 512.0).ceil() * 512.0;
        let used = live / max;
        // A full stop while loading is normal; repeated ones are not.
        (r.verdict, r.explanation, r.recommended_mb) = if used > 0.75 || self.full >= 3 || (pause_pct > 5.0 && used > 0.5) {
            let want = want.max(max * 1.25 / 512.0 * 512.0);
            let mb = ((want / 512.0).ceil() * 512.0) as u32;
            (
                GcVerdict::HeapTooSmall,
                text!(
                    "perf.gc.small",
                    "The game is short of memory: after cleaning, {used}% of it is still in use. {mb} MB would let it breathe.",
                    used = (used * 100.0).round() as u32,
                    mb = mb
                ),
                Some(mb),
            )
        } else if max >= 6144.0 && want * 2.0 <= max {
            (
                GcVerdict::HeapTooLarge,
                text!(
                    "perf.gc.large",
                    "The game only needs a part of the memory it has. {mb} MB is enough and leaves more for the rest of the computer.",
                    mb = want as u32
                ),
                Some(want as u32),
            )
        } else if r.p99_ms > 50.0 {
            (
                GcVerdict::LongPauses,
                text!(
                    "perf.gc.long",
                    "There is enough memory, but cleaning it stops the game for up to {ms} ms, which you can see as a small freeze. A low-pause Java preset helps.",
                    ms = r.max_ms.round() as u32
                ),
                None,
            )
        } else {
            (
                GcVerdict::Healthy,
                text!("perf.gc.healthy", "Memory is fine. Cleaning it takes {pct}% of the time and nobody notices.", pct = r.pause_pct),
                None,
            )
        };
        r
    }
}

pub fn parse(reader: impl std::io::Read) -> Result<GcReport> {
    let mut r = Reader::default();
    logs::for_each_line(reader, |_, l| {
        r.line(l);
        true
    })?;
    Ok(r.report())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g1(n: u32, before: u32, after: u32, max: u32, ms: f64) -> String {
        let mut s = String::from("[0.012s][info][gc] Using G1\n");
        s.push_str(&format!("[0.013s][info][gc,init] Heap Max Capacity: {max}M\n"));
        for i in 0..n {
            let t = 1.0 + i as f64 * 5.0;
            s.push_str(&format!("[{t:.3}s][info][gc,start    ] GC({i}) Pause Young (Normal) (G1 Evacuation Pause)\n"));
            s.push_str(&format!("[{t:.3}s][info][gc,phases   ] GC({i})   Evacuate Collection Set: {ms:.1}ms\n"));
            s.push_str(&format!(
                "[{t:.3}s][info][gc          ] GC({i}) Pause Young (Normal) (G1 Evacuation Pause) {before}M->{after}M({max}M) {ms:.3}ms\n"
            ));
        }
        s
    }

    #[test]
    fn g1_healthy() {
        let r = parse(g1(40, 1500, 1000, 4096, 6.0).as_bytes()).unwrap();
        assert_eq!((r.collector.as_str(), r.pauses, r.p50_ms, r.max_ms), ("G1", 40, 6.0, 6.0));
        assert_eq!((r.after_gc_mb, r.heap_max_mb), (Some(1000.0), Some(4096.0)));
        assert!((r.allocation_mb_per_sec.unwrap() - 100.0).abs() < 1.0, "{r:?}");
        assert_eq!(r.verdict, GcVerdict::Healthy);
    }

    #[test]
    fn g1_verdicts() {
        let small = parse(g1(40, 2000, 1800, 2048, 30.0).as_bytes()).unwrap();
        assert_eq!(small.verdict, GcVerdict::HeapTooSmall);
        assert!(small.recommended_mb.unwrap() >= 4096, "{small:?}");
        let large = parse(g1(40, 4000, 900, 16384, 10.0).as_bytes()).unwrap();
        assert_eq!((large.verdict, large.recommended_mb), (GcVerdict::HeapTooLarge, Some(2560)));
        let long = parse(g1(40, 2500, 1500, 4096, 120.0).as_bytes()).unwrap();
        assert_eq!(long.verdict, GcVerdict::LongPauses);
        assert_eq!(parse(g1(2, 500, 100, 4096, 1.0).as_bytes()).unwrap().verdict, GcVerdict::NotEnoughData);
        assert_eq!(parse(&b""[..]).unwrap().pauses, 0);
    }

    #[test]
    fn zgc_generational_and_old() {
        let mut s = String::from(
            "[2026-12-27T10:00:00.000+0100][0.010s][info][gc,init] Initializing The Z Garbage Collector\n[2026-12-27T10:00:00.000+0100][0.010s][info][gc,init] Max Capacity: 4096M\n",
        );
        for i in 0..20 {
            let t = 5.0 * (i + 1) as f64;
            s.push_str(&format!("[2026-12-27T10:00:00.000+0100][{t:.3}s][info][gc,phases] GC({i}) y: Pause Mark Start 0.010ms\n"));
            s.push_str(&format!("[2026-12-27T10:00:00.000+0100][{t:.3}s][info][gc,phases] GC({i}) Pause Mark End 0.020ms\n"));
            s.push_str(&format!("[2026-12-27T10:00:00.000+0100][{t:.3}s][info][gc] GC({i}) Minor Collection (Allocation Rate) 2048M(50%)->1024M(25%) 0.030s\n"));
        }
        let r = parse(s.as_bytes()).unwrap();
        assert_eq!((r.collector.as_str(), r.pauses, r.max_ms, r.after_gc_mb), ("ZGC", 40, 0.02, Some(1024.0)));
        assert_eq!(r.verdict, GcVerdict::Healthy);
    }

    #[test]
    fn shenandoah_and_parallel() {
        let r = parse(&b"[0.01s][info][gc] Using Shenandoah\n[1.0s][info][gc] GC(0) Pause Init Mark (unload classes) 0.100ms\n[1.1s][info][gc] GC(0) Concurrent cleanup 900M->300M(2048M) 0.200ms\n[1.2s][info][gc] GC(0) Pause Final Mark 0.300ms\n"[..]).unwrap();
        assert_eq!((r.collector.as_str(), r.pauses, r.after_gc_mb, r.max_ms), ("Shenandoah", 2, Some(300.0), 0.3));
        let r = parse(&b"[0,01s][info][gc] Using Parallel\n[1,000s][info][gc] GC(0) Pause Young (Allocation Failure) 65M->10M(247M) 4,500ms\n[2,000s][info][gc] GC(1) Pause Full (Ergonomics) 200M->100M(247M) 90,000ms\n"[..]).unwrap();
        assert_eq!((r.collector.as_str(), r.pauses, r.full_collections, r.max_ms), ("Parallel", 2, 1, 90.0));
    }
}
