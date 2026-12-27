//! Try JVM options on the real Java before the game depends on them.
//!
//! One wrong option and Java does not start. On Windows, `javaw` then shows a message box and the
//! game appears to hang. A quick test run finds it first, and names it. Each combination is only
//! tested once.

use crate::java::JavaRuntime;
use pumice_base::prelude::*;
use std::collections::VecDeque;
use std::process::Stdio;

const REMEMBER: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Fine,
    /// The options of the preset do not work with this Java. The user's own ones do.
    PresetRefused,
}

#[derive(Default, Serialize, Deserialize)]
struct Known {
    good: VecDeque<String>,
}

pub fn check(ctx: &Ctx, java: &JavaRuntime, preset: &[String], user: &[String]) -> Result<Verdict> {
    // Sizes change with every launch and were computed to be valid. Reserving them here would
    // only cost time.
    let preset: Vec<&String> = preset.iter().filter(|a| !a.starts_with("-Xm") && *a != "-XX:+AlwaysPreTouch").collect();
    let all: Vec<&String> = preset.iter().copied().chain(user).collect();
    if all.is_empty() {
        return Ok(Verdict::Fine);
    }
    let stamp = fsx::mtime_ms(&java.path).unwrap_or(0);
    let key = key(java, stamp, &preset, user);
    let file = ctx.paths.cache().join("java-options.json");
    let mut known: Known = fsx::read_json_opt(&file).ok().flatten().unwrap_or_default();
    if known.good.contains(&key) {
        return Ok(Verdict::Fine);
    }
    if attempt(java, &all).is_none() {
        known.good.push_back(key);
        while known.good.len() > REMEMBER {
            known.good.pop_front();
        }
        let _ = fsx::write_json(&file, &known);
        return Ok(Verdict::Fine);
    }
    if !user.is_empty()
        && let Some(why) = attempt(java, &user.iter().collect::<Vec<_>>())
    {
        return Err(Error::invalid(format!("Java {} does not accept your JVM options: {why}", java.major))
            .hint("Correct them in the Java settings of the instance."));
    }
    tracing::warn!(java = %java.path.display(), "this Java refuses the options of the preset, starting without them");
    Ok(Verdict::PresetRefused)
}

/// What makes a test run valid for later launches. The numbers of the preset follow the memory of the
/// moment and stay within limits Java accepts, so they do not call for a new one.
fn key(java: &JavaRuntime, stamp: i64, preset: &[&String], user: &[String]) -> String {
    let preset: Vec<String> = preset.iter().map(|a| a.chars().filter(|c| !c.is_ascii_digit()).collect()).collect();
    format!("{}|{stamp}|{}|{}", java.path.display(), preset.join(" "), user.join(" "))
}

/// The complaint of Java, or `None` when it starts.
fn attempt(java: &JavaRuntime, args: &[&String]) -> Option<String> {
    let mut cmd = std::process::Command::new(&java.path);
    cmd.args(args).arg("-version").stdin(Stdio::null());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => return Some(e.to_string()),
    };
    if out.status.success() {
        return None;
    }
    let text = [out.stderr, out.stdout].iter().map(|b| String::from_utf8_lossy(b).into_owned()).collect::<String>();
    let line = text
        .lines()
        .find(|l| {
            ["Unrecognized", "Invalid", "Conflicting", "Multiple garbage", "Error opening", "too small", "exceeds", "must be"]
                .iter()
                .any(|w| l.contains(w))
        })
        .or_else(|| text.lines().find(|l| !l.trim().is_empty() && !l.contains("Could not create")))
        .unwrap_or("it did not start");
    Some(line.trim().trim_start_matches("Error: ").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Platform;
    use crate::tuning::presets::{ALL, Env, flags};
    use std::collections::BTreeSet;

    fn java(major: u32) -> JavaRuntime {
        JavaRuntime { path: "java".into(), major, version: String::new(), arch: "x64".into(), vendor: String::new(), managed: false }
    }

    #[test]
    fn the_key_ignores_what_changes_by_itself() {
        let list = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        let of = |preset: &str, user: &[String]| key(&java(25), 1, &list(preset).iter().collect::<Vec<_>>(), user);
        assert_eq!(of("-XX:+UseG1GC -XX:G1HeapRegionSize=16M", &[]), of("-XX:+UseG1GC -XX:G1HeapRegionSize=8M", &[]));
        assert_ne!(of("-XX:+UseG1GC", &[]), of("-XX:+UseZGC", &[]));
        assert_ne!(of("-XX:+UseG1GC", &["-Xss1M".into()]), of("-XX:+UseG1GC", &["-Xss2M".into()]), "the user's numbers can be wrong");
    }

    /// Every preset on every Java of this computer, for small and large machines.
    #[tokio::test]
    #[ignore = "starts the installed Java versions many times"]
    async fn live_flags_are_accepted() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        let found = crate::java::list(&ctx, true).await.unwrap();
        let mut jobs: Vec<(JavaRuntime, Vec<String>)> = vec![];
        for rt in found {
            let mut seen = BTreeSet::new();
            for preset in ALL {
                for (heap, threads, free) in [(512, 2, 1000), (1024, 4, 1000), (2048, 8, 9000), (4096, 16, 4000), (8192, 16, 60000)] {
                    let env = Env::new(
                        &Platform::current().with_arch(rt.arch().unwrap_or(Platform::current().arch)),
                        rt.major,
                        heap,
                        threads,
                        free,
                    );
                    if env.is_32bit && heap > 1024 {
                        continue;
                    }
                    // Reserving memory for real says nothing about the option.
                    let mut args: Vec<String> =
                        flags(preset, &env).into_iter().map(|f| f.arg).filter(|a| a != "-XX:+AlwaysPreTouch").collect();
                    args.push(format!("-Xmx{heap}m"));
                    if seen.insert(args.clone()) {
                        jobs.push((rt.clone(), args));
                    }
                }
            }
        }
        assert!(!jobs.is_empty(), "no Java found");
        let bad: Vec<String> = std::thread::scope(|s| {
            let parts: Vec<_> = jobs
                .chunks(jobs.len().div_ceil(4))
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .filter_map(|(rt, a)| {
                                attempt(rt, &a.iter().collect::<Vec<_>>()).map(|e| format!("Java {}: {e} ({a:?})", rt.version))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        assert!(bad.is_empty(), "{} of {}: {bad:#?}", bad.len(), jobs.len());
    }
}
