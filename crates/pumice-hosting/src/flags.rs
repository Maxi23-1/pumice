//! Memory and Java options of a server.

use crate::model::{Extends, JvmPlan, JvmPreset, Server, Software};
use pumice_base::prelude::*;
use pumice_game::tuning::hardware::Hardware;
use pumice_game::tuning::recommend::safe_max;

/// Aikar's options: the G1 collector set up for a server that makes much short-lived garbage.
/// <https://docs.papermc.io/paper/aikars-flags>
const AIKAR: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:+PerfDisableSharedMem",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:MaxTenuringThreshold=1",
];
const NORMAL: &[&str] = &[
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:InitiatingHeapOccupancyPercent=15",
];
/// The same with the sizes Aikar gives for more than 12 GB.
const LARGE: &[&str] = &[
    "-XX:G1NewSizePercent=40",
    "-XX:G1MaxNewSizePercent=50",
    "-XX:G1HeapRegionSize=16M",
    "-XX:G1ReservePercent=15",
    "-XX:InitiatingHeapOccupancyPercent=20",
];

pub const MIN_MB: u32 = 512;

/// The most a server may get here.
pub fn max_mb(hw: &Hardware) -> u32 {
    safe_max(hw.total_mb, false)
}

/// Memory for a new server. Its owner plays on the same computer, so it never takes more than
/// half of what programs can use.
pub fn suggested_mb(hw: &Hardware, software: Software, mods: u32) -> u32 {
    let want = match software.extends() {
        Extends::Mods | Extends::Both => 3072 + (mods * 16).min(5120),
        _ => 2048,
    };
    let cap = (max_mb(hw) / 2).max(1024);
    want.min(cap) / 256 * 256
}

pub fn check_memory(hw: &Hardware, mb: u32) -> Result<()> {
    let max = max_mb(hw).max(MIN_MB);
    if mb < MIN_MB {
        return Err(Error::invalid(format!("A server needs at least {MIN_MB} MB of memory")));
    }
    if mb > max {
        return Err(Error::invalid(format!("This computer can give a server at most {max} MB of memory"))
            .key("error.hosting.memory")
            .hint(format!("It has {} MB in total, and the system and the game need their part.", hw.total_mb)));
    }
    Ok(())
}

pub fn plan(s: &Server, hw: &Hardware) -> JvmPlan {
    let mb = s.memory_mb.min(max_mb(hw).max(MIN_MB));
    let mut warnings = vec![];
    if mb < s.memory_mb {
        warnings.push(text!("hosting.jvm.capped", "Reduced to {mb} MB: this computer cannot give more.", mb = mb));
    }
    // Reserving all memory at once is right on a machine that has it, and a disaster on one that
    // would have to move other programs to the disk for it.
    let roomy = hw.available_mb / 3 * 2 > mb;
    if hw.available_mb > 0 && hw.available_mb < mb {
        warnings.push(text!(
            "hosting.jvm.busy",
            "Only {free} MB of memory are free right now. Close other programs before starting.",
            free = hw.available_mb
        ));
    }
    let mut args = vec![format!("-Xms{}M", if roomy { mb } else { (mb / 4).max(256) }), format!("-Xmx{mb}M")];
    let why = match s.jvm_preset {
        JvmPreset::None => text!("hosting.jvm.none", "Only your own options are used."),
        JvmPreset::Auto => {
            // Unknown options would keep Java from starting. The list was made for one version of
            // Java, and the user may have picked another.
            args.push("-XX:+IgnoreUnrecognizedVMOptions".into());
            let recommended = !s.recommended_flags.is_empty();
            if recommended {
                args.extend(s.recommended_flags.iter().cloned());
            } else {
                args.extend(AIKAR.iter().chain(if mb > 12 * 1024 { LARGE } else { NORMAL }).map(|f| f.to_string()));
            }
            args.retain(|a| a != "-XX:+AlwaysPreTouch");
            if roomy {
                args.push("-XX:+AlwaysPreTouch".into());
            }
            if recommended {
                text!(
                    "hosting.jvm.recommended",
                    "The options that the makers of {software} recommend for this version. They keep the pauses for cleaning memory short.",
                    software = s.software.name()
                )
            } else {
                text!("hosting.jvm.aikar", "Aikar's options, used by most servers. They keep the pauses for cleaning memory short.")
            }
        }
    };
    args.extend(["-Dfile.encoding=UTF-8", "-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8"].map(String::from));
    // Fabric writes its errors in the language of the computer. Guides, helpers and the search for
    // causes only know them in English.
    args.extend(["-Duser.language=en", "-Duser.country=US"].map(String::from));
    args.extend(s.jvm_args.iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()));
    JvmPlan { memory_mb: mb, args, why, warnings }
}
