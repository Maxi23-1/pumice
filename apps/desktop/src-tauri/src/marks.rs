//! Where the time goes between the click and the first frame. Only collected for the benchmark.

use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970, the only clock that this program and the page have in common.
type Marks = (f64, Vec<(String, f64)>);
static MARKS: Mutex<Option<Marks>> = Mutex::new(None);

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Whether the benchmark asks for numbers.
pub fn wanted() -> bool {
    std::env::var_os("PUMICE_BENCH_COLD_START").is_some()
}

pub fn start() {
    if wanted() {
        *MARKS.lock() = Some((now(), vec![]));
    }
}

pub fn add(name: &str) {
    if let Some((_, list)) = MARKS.lock().as_mut() {
        list.push((name.into(), now()));
    }
}

/// Moments that the page noted down.
pub fn add_page(marks: BTreeMap<String, f64>) {
    if let Some((_, list)) = MARKS.lock().as_mut() {
        list.extend(marks.into_iter().map(|(k, v)| (format!("page.{k}"), v)));
    }
}

/// All moments, counted from the start of the program.
pub fn take() -> serde_json::Map<String, serde_json::Value> {
    let Some((start, mut list)) = MARKS.lock().take() else { return Default::default() };
    list.sort_by(|a, b| a.1.total_cmp(&b.1));
    list.into_iter().map(|(k, v)| (k, ((v - start).round() as i64).into())).collect()
}
