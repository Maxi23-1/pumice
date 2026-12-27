//! JVM option presets. Every option has a reason, and is only used on Java versions that were
//! checked to accept it (8, 17, 21, 22 and 25, see `live_flags_are_accepted`).

use crate::platform::{Os, Platform};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// Picks one of the others from the hardware and the game version.
    Auto,
    Balanced,
    LowLatency,
    Throughput,
    LowMemory,
    Potato,
    /// What Mojang's launcher would use.
    VanillaDefault,
    /// Only the options written by the user.
    Custom,
}

pub const ALL: [Preset; 8] = [
    Preset::Auto,
    Preset::Balanced,
    Preset::LowLatency,
    Preset::Throughput,
    Preset::LowMemory,
    Preset::Potato,
    Preset::VanillaDefault,
    Preset::Custom,
];

impl Preset {
    pub fn parse(s: &str) -> Preset {
        serde_json::from_value(Value::String(s.trim().to_ascii_lowercase())).unwrap_or(Preset::Auto)
    }

    pub fn id(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    pub fn title(self) -> Text {
        match self {
            Preset::Auto => text!("tuning.preset.auto", "Automatic"),
            Preset::Balanced => text!("tuning.preset.balanced", "Balanced"),
            Preset::LowLatency => text!("tuning.preset.lowLatency", "No stutter"),
            Preset::Throughput => text!("tuning.preset.throughput", "Highest average"),
            Preset::LowMemory => text!("tuning.preset.lowMemory", "Little memory"),
            Preset::Potato => text!("tuning.preset.potato", "Very weak computer"),
            Preset::VanillaDefault => text!("tuning.preset.vanilla", "Mojang's defaults"),
            Preset::Custom => text!("tuning.preset.custom", "Your own"),
        }
    }

    pub fn description(self) -> Text {
        match self {
            Preset::Auto => text!("tuning.preset.auto.about", "Chooses for you, from your hardware, the Minecraft version and your mods."),
            Preset::Balanced => text!("tuning.preset.balanced.about", "Short pauses with little extra memory. Good on every computer."),
            Preset::LowLatency => text!(
                "tuning.preset.lowLatency.about",
                "Cleans memory while the game keeps running. Pauses disappear, at the price of more memory and some processor time."
            ),
            Preset::Throughput => text!(
                "tuning.preset.throughput.about",
                "Spends the least time on memory cleaning overall, but stops the game longer when it does. For generating worlds, not for playing."
            ),
            Preset::LowMemory => text!("tuning.preset.lowMemory.about", "Keeps the game small and returns unused memory to the system."),
            Preset::Potato => {
                text!("tuning.preset.potato.about", "The smallest setup that still runs, for two processor cores or 4 GB of memory.")
            }
            Preset::VanillaDefault => text!("tuning.preset.vanilla.about", "Exactly what the official launcher passes to this version."),
            Preset::Custom => text!("tuning.preset.custom.about", "Pumice adds nothing except the memory size."),
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Flag {
    pub arg: String,
    pub why: Text,
    /// Only makes sense together with the collector of the preset.
    #[serde(skip)]
    pub gc: bool,
}

/// What the options depend on.
#[derive(Debug, Clone, Copy)]
pub struct Env {
    pub java: u32,
    pub heap_mb: u32,
    pub threads: u32,
    pub zgc: bool,
    pub os: Os,
    pub is_32bit: bool,
    /// Enough free memory to reserve the start size at once.
    pub roomy: bool,
}

impl Env {
    pub fn new(p: &Platform, java: u32, heap_mb: u32, threads: u32, available_mb: u32) -> Self {
        Self {
            java,
            heap_mb,
            threads,
            zgc: p.supports_zgc(),
            os: p.os,
            is_32bit: p.arch == crate::platform::Arch::X86,
            roomy: available_mb > heap_mb.saturating_mul(2),
        }
    }

    /// Generational ZGC. The older, simpler ZGC of Java 15 to 20 stalls when a game allocates fast.
    pub fn good_zgc(&self) -> bool {
        self.zgc && self.java >= 21
    }
}

fn gc(arg: impl Into<String>, why: Text) -> Flag {
    Flag { arg: arg.into(), why, gc: true }
}

/// The options of a preset. `Auto` must be resolved first, and `VanillaDefault` comes from the
/// version file when it has them.
pub fn flags(preset: Preset, e: &Env) -> Vec<Flag> {
    let mut out = match preset {
        Preset::Auto | Preset::Balanced => g1(e, 50),
        Preset::LowLatency if e.good_zgc() => zgc(e),
        Preset::LowLatency => g1(e, 30),
        Preset::Throughput => parallel(),
        Preset::LowMemory if e.threads > 2 && e.heap_mb >= 1024 => small_g1(e),
        Preset::LowMemory | Preset::Potato => serial(e),
        Preset::VanillaDefault => return classic(),
        Preset::Custom => return vec![],
    };
    if e.java >= 25 && !e.is_32bit {
        out.push(Flag {
            arg: "-XX:+UseCompactObjectHeaders".into(),
            why: text!("tuning.why.headers", "Every object in memory takes 4 bytes less, so the same game needs less memory."),
            gc: false,
        });
    }
    out
}

fn g1(e: &Env, pause: u32) -> Vec<Flag> {
    let mut v = vec![
        gc("-XX:+UseG1GC", text!("tuning.why.g1", "Cleans memory in many small steps instead of stopping the game for one long one.")),
        gc(
            format!("-XX:MaxGCPauseMillis={pause}"),
            text!(
                "tuning.why.pause",
                "Asks Java to keep each stop below {ms} ms. Without it, Java aims for 200 ms, which you can see.",
                ms = pause
            ),
        ),
        gc("-XX:+UnlockExperimentalVMOptions", text!("tuning.why.unlock", "Java hides the next two options behind this switch.")),
        gc(
            "-XX:G1NewSizePercent=20",
            text!(
                "tuning.why.young",
                "Minecraft creates a lot of short-lived objects. A larger area for new ones means that most disappear before they have to be copied."
            ),
        ),
        gc(
            "-XX:G1ReservePercent=20",
            text!("tuning.why.reserve", "Keeps some memory free, so that a sudden load of chunks does not force a full stop."),
        ),
        region(e),
    ];
    v.extend(g1_extras(e));
    v
}

fn region(e: &Env) -> Flag {
    // G1 treats objects of half a region or more in a slow special way, and chunk data reaches
    // some megabytes. It also wants a hundred regions or more to work with.
    let mb = match e.heap_mb {
        0..=1023 => 4,
        1024..=2047 => 8,
        2048..=4095 => 16,
        _ => 32,
    };
    gc(
        format!("-XX:G1HeapRegionSize={mb}M"),
        text!("tuning.why.region", "Large chunk data fits into one piece of memory of {mb} MB. Bigger data takes a slow path.", mb = mb),
    )
}

fn g1_extras(e: &Env) -> Vec<Flag> {
    let mut v = vec![];
    if e.java < 17 {
        v.push(gc(
            "-XX:+ParallelRefProcEnabled",
            text!("tuning.why.refs", "Uses all processor cores for one of the cleaning steps. Java 17 and newer do it on their own."),
        ));
    }
    v.push(gc(
        "-XX:+ExplicitGCInvokesConcurrent",
        text!("tuning.why.explicit", "The game asks for a full cleaning when you change worlds. This does it in the background."),
    ));
    v.push(dedup());
    v
}

fn dedup() -> Flag {
    gc(
        "-XX:+UseStringDeduplication",
        text!("tuning.why.dedup", "Names of blocks, items and tags exist thousands of times. Keeps one copy of each."),
    )
}

fn zgc(e: &Env) -> Vec<Flag> {
    let mut v = vec![gc(
        "-XX:+UseZGC",
        text!("tuning.why.zgc", "Cleans memory while the game runs. Stops last less than a millisecond, whatever the size."),
    )];
    // The only mode since 24, and already the default in 23.
    if e.java < 23 {
        v.push(gc(
            "-XX:+ZGenerational",
            text!(
                "tuning.why.zgen",
                "Treats new and old objects apart, which Java 21 and 22 only do when asked. Without it, ZGC cannot keep up with Minecraft."
            ),
        ));
    }
    v.push(dedup());
    if e.roomy {
        v.push(Flag {
            arg: "-XX:+AlwaysPreTouch".into(),
            why: text!(
                "tuning.why.touch",
                "Takes the start memory from the system at once, so that the game does not have to wait for it later."
            ),
            gc: false,
        });
    }
    v
}

fn parallel() -> Vec<Flag> {
    vec![gc(
        "-XX:+UseParallelGC",
        text!("tuning.why.parallel", "The collector with the least total work. It stops the game completely while it runs."),
    )]
}

fn small_g1(e: &Env) -> Vec<Flag> {
    let mut v = vec![
        gc("-XX:+UseG1GC", text!("tuning.why.g1", "Cleans memory in many small steps instead of stopping the game for one long one.")),
        gc(
            "-XX:MaxGCPauseMillis=50",
            text!(
                "tuning.why.pause",
                "Asks Java to keep each stop below {ms} ms. Without it, Java aims for 200 ms, which you can see.",
                ms = 50
            ),
        ),
        region(e),
    ];
    v.extend(shrink());
    if e.java >= 12 {
        v.push(gc(
            "-XX:G1PeriodicGCInterval=60000",
            text!(
                "tuning.why.periodic",
                "Cleans once a minute when the game is quiet, for example in the pause menu, and returns the memory."
            ),
        ));
    }
    v.extend(g1_extras(e));
    v
}

fn serial(e: &Env) -> Vec<Flag> {
    let mut v = vec![gc(
        "-XX:+UseSerialGC",
        text!("tuning.why.serial", "The simplest collector. It needs no memory and no processor cores of its own."),
    )];
    v.extend(shrink());
    // Serial learned it in Java 18. Before that it only prints a warning.
    if e.java >= 18 {
        v.push(dedup());
    }
    v
}

fn shrink() -> [Flag; 2] {
    let why = || text!("tuning.why.shrink", "Returns memory to the system as soon as the game needs less.");
    [gc("-XX:MinHeapFreeRatio=15", why()), gc("-XX:MaxHeapFreeRatio=30", why())]
}

/// The defaults of Mojang's launcher before version files brought their own (26.1).
fn classic() -> Vec<Flag> {
    let why = || text!("tuning.why.mojang", "Set by Mojang's launcher.");
    [
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+UseG1GC",
        "-XX:G1NewSizePercent=20",
        "-XX:G1ReservePercent=20",
        "-XX:MaxGCPauseMillis=50",
        "-XX:G1HeapRegionSize=32M",
    ]
    .into_iter()
    .map(|a| gc(a, why()))
    .collect()
}

/// Name of the collector that a list of options selects.
pub fn collector(args: &[String]) -> Option<&'static str> {
    const NAMES: [(&str, &str); 8] = [
        ("UseG1GC", "G1"),
        ("UseZGC", "ZGC"),
        ("UseSerialGC", "Serial"),
        ("UseParallelGC", "Parallel"),
        ("UseParallelOldGC", "Parallel"),
        ("UseShenandoahGC", "Shenandoah"),
        ("UseConcMarkSweepGC", "CMS"),
        ("UseEpsilonGC", "Epsilon"),
    ];
    args.iter().rev().find_map(|a| {
        let name = a.strip_prefix("-XX:+")?;
        NAMES.iter().find(|(f, _)| *f == name).map(|(_, n)| *n)
    })
}

/// Java refuses to start with two collectors. When the user chose one, everything that belongs to
/// the preset's collector goes.
pub fn without_conflicts(preset: Vec<Flag>, user: &[String]) -> Vec<Flag> {
    if collector(user).is_none() {
        return preset;
    }
    preset.into_iter().filter(|f| !f.gc).collect()
}

/// `-Xmx`, or one of the options that replace it.
pub fn sets_heap(user: &[String]) -> bool {
    user.iter().any(|a| a.starts_with("-Xmx") || a.starts_with("-XX:MaxHeapSize=") || a.starts_with("-XX:MaxRAMPercentage="))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn env(java: u32, heap_mb: u32, threads: u32) -> Env {
        Env { java, heap_mb, threads, zgc: true, os: Os::Windows, is_32bit: false, roomy: true }
    }

    fn args(p: Preset, e: &Env) -> Vec<String> {
        flags(p, e).into_iter().map(|f| f.arg).collect()
    }

    #[test]
    fn exactly_one_collector_and_valid_for_the_version() {
        for java in [8, 16, 17, 21, 22, 23, 24, 25, 26] {
            for p in ALL.into_iter().filter(|p| !matches!(p, Preset::Custom)) {
                for (heap, threads) in [(512, 2), (1024, 4), (2048, 8), (4096, 16), (12288, 32)] {
                    let e = env(java, heap, threads);
                    let a = args(p, &e);
                    let n = a.iter().filter(|a| collector(std::slice::from_ref(a)).is_some()).count();
                    assert_eq!(n, 1, "{p:?} on Java {java}: {a:?}");
                    let has = |s: &str| a.iter().any(|a| a.contains(s));
                    assert!(!has("UseZGC") || java >= 21);
                    assert!(!has("ZGenerational") || java < 23);
                    assert!(!has("CompactObjectHeaders") || java >= 25);
                    assert!(!has("PeriodicGC") || java >= 12);
                    assert!(!(has("SerialGC") && has("StringDedup")) || java >= 18);
                    assert!(!has("G1") || !has("UseZGC"));
                    let unlock = a.iter().position(|a| a.contains("UnlockExperimental"));
                    let locked = a.iter().position(|a| a.contains("G1NewSizePercent"));
                    assert!(locked.is_none() || unlock < locked && unlock.is_some());
                }
            }
        }
        assert!(flags(Preset::Custom, &env(25, 4096, 8)).is_empty());
    }

    #[test]
    fn old_windows_and_32_bit() {
        let old = Env { zgc: false, ..env(21, 4096, 16) };
        assert_eq!(collector(&args(Preset::LowLatency, &old)), Some("G1"));
        let small = Env { is_32bit: true, ..env(25, 1024, 4) };
        assert!(!args(Preset::Balanced, &small).iter().any(|a| a.contains("CompactObject")));
    }

    #[test]
    fn the_user_wins() {
        let e = env(25, 4096, 16);
        let mine = vec!["-XX:+UseShenandoahGC".to_string()];
        let left: Vec<_> = without_conflicts(flags(Preset::LowLatency, &e), &mine).into_iter().map(|f| f.arg).collect();
        assert_eq!(left, ["-XX:+AlwaysPreTouch", "-XX:+UseCompactObjectHeaders"]);
        assert_eq!(without_conflicts(flags(Preset::Balanced, &e), &["-Dx=1".into()]).len(), flags(Preset::Balanced, &e).len());
        assert!(sets_heap(&["-Xmx3G".into()]) && !sets_heap(&["-Xms3G".into()]));
        assert_eq!(collector(&["-XX:+UseG1GC".into(), "-XX:+UseZGC".into()]), Some("ZGC"));
    }

    #[test]
    fn ids() {
        assert_eq!(Preset::LowLatency.id(), "low-latency");
        assert_eq!(Preset::parse("vanilla-default"), Preset::VanillaDefault);
        assert_eq!(Preset::parse("from-the-future"), Preset::Auto);
        assert!(ALL.iter().all(|p| Preset::parse(&p.id()) == *p));
    }
}
