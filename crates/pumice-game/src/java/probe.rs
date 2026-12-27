//! Read the version of a Java installation, without starting it when possible.

use super::JavaRuntime;
use crate::platform::Arch;
use pumice_base::prelude::*;
use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::time::Duration;

/// `1.8.0_431` is 8, `25.0.2` is 25, `8u51` is 8.
pub fn major_of(version: &str) -> Option<u32> {
    let v = version.trim().trim_start_matches("1.");
    v.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok().filter(|m| *m >= 5)
}

pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let nums =
        |s: &str| -> Vec<u32> { s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect() };
    nums(a).cmp(&nums(b))
}

/// The executable for a folder that is a Java home, a runtime bundle, or the executable itself.
pub fn executable(path: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    if path.is_file() {
        let n = path.file_name()?.to_string_lossy().to_ascii_lowercase();
        // `javaw` prints nothing, which would break probing and servers.
        let sibling = path.with_file_name(name);
        return if n.starts_with("javaw") && sibling.is_file() { Some(sibling) } else { Some(path.to_path_buf()) };
    }
    ["bin", "Contents/Home/bin", "jre.bundle/Contents/Home/bin", "jre/bin", ""]
        .iter()
        .map(|d| path.join(d).join(name))
        .find(|p| p.is_file())
        // One spelling for each file, whatever separators the parts came with.
        .map(|p| p.components().collect())
}

#[derive(Default, Serialize, Deserialize)]
struct Probes {
    #[serde(default)]
    by_path: BTreeMap<String, Probe>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Probe {
    mtime: i64,
    runtime: JavaRuntime,
}

/// Probe with a small disk cache, keyed by path and modification time.
pub fn probe_cached(ctx: &Ctx, path: &Path) -> Result<JavaRuntime> {
    // A relative path would run whatever the current folder holds.
    if !path.is_absolute() {
        return Err(Error::invalid(format!("Give the full path of Java, not \"{}\"", path.display())));
    }
    let exe = executable(path).ok_or_else(|| Error::not_found(format!("There is no Java in {}", path.display())))?;
    let mtime = fsx::mtime_ms(&exe).unwrap_or(0);
    let key = exe.to_string_lossy().into_owned();
    let file = ctx.paths.cache().join("java-probes.json");
    let mut probes: Probes = fsx::read_json_opt(&file).ok().flatten().unwrap_or_default();
    if let Some(p) = probes.by_path.get(&key).filter(|p| p.mtime == mtime) {
        return Ok(p.runtime.clone());
    }
    let runtime = probe(&exe)?;
    probes.by_path.insert(key, Probe { mtime, runtime: runtime.clone() });
    if let Err(e) = fsx::write_json(&file, &probes) {
        tracing::debug!("could not remember a Java probe: {e}");
    }
    Ok(runtime)
}

pub fn probe(exe: &Path) -> Result<JavaRuntime> {
    if let Some(rt) = from_release_file(exe) {
        return Ok(rt);
    }
    run_probe(exe)
}

/// The `release` file in a Java home answers everything in a fraction of a millisecond.
fn from_release_file(exe: &Path) -> Option<JavaRuntime> {
    let home = exe.parent()?.parent()?;
    // In a Java 8 JDK the file belongs to the folder above `jre`.
    let text = [Some(home), home.parent().filter(|_| home.ends_with("jre"))]
        .into_iter()
        .flatten()
        .find_map(|d| std::fs::read_to_string(d.join("release")).ok())?;
    let get = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_string())
            .filter(|v| !v.is_empty())
    };
    let version = get("JAVA_VERSION")?;
    let arch = Arch::parse(&get("OS_ARCH")?)?;
    let mut vendor = get("IMPLEMENTOR")
        .unwrap_or_else(|| if home.to_string_lossy().contains("java-runtime") { "Mojang".into() } else { "Unknown".into() });
    if get("JVM_VARIANT").is_some_and(|v| v.eq_ignore_ascii_case("openj9")) || get("SEMANTIC_VERSION").is_some() && text.contains("openj9")
    {
        vendor = format!("{vendor} OpenJ9");
    }
    Some(JavaRuntime { path: exe.to_path_buf(), major: major_of(&version)?, version, arch: arch.as_str().into(), vendor, managed: false })
}

fn run_probe(exe: &Path) -> Result<JavaRuntime> {
    let bad = |why: String| Error::external(format!("{} is not a working Java: {why}", exe.display()));
    let mut cmd = Command::new(exe);
    cmd.args(["-XshowSettings:properties", "-version"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| bad(e.to_string()))?;
    let mut stderr = child.stderr.take();
    // The output is a few kilobytes, more than some pipe buffers: read while waiting.
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(e) = &mut stderr {
            let _ = std::io::Read::read_to_end(e, &mut s);
        }
        String::from_utf8_lossy(&s).into_owned()
    });
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if started.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            return Err(bad("it did not answer".into()));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let out = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(bad(out.lines().next().unwrap_or("it failed to start").to_string()));
    }
    parse_properties(exe, &out).ok_or_else(|| bad("it gave an unexpected answer".into()))
}

fn parse_properties(exe: &Path, out: &str) -> Option<JavaRuntime> {
    let get =
        |key: &str| out.lines().find_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('=')).map(|v| v.trim().to_string());
    let version = get("java.version")?;
    let mut vendor = get("java.vendor").unwrap_or_else(|| "Unknown".into());
    if get("java.vm.name").is_some_and(|n| n.contains("OpenJ9")) {
        vendor = format!("{vendor} OpenJ9");
    }
    // Launch stubs such as Oracle's `javapath` point at the real installation here.
    let path = get("java.home").and_then(|h| executable(Path::new(&h))).unwrap_or_else(|| exe.to_path_buf());
    Some(JavaRuntime {
        path,
        major: major_of(&version)?,
        version,
        arch: Arch::parse(&get("os.arch")?)?.as_str().into(),
        vendor,
        managed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        for (v, m) in [("1.8.0_431", 8), ("8u51", 8), ("25.0.2", 25), ("17-ea", 17), ("21", 21), ("25.0.5.1-1", 25), ("1.8.0", 8)] {
            assert_eq!(major_of(v), Some(m), "{v}");
        }
        assert_eq!(major_of("x"), None);
        assert!(compare_versions("1.8.0_431", "1.8.0_51").is_gt());
        assert!(compare_versions("17.0.12", "17.0.8.1").is_gt());
    }

    #[test]
    fn release_file_is_enough() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bin").join(if cfg!(windows) { "java.exe" } else { "java" });
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"not really java").unwrap();
        std::fs::write(
            dir.path().join("release"),
            "IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"21.0.13\"\nOS_ARCH=\"x86_64\"\nOS_NAME=\"Windows\"\n",
        )
        .unwrap();
        let rt = probe(&executable(dir.path()).unwrap()).unwrap();
        assert_eq!((rt.major, rt.arch.as_str(), rt.vendor.as_str()), (21, "x64", "Eclipse Adoptium"));

        std::fs::write(dir.path().join("release"), "IMPLEMENTOR=\"IBM\"\nJAVA_VERSION=\"21\"\nOS_ARCH=\"amd64\"\nJVM_VARIANT=\"Openj9\"\n")
            .unwrap();
        assert!(!probe(&exe).unwrap().is_hotspot());
    }

    #[test]
    fn properties_output() {
        let out = "Property settings:\n    java.home = /nope\n    java.vendor = Azul Systems, Inc.\n    java.version = 1.8.0_402\n    os.arch = aarch64\n\nopenjdk version";
        let rt = parse_properties(Path::new("/x/java"), out).unwrap();
        assert_eq!((rt.major, rt.arch.as_str(), rt.path), (8, "arm64", PathBuf::from("/x/java")));
    }
}
