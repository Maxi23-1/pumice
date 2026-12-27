//! JVM options that make a run measurable. `pumice-insight` decides them and reads the files.

use pumice_base::prelude::*;
use pumice_insight::perf;

#[derive(Default)]
pub struct Recording {
    pub args: Vec<String>,
    /// Read while the game runs, for the memory graph.
    pub gc_log: Option<PathBuf>,
}

/// The paths in the options are relative: the game has to start in its own folder.
pub fn prepare(ctx: &Ctx, instance: &str, session: &str, java: u32, record: bool) -> Result<Recording> {
    let args = perf::jvm_args(ctx, instance, session, java, record)?;
    let dir = perf::run_dir(ctx, instance, session);
    if !args.is_empty() {
        return Ok(Recording { args, gc_log: Some(dir.join("gc.log")) });
    }
    // Java 8 has another log format, which only serves the memory graph. It gets another name so
    // that nobody mistakes it for the new one.
    std::fs::create_dir_all(&dir)?;
    let rel = format!("../insight/runs/{}/gc-java8.log", fsx::sanitize_filename(session));
    Ok(Recording { args: vec![format!("-Xloggc:{rel}")], gc_log: Some(dir.join("gc-java8.log")) })
}
