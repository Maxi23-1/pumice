//! Output. Results go to stdout, everything else to stderr, so pipes stay clean.

use pumice_core::Pumice;
use pumice_core::base::prelude::*;
use pumice_core::base::rpc::Method;
use pumice_core::base::tasks::{TaskInfo, TaskState, Unit};
use std::io::{IsTerminal, Write};
use std::time::Duration;

/// How to print. `json` is what programs and agents should use.
#[derive(Debug, Clone, Copy)]
pub struct Mode {
    pub json: bool,
    pub quiet: bool,
    /// Do not wait for background tasks.
    pub detach: bool,
}

/// One JSON value per line.
pub fn line<T: Serialize>(v: &T) {
    let mut out = std::io::stdout().lock();
    // A closed pipe (`pumice ... | head`) is not an error worth reporting.
    let _ = serde_json::to_writer(&mut out, v);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

pub fn pretty<T: Serialize>(v: &T) {
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer_pretty(&mut out, v);
    let _ = out.write_all(b"\n");
}

pub fn text(s: impl AsRef<str>) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(s.as_ref().as_bytes());
    let _ = out.write_all(b"\n");
}

/// Call a method. Background tasks are followed to the end and answer with their result.
pub async fn call(p: &Pumice, name: &str, params: Value, mode: Mode) -> Result<Value> {
    let result = p.call(name, params).await?;
    let Some(task) = started(p, name, &result).filter(|_| !mode.detach) else { return Ok(result) };
    finish(p, task, mode).await
}

/// Follow a task to its end and return what it produced.
pub async fn finish(p: &Pumice, task: TaskInfo, mode: Mode) -> Result<Value> {
    let done = follow(p, task, mode).await?;
    match done.state {
        TaskState::Done => Ok(done.result.filter(|v| !v.is_null()).unwrap_or_else(|| json!({ "ok": true }))),
        _ => Err(done.error.unwrap_or_else(Error::cancelled)),
    }
}

/// The background task behind an answer, if there is one. Some methods return it inside a larger
/// answer, such as `content.install`, which may also return only a plan.
pub fn started(p: &Pumice, name: &str, result: &Value) -> Option<TaskInfo> {
    let whole = p.api.get(name).is_some_and(|m: &Method| m.task);
    serde_json::from_value(if whole { result.clone() } else { result.get("task")?.clone() }).ok()
}

/// Wait for a task while showing progress on stderr: a live line for people, NDJSON with `--json`.
/// Ctrl+C cancels the task instead of leaving half of the work behind.
async fn follow(p: &Pumice, task: TaskInfo, mode: Mode) -> Result<TaskInfo> {
    let tasks = &p.ctx.tasks;
    let live = std::io::stderr().is_terminal() && !mode.json;
    let mut tick = tokio::time::interval(Duration::from_millis(if live { 120 } else { 1000 }));
    let wait = tasks.wait(&task.id);
    tokio::pin!(wait);
    let mut last = String::new();
    let done = loop {
        tokio::select! {
            done = &mut wait => break done?,
            _ = tokio::signal::ctrl_c() => { let _ = tasks.cancel(&task.id); }
            _ = tick.tick(), if !mode.quiet => {
                let Ok(now) = tasks.get(&task.id) else { continue };
                if mode.json {
                    let line = json!({
                        "task": now.id, "title": now.title.en, "stage": now.stage.as_ref().map(|s| &s.en),
                        "progress": now.progress, "done": now.done, "total": now.total, "bytesPerSec": now.bytes_per_sec,
                    }).to_string();
                    if line != last { eprintln!("{line}"); last = line; }
                } else if live {
                    eprint!("\r\x1b[2K{}", describe(&now));
                } else {
                    let line = now.stage.as_ref().unwrap_or(&now.title).to_string();
                    if line != last { eprintln!("{line}"); last = line; }
                }
            }
        }
    };
    if live && !mode.quiet {
        eprint!("\r\x1b[2K");
    }
    Ok(done)
}

fn describe(t: &TaskInfo) -> String {
    let mut s = String::new();
    if let Some(p) = t.progress {
        let filled = (p.clamp(0.0, 1.0) * 24.0).round() as usize;
        s += &format!("{}{} {:>3.0}%  ", "█".repeat(filled), "░".repeat(24 - filled), p * 100.0);
    }
    s += &t.stage.as_ref().unwrap_or(&t.title).to_string();
    if t.unit == Unit::Bytes && t.bytes_per_sec > 0 {
        s += &format!("  {}/s", bytes(t.bytes_per_sec));
    }
    s.chars().take(110).collect()
}

pub fn bytes(n: u64) -> String {
    let mut v = n as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{n} B") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} TB")
}

pub fn duration(secs: u64) -> String {
    match (secs / 3600, secs % 3600 / 60) {
        (0, 0) => format!("{secs} s"),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Heading of a column and how to read its text from a row.
pub type Column<'a> = (&'a str, &'a dyn Fn(&Value) -> String);

/// A plain aligned table.
pub fn table(rows: &[Value], columns: &[Column]) {
    if rows.is_empty() {
        return eprintln!("Nothing here.");
    }
    let cells: Vec<Vec<String>> = rows.iter().map(|r| columns.iter().map(|(_, f)| f(r)).collect()).collect();
    let width = |i: usize| cells.iter().map(|r| r[i].chars().count()).chain([columns[i].0.len()]).max().unwrap_or(0).min(60);
    let widths: Vec<usize> = (0..columns.len()).map(width).collect();
    let row = |cells: &mut dyn Iterator<Item = &str>| {
        let line: Vec<String> = cells
            .zip(&widths)
            .map(|(c, w)| {
                let c: String = if c.chars().count() > *w { c.chars().take(w - 1).chain(['…']).collect() } else { c.to_string() };
                format!("{c:<w$}")
            })
            .collect();
        text(line.join("  ").trim_end());
    };
    row(&mut columns.iter().map(|(n, _)| *n));
    cells.iter().for_each(|r| row(&mut r.iter().map(String::as_str)));
}

/// `field("a.b")` reads a nested value as text.
pub fn field(path: &'static str) -> impl Fn(&Value) -> String {
    move |v| {
        let mut v = v;
        for k in path.split('.') {
            v = &v[k];
        }
        match v {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            // Backend text carries its English rendering.
            Value::Object(o) if o.contains_key("en") => o["en"].as_str().unwrap_or_default().to_string(),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(900), "900 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3.0 GB");
        assert_eq!(duration(59), "59 s");
        assert_eq!(duration(7260), "2 h 1 min");
        assert_eq!(field("a.b")(&json!({ "a": { "b": 3 } })), "3");
        assert_eq!(field("t")(&json!({ "t": { "key": "x", "en": "Hello" } })), "Hello");
        assert_eq!(field("no.way")(&json!({})), "");
    }
}
