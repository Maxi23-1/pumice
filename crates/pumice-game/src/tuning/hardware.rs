//! What this computer can do.

use pumice_base::prelude::*;
use std::sync::OnceLock;

#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    /// Memory of its own. `null` when unknown or shared with the system.
    pub vram_mb: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub total_mb: u32,
    /// Free right now, including what the system can give back at once.
    pub available_mb: u32,
    pub threads: u32,
    pub gpus: Vec<Gpu>,
}

/// Rough class of the machine, for suggestions about in-game settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    VeryLow,
    Low,
    Medium,
    High,
}

impl Hardware {
    /// Memory is measured now; the rest is read once.
    pub fn read(with_gpu: bool) -> Self {
        // When the system does not answer, assume a small computer: too little memory is slow, too
        // much brings everything down.
        let (total_mb, available_mb) = match sysinfo::System::new() {
            Ok(mut s) => {
                s.refresh_memory();
                ((s.total_memory() >> 20) as u32, (s.available_memory() >> 20) as u32)
            }
            Err(e) => {
                tracing::warn!("the memory size is unknown: {e}");
                (8192, 4096)
            }
        };
        static GPUS: OnceLock<Vec<Gpu>> = OnceLock::new();
        Self {
            total_mb,
            available_mb,
            threads: std::thread::available_parallelism().map_or(4, |n| n.get() as u32),
            gpus: if with_gpu { GPUS.get_or_init(gpus).clone() } else { vec![] },
        }
    }

    pub fn tier(&self) -> Tier {
        let vram = self.gpus.iter().filter_map(|g| g.vram_mb).max();
        let shared = self.gpus.iter().all(|g| is_integrated(&g.name)) || self.gpus.is_empty();
        let by_gpu = match vram {
            _ if cfg!(target_os = "macos") => Tier::Medium,
            Some(v) if v >= 7500 && !shared => Tier::High,
            Some(v) if v >= 3500 && !shared => Tier::Medium,
            Some(v) if v >= 1500 && !shared => Tier::Low,
            // Unknown card: do not promise much, but do not punish it either.
            None if !shared => Tier::Medium,
            _ => Tier::Low,
        };
        let by_cpu = match self.threads {
            0..=2 => Tier::VeryLow,
            3..=4 => Tier::Low,
            5..=8 => Tier::Medium,
            _ => Tier::High,
        };
        let by_ram = match self.total_mb {
            0..=4500 => Tier::VeryLow,
            4501..=9000 => Tier::Low,
            9001..=13000 => Tier::Medium,
            _ => Tier::High,
        };
        by_gpu.min(by_cpu).min(by_ram)
    }
}

fn is_integrated(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.contains("intel") && !n.contains("arc"))
        || n.contains("radeon(tm) graphics")
        || n.contains("vega") && n.contains("graphics")
        || n.contains("basic display")
        || n.contains("microsoft")
}

#[cfg(windows)]
fn gpus() -> Vec<Gpu> {
    let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(k) = windows_registry::LOCAL_MACHINE.open(class) else { return vec![] };
    let Ok(keys) = k.keys() else { return vec![] };
    let mut out: Vec<Gpu> = vec![];
    for sub in keys.filter(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())) {
        let Ok(d) = k.open(&sub) else { continue };
        let Ok(name) = d.get_string("DriverDesc") else { continue };
        let vram = d.get_u64("HardwareInformation.qwMemorySize").ok().map(|b| (b >> 20) as u32).filter(|m| *m > 0);
        // Remote desktops and VR programs install displays that are no hardware.
        if name.to_ascii_lowercase().contains("virtual") {
            continue;
        }
        // Drivers leave entries behind when they are updated.
        if !out.iter().any(|g| g.name == name) {
            out.push(Gpu { name, vram_mb: vram });
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn gpus() -> Vec<Gpu> {
    let Ok(rd) = std::fs::read_dir("/sys/class/drm") else { return vec![] };
    let mut out = vec![];
    for e in
        rd.flatten().filter(|e| e.file_name().to_string_lossy().strip_prefix("card").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())))
    {
        let dev = e.path().join("device");
        let read = |f: &str| std::fs::read_to_string(dev.join(f)).map(|s| s.trim().to_string()).ok();
        let Some(vendor) = read("vendor") else { continue };
        let name = match vendor.as_str() {
            "0x10de" => "NVIDIA",
            "0x1002" => "AMD",
            "0x8086" => "Intel",
            _ => continue,
        };
        // Only the AMD driver publishes the size here.
        let vram_mb = read("mem_info_vram_total").and_then(|v| v.parse::<u64>().ok()).map(|b| (b >> 20) as u32);
        out.push(Gpu { name: name.into(), vram_mb });
    }
    out
}

#[cfg(not(any(windows, target_os = "linux")))]
fn gpus() -> Vec<Gpu> {
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers() {
        let hw = |total_mb, threads, name: &str, vram_mb| Hardware {
            total_mb,
            available_mb: total_mb / 2,
            threads,
            gpus: vec![Gpu { name: name.into(), vram_mb }],
        };
        if cfg!(not(target_os = "macos")) {
            assert_eq!(hw(16000, 16, "NVIDIA GeForce RTX 3070", Some(8192)).tier(), Tier::High);
            assert_eq!(hw(16000, 16, "Intel(R) UHD Graphics 630", Some(1024)).tier(), Tier::Low);
        }
        assert_eq!(hw(3900, 2, "Intel(R) HD Graphics 4000", None).tier(), Tier::VeryLow);
        assert!(hw(32000, 4, "NVIDIA GeForce RTX 5090", Some(32000)).tier() <= Tier::Low);
        let real = Hardware::read(true);
        assert!(real.total_mb > 500 && real.threads > 0);
    }
}
