//! The install steps that Forge and NeoForge ship inside their installers, run natively.
//!
//! An installer is a zip with a description of small Java programs to run. Doing it here instead
//! of starting the installer shares the download pool, and gives real progress and cancellation.

use crate::meta::maven::Coord;
use crate::meta::model::Library;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_base::zipx;
use std::collections::BTreeMap;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};

/// `install_profile.json` in its current format.
#[derive(Debug, Clone, Deserialize)]
pub struct InstallProfile {
    #[serde(default)]
    pub minecraft: String,
    /// Name of the version file inside the installer.
    pub json: String,
    #[serde(default)]
    pub data: BTreeMap<String, Sided>,
    #[serde(default)]
    pub processors: Vec<Processor>,
    #[serde(default)]
    pub libraries: Vec<Library>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sided {
    #[serde(default)]
    pub client: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Processor {
    /// Missing means both sides.
    pub sides: Option<Vec<String>>,
    pub jar: String,
    #[serde(default)]
    pub classpath: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub outputs: BTreeMap<String, String>,
}

impl Processor {
    fn for_client(&self) -> bool {
        self.sides.as_ref().is_none_or(|s| s.iter().any(|s| s == "client"))
    }
}

/// Values for `{TOKENS}`, with files already resolved to absolute paths.
pub struct Vars {
    pub libraries: PathBuf,
    pub values: BTreeMap<String, String>,
}

impl Vars {
    /// `[a:b:c]` is a library, `'text'` is text, anything else is a file inside the installer.
    pub fn data(&self, raw: &str, extract: &mut dyn FnMut(&str) -> Result<PathBuf>) -> Result<String> {
        if let Some(name) = bracketed(raw) {
            return self.library(name);
        }
        if let Some(text) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
            return Ok(text.to_string());
        }
        Ok(show(&extract(raw.trim_start_matches('/'))?))
    }

    /// One argument of a processor.
    pub fn arg(&self, raw: &str) -> Result<String> {
        match bracketed(raw) {
            Some(name) => self.library(name),
            None => self.replace(raw),
        }
    }

    fn library(&self, name: &str) -> Result<String> {
        Ok(show(&fsx::safe_join(&self.libraries, &Coord::parse(name)?.path())?))
    }

    /// `{KEY}` becomes its value, `'text'` loses its quotes and `\x` becomes `x`.
    fn replace(&self, raw: &str) -> Result<String> {
        let bad = |what: String| Error::corrupt(format!("The installer uses {what} in \"{raw}\""));
        let mut out = String::with_capacity(raw.len());
        let mut it = raw.chars();
        while let Some(c) = it.next() {
            match c {
                '\\' => out.push(it.next().ok_or_else(|| bad("an unfinished escape".into()))?),
                '{' | '\'' => {
                    let end = if c == '{' { '}' } else { '\'' };
                    let mut body = String::new();
                    loop {
                        match it.next() {
                            Some('\\') => body.extend(it.next()),
                            Some(x) if x == end => break,
                            Some(x) => body.push(x),
                            None => return Err(bad("an unfinished token".into())),
                        }
                    }
                    if c == '{' {
                        out.push_str(self.values.get(&body).ok_or_else(|| bad(format!("the unknown value {{{body}}}")))?);
                    } else {
                        out.push_str(&body);
                    }
                }
                c => out.push(c),
            }
        }
        Ok(out)
    }
}

fn bracketed(s: &str) -> Option<&str> {
    s.strip_prefix('[')?.strip_suffix(']')
}

fn show(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Read an attribute of a manifest, joining its continuation lines.
pub fn manifest_attribute(manifest: &str, name: &str) -> Option<String> {
    let mut lines: Vec<String> = vec![];
    for line in manifest.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (line.strip_prefix(' '), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    lines.iter().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

pub fn main_class(jar: &Path) -> Result<String> {
    let name = jar.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let m = zipx::read_entry(&mut zipx::open(jar)?, "META-INF/MANIFEST.MF")?.with_ctx(|| format!("{name} has no manifest"))?;
    manifest_attribute(&String::from_utf8_lossy(&m), "Main-Class").with_ctx(|| format!("{name} has no main class"))
}

pub struct Job<'a> {
    pub java: &'a Path,
    pub installer: &'a Path,
    pub profile: &'a InstallProfile,
    pub client_jar: &'a Path,
    pub mc_version: &'a str,
    /// The folder that contains `libraries`.
    pub root: &'a Path,
    pub libraries: &'a Path,
    /// Scratch folder. Removed by the caller.
    pub tmp: &'a Path,
}

/// Run every client-side step. `redo` ignores results from an earlier run.
pub async fn run(job: Job<'_>, redo: bool, task: &TaskCtx) -> Result<()> {
    let steps: Vec<&Processor> = job.profile.processors.iter().filter(|p| p.for_client()).collect();
    if steps.is_empty() {
        return Ok(());
    }
    let vars = prepare_vars(&job).await?;
    task.total(steps.len() as u64, pumice_base::tasks::Unit::Items);
    let sep = crate::platform::Platform::current().path_separator().to_string();
    for (i, p) in steps.iter().enumerate() {
        task.check()?;
        task.stage(text!("game.stage.processors", "Preparing the mod loader ({step} of {total})", step = i + 1, total = steps.len()));
        let outputs: Vec<(PathBuf, String)> =
            p.outputs.iter().map(|(k, v)| Ok((PathBuf::from(vars.arg(k)?), vars.arg(v)?))).collect::<Result<_>>()?;
        if !redo && !outputs.is_empty() && check_outputs(outputs.clone()).await?.is_none() {
            task.advance(1);
            continue;
        }
        let jar = PathBuf::from(vars.library(&p.jar)?);
        let mut cp = vec![show(&jar)];
        for c in &p.classpath {
            let path = vars.library(c)?;
            if !cp.contains(&path) {
                cp.push(path);
            }
        }
        let main = {
            let jar = jar.clone();
            fsx::blocking(move || main_class(&jar)).await?
        };
        let mut args = vec!["-cp".to_string(), cp.join(&sep), main];
        for a in &p.args {
            args.push(vars.arg(a)?);
        }
        let name = p.jar.split(':').nth(1).unwrap_or("installer step").to_string();
        run_java(job.java, &args, job.tmp, task).await.map_err(|e| e.context(format!("Installing the mod loader ({name})")))?;
        if let Some(bad) = check_outputs(outputs).await? {
            return Err(Error::corrupt(format!("{name} produced a wrong file: {}", bad.display()))
                .hint("Try again. If it keeps failing, pick another loader version."));
        }
        task.advance(1);
    }
    Ok(())
}

async fn prepare_vars(job: &Job<'_>) -> Result<Vars> {
    let mut vars = Vars { libraries: job.libraries.to_path_buf(), values: BTreeMap::new() };
    let builtin = [
        ("SIDE", "client".to_string()),
        ("MINECRAFT_JAR", show(job.client_jar)),
        ("MINECRAFT_VERSION", job.mc_version.to_string()),
        ("ROOT", show(job.root)),
        ("INSTALLER", show(job.installer)),
        ("LIBRARY_DIR", show(job.libraries)),
    ];
    vars.values.extend(builtin.map(|(k, v)| (k.to_string(), v)));
    let (data, installer, tmp) = (job.profile.data.clone(), job.installer.to_path_buf(), job.tmp.to_path_buf());
    fsx::blocking(move || {
        let mut zip = zipx::open(&installer)?;
        let mut extract = |name: &str| -> Result<PathBuf> {
            let bytes = zipx::read_entry(&mut zip, name)?.with_ctx(|| format!("The installer has no file {name}"))?;
            let out = fsx::safe_join(&tmp, name)?;
            fsx::write_atomic(&out, &bytes)?;
            Ok(out)
        };
        for (key, sided) in data {
            // Values that only make sense on a server are empty here.
            if !sided.client.is_empty() {
                let v = vars.data(&sided.client, &mut extract)?;
                vars.values.insert(key, v);
            }
        }
        Ok(vars)
    })
    .await
}

/// The first output that is missing or different. Wrong files are deleted so that no step reuses them.
async fn check_outputs(outputs: Vec<(PathBuf, String)>) -> Result<Option<PathBuf>> {
    fsx::blocking(move || {
        for (path, want) in outputs {
            let ok = path.is_file() && sha1_file(&path).is_ok_and(|(h, _)| h.eq_ignore_ascii_case(&want));
            if !ok {
                let _ = std::fs::remove_file(&path);
                return Ok(Some(path));
            }
        }
        Ok(None)
    })
    .await
}

/// Run a Java tool to completion. On failure the error carries the end of its output.
pub async fn run_java(java: &Path, args: &[String], cwd: &Path, task: &TaskCtx) -> Result<Vec<String>> {
    let mut cmd = std::process::Command::new(java);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::proc::hide_window(&mut cmd);
    pumice_base::child::clean_env(&mut cmd);
    let mut child = tokio::process::Command::from(cmd).kill_on_drop(true).spawn().ctx("Starting Java")?;
    let tail = Arc::new(parking_lot::Mutex::new(std::collections::VecDeque::<String>::new()));
    let mut readers = vec![];
    fn pump(
        r: impl tokio::io::AsyncRead + Unpin + Send + 'static,
        tail: Arc<parking_lot::Mutex<std::collections::VecDeque<String>>>,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut r = BufReader::new(r);
            let mut line = vec![];
            while matches!(r.read_until(b'\n', &mut line).await, Ok(n) if n > 0) {
                let s = String::from_utf8_lossy(&line).trim_end().to_string();
                line.clear();
                let mut t = tail.lock();
                if t.len() == 200 {
                    t.pop_front();
                }
                t.push_back(s);
            }
        })
    }
    readers.extend(child.stdout.take().map(|o| pump(o, tail.clone())));
    readers.extend(child.stderr.take().map(|o| pump(o, tail.clone())));
    let status = tokio::select! {
        s = child.wait() => s?,
        _ = task.cancelled() => {
            let _ = child.kill().await;
            return Err(Error::cancelled());
        }
    };
    for r in readers {
        let _ = r.await;
    }
    let lines: Vec<String> = tail.lock().iter().cloned().collect();
    if status.success() {
        return Ok(lines);
    }
    let end = lines[lines.len().saturating_sub(12)..].join("\n");
    Err(Error::external(format!("Java stopped with code {}", status.code().unwrap_or(-1))).details(json!({ "output": end })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Vars {
        Vars {
            libraries: PathBuf::from("libs"),
            values: [("ROOT", "C:/root"), ("MINECRAFT_JAR", "client.jar"), ("SIDE", "client")]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into(),
        }
    }

    #[test]
    fn substitution() {
        let v = vars();
        assert_eq!(v.arg("{ROOT}/libraries/").unwrap(), "C:/root/libraries/");
        assert_eq!(v.arg("--input").unwrap(), "--input");
        assert_eq!(v.arg("'{ROOT}'").unwrap(), "{ROOT}");
        assert_eq!(v.arg(r"a\{b\}\\c").unwrap(), r"a{b}\c");
        assert_eq!(v.arg("{SIDE}-{MINECRAFT_JAR}").unwrap(), "client-client.jar");
        let lib = v.arg("[net.minecraft:client:1.21.1-20240808.144430:mappings@txt]").unwrap().replace('\\', "/");
        assert_eq!(lib, "libs/net/minecraft/client/1.21.1-20240808.144430/client-1.21.1-20240808.144430-mappings.txt");
        assert!(v.arg("{NOPE}").unwrap_err().message.contains("{NOPE}"));
        assert!(v.arg("{ROOT").is_err());
        assert!(v.arg("[../../x:y:z]").is_err());
    }

    #[test]
    fn data_values() {
        let v = vars();
        let mut asked = vec![];
        let mut extract = |n: &str| {
            asked.push(n.to_string());
            Ok(PathBuf::from("tmp").join(n))
        };
        assert_eq!(v.data("'26.4.1-1'", &mut extract).unwrap(), "26.4.1-1");
        assert!(v.data("[a.b:c:1]", &mut extract).unwrap().replace('\\', "/").ends_with("a/b/c/1/c-1.jar"));
        assert!(v.data("/data/client.lzma", &mut extract).unwrap().contains("client.lzma"));
        assert_eq!(asked, ["data/client.lzma"]);
    }

    #[test]
    fn manifests_unfold() {
        let m = "Manifest-Version: 1.0\r\nMain-Class: net.neoforged.installert\r\n ools.ConsoleTool\r\nX: y\r\n\r\nName: a\r\n";
        assert_eq!(manifest_attribute(m, "main-class").unwrap(), "net.neoforged.installertools.ConsoleTool");
        assert_eq!(manifest_attribute(m, "X").unwrap(), "y");
        assert_eq!(manifest_attribute(m, "Nope"), None);
    }

    #[test]
    fn real_profile_shape() {
        let p: InstallProfile = serde_json::from_value(json!({
            "spec": 1, "profile": "NeoForge", "version": "neoforge-26.4.1.7-beta", "minecraft": "26.4.1", "json": "/version.json",
            "data": {"PATCHED": {"client": "[net.neoforged:minecraft-client-patched:26.4.1.7-beta]", "server": "[x:y:1]"}},
            "processors": [
                {"sides": ["server"], "jar": "a:b:1", "classpath": [], "args": []},
                {"jar": "net.neoforged.installertools:installertools:4.0.17:fatjar", "classpath": [], "args": ["--output", "{PATCHED}"]}
            ],
            "libraries": []
        }))
        .unwrap();
        let client: Vec<_> = p.processors.iter().filter(|p| p.for_client()).collect();
        assert_eq!(client.len(), 1);
        assert!(client[0].outputs.is_empty());
    }
}
