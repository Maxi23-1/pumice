//! Start-up and idle memory of any desktop launcher.

use crate::summary;
use crate::tree::{Reading, Tree};
use crate::window;
use pumice_core::base::prelude::*;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub struct Plan {
    pub name: String,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<String>,
    pub runs: usize,
    pub settle: Duration,
    pub min_width: i32,
}

struct Run {
    window: Option<f64>,
    /// From the program itself, when it supports the benchmark switch.
    ready: Option<f64>,
    idle: Reading,
    peak: f64,
    idle_cpu: f64,
}

pub fn measure(p: &Plan) -> Result<Value> {
    let mut runs = vec![];
    for i in 0..=p.runs {
        let r = one(p)?;
        eprintln!(
            "{} {i}: window {:?} ms, ready {:?} ms, {:.0} MB in {} processes",
            p.name, r.window, r.ready, r.idle.private_mb, r.idle.processes
        );
        // The first start reads the program from the disk; the others from memory.
        if i > 0 {
            runs.push(r);
        }
    }
    let all = |f: &dyn Fn(&Run) -> Option<f64>| summary(&runs.iter().filter_map(f).collect::<Vec<_>>());
    Ok(json!({
        "kind": "app",
        "name": p.name,
        "program": p.exe.file_name().map(|n| n.to_string_lossy().into_owned()),
        "programMb": (p.exe.metadata()?.len() as f64 / 1048576.0 * 10.0).round() / 10.0,
        "settleSecs": p.settle.as_secs(),
        "windowMs": all(&|r| r.window),
        "readyMs": all(&|r| r.ready),
        "idlePrivateMb": all(&|r| Some(r.idle.private_mb)),
        "idleResidentMb": all(&|r| Some(r.idle.resident_mb)),
        "peakPrivateMb": all(&|r| Some(r.peak)),
        "idleCpuPercent": all(&|r| Some(r.idle_cpu)),
        "processes": runs.last().map(|r| r.idle.processes),
    }))
}

fn one(p: &Plan) -> Result<Run> {
    let mut cmd = Command::new(&p.exe);
    cmd.args(&p.args).env("PUMICE_BENCH_COLD_START", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(dir) = p.exe.parent() {
        cmd.current_dir(dir);
    }
    for e in &p.env {
        let (k, v) = e.split_once('=').ok_or_else(|| Error::invalid(format!("{e} is not KEY=value")))?;
        cmd.env(k, v);
    }
    let start = Instant::now();
    let mut child = cmd.spawn().map_err(|e| Error::external(format!("{} could not be started: {e}", p.exe.display())))?;
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(std::result::Result::ok) {
                if let Some(ms) = serde_json::from_str::<Value>(&line).ok().and_then(|v| v["coldStartMs"].as_f64()) {
                    let _ = tx.send(ms);
                }
            }
        });
    }
    let mut tree = Tree::new(child.id())?;
    let (mut window, mut ready) = (None, None);
    let mut peak: f64 = 0.0;
    // Walking all processes takes a while, so the window is searched more often than the tree.
    let mut pids = tree.pids();
    let mut next_tree = Instant::now();
    while start.elapsed() < Duration::from_secs(60) && window.is_none() {
        if window::visible(&pids, p.min_width) {
            window = Some(start.elapsed().as_secs_f64() * 1000.0);
        }
        if let Ok(ms) = rx.try_recv() {
            ready = Some(ms);
            if cfg!(not(windows)) {
                break;
            }
        }
        if Instant::now() >= next_tree {
            peak = peak.max(tree.read().private_mb);
            pids = tree.pids();
            next_tree = Instant::now() + Duration::from_millis(100);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    let settled = Instant::now() + p.settle;
    while Instant::now() < settled {
        std::thread::sleep(Duration::from_millis(500));
        peak = peak.max(tree.read().private_mb);
    }
    // Processor use over the last three quiet seconds.
    tree.read();
    std::thread::sleep(Duration::from_secs(3));
    let idle = tree.read();
    ready = ready.or_else(|| rx.try_recv().ok());
    if !tree.is_alive() && window.is_none() {
        return Err(Error::external(format!("{} ended by itself before showing a window", p.name)));
    }
    tree.kill();
    let _ = child.wait();
    std::thread::sleep(Duration::from_millis(700));
    Ok(Run { window, ready, idle, peak, idle_cpu: idle.cpu })
}
