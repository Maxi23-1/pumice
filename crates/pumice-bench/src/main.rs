//! `pumice-bench`: numbers that anybody can reproduce.
//!
//! Every command prints one JSON document with the raw samples, the machine and the method, and
//! `scripts/bench-report.mjs` turns a folder of them into docs/performance.md. The start-up and
//! memory commands work with any launcher, so comparisons use the same yardstick for all.

mod app;
mod core;
mod tree;
mod window;

use clap::{Parser, Subcommand};
use pumice_core::base::prelude::*;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "pumice-bench", version, about = "Measure launchers: start-up, memory, installation and game launch")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start a launcher several times and measure the time to its window and, once idle, its memory.
    App {
        /// Name used in the report.
        #[arg(long)]
        name: String,
        /// Program to start.
        #[arg(long)]
        exe: PathBuf,
        /// Extra arguments for the program.
        #[arg(long)]
        arg: Vec<String>,
        /// Environment for the program, `KEY=value`.
        #[arg(long)]
        env: Vec<String>,
        /// Measured runs. One more is made first and thrown away, to fill the disk cache.
        #[arg(long, default_value_t = 7)]
        runs: usize,
        /// Seconds without input before memory is read.
        #[arg(long, default_value_t = 15)]
        settle: u64,
        /// Smallest window that counts, to skip splash screens.
        #[arg(long, default_value_t = 600)]
        min_width: i32,
    },
    /// Install a version from an empty folder, and then a second instance of the same version.
    Install {
        #[arg(long, default_value = "1.21.1")]
        version: String,
        #[arg(long)]
        loader: Option<String>,
        #[arg(long, default_value_t = 3)]
        runs: usize,
        /// Where to create the temporary folders. Use the disk you want to measure.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Launch an installed instance and measure preparation, time to the menu and to a world.
    Launch {
        /// Data folder of the launcher.
        #[arg(long)]
        home: PathBuf,
        #[arg(long)]
        instance: String,
        /// World folder to enter. Without it, runs end at the menu.
        #[arg(long)]
        world: Option<String>,
        #[arg(long, default_value_t = 5)]
        runs: usize,
        /// Seconds to wait before giving a run up.
        #[arg(long, default_value_t = 240)]
        limit: u64,
    },
    /// Time core operations with many instances: listing, opening, reading content.
    Core {
        #[arg(long, default_value_t = 200)]
        instances: usize,
    },
}

/// Machine and method, stored with every result.
fn environment() -> Value {
    use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
    let kind = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()).with_cpu(CpuRefreshKind::nothing());
    let sys = System::new_with_specifics(kind).ok();
    let cpu = sys.as_ref().and_then(|s| s.cpus().first().map(|c| c.brand().trim().to_string())).unwrap_or_default();
    json!({
        "os": System::long_os_version().ok(),
        "arch": std::env::consts::ARCH,
        "cpu": cpu,
        "threads": std::thread::available_parallelism().map_or(1, |n| n.get()),
        "memoryMb": sys.as_ref().map_or(0, |s| s.total_memory() / 1024 / 1024),
        "freeMemoryMb": sys.as_ref().map_or(0, |s| s.available_memory() / 1024 / 1024),
        "date": pumice_core::base::chrono::Local::now().format("%Y-%m-%d").to_string(),
        "pumice": pumice_core::base::VERSION,
    })
}

/// Median, spread and the samples themselves.
pub fn summary(samples: &[f64]) -> Value {
    let mut s = samples.to_vec();
    s.sort_by(f64::total_cmp);
    let at = |q: f64| {
        let pos = q * (s.len().saturating_sub(1)) as f64;
        let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
        s.get(lo).zip(s.get(hi)).map(|(a, b)| a + (b - a) * pos.fract())
    };
    let round = |v: Option<f64>| v.map(|v| (v * 100.0).round() / 100.0);
    json!({ "median": round(at(0.5)), "p25": round(at(0.25)), "p75": round(at(0.75)), "min": round(at(0.0)), "max": round(at(1.0)), "samples": samples })
}

#[tokio::main]
async fn main() {
    let result = match Cli::parse().command {
        Command::App { name, exe, arg, env, runs, settle, min_width } => {
            app::measure(&app::Plan { name, exe, args: arg, env, runs, settle: Duration::from_secs(settle), min_width })
        }
        Command::Install { version, loader, runs, dir } => core::install(&version, loader.as_deref(), runs, dir).await,
        Command::Launch { home, instance, world, runs, limit } => {
            core::launch(home, &instance, world, runs, Duration::from_secs(limit)).await
        }
        Command::Core { instances } => core::operations(instances).await,
    };
    match result {
        Ok(mut v) => {
            v["environment"] = environment();
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn summaries() {
        let s = super::summary(&[3.0, 1.0, 2.0]);
        assert_eq!((s["median"].as_f64(), s["min"].as_f64(), s["max"].as_f64()), (Some(2.0), Some(1.0), Some(3.0)));
        assert_eq!(super::summary(&[1.0, 2.0])["median"], 1.5);
        assert!(super::summary(&[])["median"].is_null());
    }
}
