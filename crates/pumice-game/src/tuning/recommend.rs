//! How much memory the game should get, and why.

use super::presets::{Env, Preset};
use pumice_base::prelude::*;

/// Dates at which the memory needs of the game made a jump.
const V1_6: i64 = 1_372_430_921_000;
const V1_13: i64 = 1_531_926_706_000;
const V1_18: i64 = 1_638_260_000_000;
const V26_1: i64 = 1_765_888_949_000;

/// Everything the decision depends on. Pure data, so that tests can try a grid of machines.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub total_mb: u32,
    pub available_mb: u32,
    pub is_32bit: bool,
    pub released_ms: i64,
    pub mods: u32,
    pub mods_mb: u32,
    /// Size of the active resource packs.
    pub packs_mb: u32,
    /// Memory still in use after cleaning, the most in recent sessions.
    pub live_mb: Option<u32>,
    pub sessions: u32,
    /// The collector that will be used needs spare room to work while the game runs.
    pub concurrent: bool,
    pub low_memory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Heap {
    pub min_mb: u32,
    pub max_mb: u32,
}

pub struct Advice {
    pub heap: Heap,
    pub reasons: Vec<Text>,
    pub warnings: Vec<Text>,
}

/// `(comfortable, smallest that works)` for the game without mods.
fn base(released_ms: i64) -> (u32, u32) {
    match released_ms {
        t if t >= V26_1 => (3072, 2048),
        t if t >= V1_18 => (2560, 1536),
        t if t >= V1_13 => (2048, 1280),
        t if t >= V1_6 => (1280, 768),
        _ => (768, 384),
    }
}

/// The most that leaves the system, the graphics driver and Java's own memory enough room.
pub fn safe_max(total_mb: u32, is_32bit: bool) -> u32 {
    let system = 2048 + total_mb * 15 / 100;
    let outside_heap = 1024;
    let by_rest = total_mb.saturating_sub(system + outside_heap);
    // On tiny machines the formula leaves nothing; a third still lets old versions run.
    let max = by_rest.max(total_mb * 35 / 100).min(24 * 1024);
    // A 32-bit process has about 3 GB of addresses for everything together.
    if is_32bit { max.min(1024) } else { max }
}

fn round(mb: u32) -> u32 {
    (mb / 128).max(3) * 128
}

pub fn heap(f: &Facts) -> Advice {
    let mut reasons = vec![];
    let mut warnings = vec![];
    let (comfortable, smallest) = base(f.released_ms);
    let mut want = if f.low_memory { smallest } else { comfortable };
    reasons.push(text!("tuning.reason.base", "This Minecraft version runs well with {mb} MB.", mb = want));

    if f.mods > 0 {
        // Library mods are tiny and content mods are big: the size of the files says more than
        // their number.
        let extra = (f.mods * 4 + f.mods_mb * 6).min(8192);
        if extra >= 128 {
            want += extra;
            reasons.push(text!(
                "tuning.reason.mods",
                "{count} mods with {size} MB of files need about {mb} MB more.",
                count = f.mods,
                size = f.mods_mb,
                mb = extra
            ));
        }
    }
    if f.packs_mb >= 64 {
        let extra = (f.packs_mb * 2).min(2048);
        want += extra;
        reasons.push(text!("tuning.reason.packs", "Large resource packs need about {mb} MB while they load.", mb = extra));
    }
    if let Some(live) = f.live_mb.filter(|_| f.sessions > 0) {
        // Room for new objects between two cleanings. A collector that works next to the game
        // needs more of it.
        let factor = if f.concurrent { 220 } else { 180 };
        let learned = (live * factor / 100 + 256).max(smallest);
        reasons = vec![text!(
            "tuning.reason.sessions",
            "In your last {count} sessions the game kept up to {live} MB in use, so {mb} MB are enough.",
            count = f.sessions,
            live = live,
            mb = round(learned)
        )];
        want = learned;
    }

    let cap = safe_max(f.total_mb, f.is_32bit);
    if want > cap {
        if f.is_32bit {
            warnings.push(text!("tuning.warn.32bit", "32-bit Java can only use about 1 GB. Large mod packs need 64-bit Java."));
        } else {
            warnings.push(text!(
                "tuning.warn.small",
                "This game would like {want} MB, but this computer has {total} MB in total. More memory would help, or fewer mods.",
                want = round(want),
                total = f.total_mb
            ));
        }
        want = cap;
        reasons.push(text!("tuning.reason.cap", "Limited to {mb} MB so that the system keeps enough memory.", mb = round(cap)));
    }
    // What is free now matters too: a game that is moved to the disk stutters more than one with a
    // small heap.
    let free = f.available_mb.saturating_sub(768);
    if want > free && f.available_mb > 0 {
        let less = free.max(smallest.min(cap));
        if less < want {
            reasons.push(text!(
                "tuning.reason.busy",
                "Only {free} MB are free right now. Close other programs to give the game more.",
                free = f.available_mb
            ));
            want = less;
        }
    }
    let max_mb = round(want);
    Advice { heap: Heap { min_mb: start_size(max_mb, f), max_mb }, reasons, warnings }
}

/// Start with half: growing step by step during loading costs time, and reserving everything
/// takes it from other programs for nothing.
fn start_size(max_mb: u32, f: &Facts) -> u32 {
    if f.low_memory || f.available_mb < max_mb.saturating_mul(3) / 2 { (max_mb / 4).max(128) } else { max_mb / 2 }
}

/// Warnings for a size chosen by hand.
pub fn check_fixed(f: &Facts, max_mb: u32) -> Vec<Text> {
    let mut w = vec![];
    let cap = safe_max(f.total_mb, f.is_32bit);
    if max_mb > cap {
        w.push(text!(
            "tuning.warn.tooMuch",
            "{mb} MB is more than this computer can spare. It has {total} MB in total, and the system needs its part.",
            mb = max_mb,
            total = f.total_mb
        ));
    }
    let (comfortable, smallest) = base(f.released_ms);
    let useful = comfortable + (f.mods * 4 + f.mods_mb * 6).min(8192);
    if max_mb > 12 * 1024 && useful < 8 * 1024 {
        w.push(text!(
            "tuning.warn.waste",
            "More than 12 GB does not make this game faster. It makes each memory cleaning longer. About {mb} MB is right for it.",
            mb = round(useful)
        ));
    }
    if max_mb < smallest {
        w.push(text!("tuning.warn.tooLittle", "This Minecraft version needs {mb} MB or more.", mb = smallest));
    }
    w
}

/// Resolve `auto`.
pub fn choose(e: &Env, total_mb: u32) -> (Preset, Text) {
    if e.threads <= 2 || total_mb < 4500 {
        return (
            Preset::Potato,
            text!(
                "tuning.choice.potato",
                "This computer has {threads} processor threads and {total} MB of memory, so everything else has to stay small.",
                threads = e.threads,
                total = total_mb
            ),
        );
    }
    if total_mb < 7000 || e.heap_mb < 1536 && e.is_32bit {
        return (
            Preset::LowMemory,
            text!(
                "tuning.choice.lowMemory",
                "With {total} MB of memory, returning what the game does not need matters most.",
                total = total_mb
            ),
        );
    }
    // ZGC pays for the missing pauses with spare memory and helper threads.
    if e.good_zgc() && e.threads >= 6 && e.heap_mb >= 2560 && total_mb >= 11_000 {
        return (
            Preset::LowLatency,
            text!(
                "tuning.choice.lowLatency",
                "Java {java} with {threads} processor threads can clean memory without stopping the game.",
                java = e.java,
                threads = e.threads
            ),
        );
    }
    (
        Preset::Balanced,
        text!(
            "tuning.choice.balanced",
            "Short pauses with little extra memory are the best fit for this computer and Java {java}.",
            java = e.java
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Os;

    const NOW: i64 = V26_1 + 1;

    #[test]
    fn invariants_over_many_machines() {
        for total in [2000, 3900, 6000, 8000, 12000, 16300, 32000, 64000, 128000] {
            for avail_pct in [10, 40, 80] {
                for released in [0, V1_6, V1_13, V1_18, NOW] {
                    for (mods, mods_mb) in [(0, 0), (30, 40), (150, 300), (450, 900)] {
                        for live in [None, Some(700), Some(6000)] {
                            for is_32bit in [false, true] {
                                for concurrent in [false, true] {
                                    let f = Facts {
                                        total_mb: total,
                                        available_mb: total * avail_pct / 100,
                                        is_32bit,
                                        released_ms: released,
                                        mods,
                                        mods_mb,
                                        live_mb: live,
                                        sessions: live.map_or(0, |_| 3),
                                        concurrent,
                                        ..Default::default()
                                    };
                                    let a = heap(&f);
                                    let ctx = format!("{f:?} -> {:?}", a.heap);
                                    assert!(a.heap.min_mb <= a.heap.max_mb, "{ctx}");
                                    assert!(a.heap.max_mb <= safe_max(total, is_32bit).max(384), "{ctx}");
                                    assert!(a.heap.max_mb >= 384 && a.heap.max_mb % 128 == 0, "{ctx}");
                                    assert!(total - a.heap.max_mb.min(total) >= total / 3, "the system keeps a third: {ctx}");
                                    assert!(!is_32bit || a.heap.max_mb <= 1024, "{ctx}");
                                    assert!(!a.reasons.is_empty());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn typical_cases() {
        let pc = Facts { total_mb: 16300, available_mb: 12000, released_ms: NOW, ..Default::default() };
        assert_eq!(heap(&pc).heap.max_mb, 3072);
        let pack = Facts { mods: 450, mods_mb: 900, ..pc.clone() };
        let big = heap(&pack);
        assert!((9000..=11000).contains(&big.heap.max_mb), "{:?}", big.heap);
        let learned = heap(&Facts { live_mb: Some(2500), sessions: 4, ..pack.clone() });
        assert!((4600..=4900).contains(&learned.heap.max_mb), "real use beats the guess: {:?}", learned.heap);
        let busy = heap(&Facts { available_mb: 3000, ..pc.clone() });
        assert_eq!(busy.heap.max_mb, 2176);
        assert!(heap(&Facts { total_mb: 8000, available_mb: 7000, ..pack }).warnings.len() == 1);

        assert!(check_fixed(&pc, 3072).is_empty());
        assert_eq!(check_fixed(&Facts { total_mb: 64000, ..pc.clone() }, 16384).len(), 1, "too much for a small game");
        assert!(!check_fixed(&pc, 15000).is_empty());
        assert_eq!(check_fixed(&pc, 1024).len(), 1);
    }

    #[test]
    fn automatic_choice() {
        let e = |java, heap_mb, threads| Env { java, heap_mb, threads, zgc: true, os: Os::Windows, is_32bit: false, roomy: true };
        assert_eq!(choose(&e(25, 3072, 16), 16300).0, Preset::LowLatency);
        assert_eq!(choose(&e(17, 4096, 16), 16300).0, Preset::Balanced);
        assert_eq!(choose(&e(8, 2048, 16), 16300).0, Preset::Balanced);
        assert_eq!(choose(&e(25, 3072, 8), 8000).0, Preset::Balanced);
        assert_eq!(choose(&e(25, 2048, 4), 6000).0, Preset::LowMemory);
        assert_eq!(choose(&e(25, 2048, 2), 16000).0, Preset::Potato);
    }
}
