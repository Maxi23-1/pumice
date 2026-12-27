//! Logs, cache, disk usage and the diagnostics report.

use base64::Engine;
use base64::prelude::BASE64_STANDARD as STANDARD;
use pumice_base::paths::Paths;
use pumice_base::prelude::*;
use std::fmt::Write as _;
use std::io::{Read, Seek, SeekFrom};
use tracing_subscriber::EnvFilter;

const LOG: &str = "pumice.log";
const MAX_LOG: u64 = 2 * 1024 * 1024;

/// Send logs to stderr, or to `logs/pumice.log` for a windowed app that has no stderr.
/// `PUMICE_LOG` sets the filter; the default keeps warnings only.
pub fn init_logging(file: Option<&Paths>) {
    let filter = EnvFilter::try_from_env("PUMICE_LOG").unwrap_or_else(|_| "warn".into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false);
    let target = file.and_then(|p| {
        let path = p.logs().join(LOG);
        std::fs::create_dir_all(p.logs()).ok()?;
        if path.metadata().is_ok_and(|m| m.len() > MAX_LOG) {
            let _ = std::fs::rename(&path, p.logs().join("pumice.old.log"));
        }
        std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
    });
    // A second initialisation only happens in tests and is harmless.
    let _ = match target {
        Some(f) => builder.with_writer(std::sync::Mutex::new(f)).try_init(),
        None => builder.with_writer(std::io::stderr).try_init(),
    };
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Area {
    /// `instances`, `store`, `assets`, `libraries`, `versions`, `java`, `cache`, `backups` or `servers`.
    id: String,
    path: PathBuf,
    bytes: u64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Cleared {
    bytes: u64,
}

#[derive(Deserialize, JsonSchema)]
struct SaveFileParams {
    /// Where to write, as the user chose it in a dialog.
    path: PathBuf,
    /// Contents in Base64.
    data: String,
}

/// Things the interface makes itself: pictures, tables, texts. Nothing a computer would run.
const SAVED: [&str; 7] = ["png", "jpg", "webp", "json", "csv", "txt", "css"];

fn save_file(p: SaveFileParams) -> Result<Ok_> {
    let ext = p.path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !p.path.is_absolute() || !SAVED.contains(&ext.as_str()) {
        return Err(Error::invalid(format!("Choose a full path that ends in one of: {}", SAVED.join(", "))));
    }
    let bytes = STANDARD.decode(&p.data).map_err(|_| Error::invalid("The contents are not valid Base64"))?;
    fsx::write_atomic(&p.path, &bytes)?;
    Ok(Ok_::Yes)
}

pub fn register(r: &mut Registry) {
    r.add(
        "app.saveFile",
        Scope::System,
        "Write a picture, table or text that the interface made to a place the user chose.",
        |_, p: SaveFileParams| fsx::blocking(move || save_file(p)),
    );
    r.add("app.openDataFolder", Scope::System, "Open the data folder in the file manager.", |ctx, _: NoParams| async move {
        fsx::open_path(ctx.paths.root())?;
        Ok(Ok_::Yes)
    });
    r.add(
        "app.storage",
        Scope::System,
        "Measure the disk space used by each area. Files shared between instances count once per place they appear in.",
        |ctx, _: NoParams| async move {
            let p = ctx.paths.clone();
            fsx::blocking(move || {
                let areas = [
                    ("instances", p.instances().to_path_buf()),
                    ("store", p.store()),
                    ("assets", p.assets()),
                    ("libraries", p.libraries()),
                    ("versions", p.versions()),
                    ("java", p.java()),
                    ("cache", p.cache()),
                    ("backups", p.backups()),
                    ("servers", p.servers()),
                ];
                Ok(areas.into_iter().map(|(id, path)| Area { id: id.into(), bytes: fsx::dir_size(&path), path }).collect::<Vec<_>>())
            })
            .await
        },
    );
    r.add(
        "app.clearCache",
        Scope::System,
        "Delete cached downloads, images and catalogue answers. Nothing you installed is touched.",
        |ctx, _: NoParams| async move {
            if ctx.tasks.list().iter().any(|t| t.state == pumice_base::tasks::TaskState::Running) {
                return Err(Error::conflict("Wait until running tasks finish"));
            }
            let c = ctx.clone();
            fsx::blocking(move || {
                let mut bytes = 0;
                for dir in [c.paths.cache(), c.paths.tmp()] {
                    bytes += fsx::dir_size(&dir);
                    fsx::remove_all(&dir)?;
                }
                c.db.cache_clear()?;
                Ok(Cleared { bytes })
            })
            .await
        },
    );
    r.add(
        "app.diagnostics",
        Scope::System,
        "Text for a bug report: version, hardware, instances and recent launcher warnings. Names, addresses and tokens are removed.",
        |ctx, _: NoParams| async move {
            let c = ctx.clone();
            fsx::blocking(move || Ok(report(&c))).await
        },
    );
}

fn report(ctx: &Ctx) -> String {
    let (ram, cpu) = crate::builtin::hardware();
    let mut s = format!(
        "Pumice {} on {} {}\n{cpu}, {} threads, {ram} MB of memory\n",
        pumice_base::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(1, |n| n.get()),
    );
    let _ = writeln!(s, "\nInstances");
    for i in ctx.instances.list() {
        let loader = i.loader.as_ref().map_or("vanilla".to_string(), |l| format!("{:?} {}", l.kind, l.version).to_lowercase());
        let mods = std::fs::read_dir(ctx.paths.game_dir(&i.id).join("mods")).map_or(0, |d| d.count());
        let _ = writeln!(s, "- {} {loader}, {mods} mods, {:?}", i.mc_version, i.state);
    }
    let _ = writeln!(s, "\nRecent warnings");
    s.push_str(&tail(&ctx.paths.logs().join(LOG), 16 * 1024));
    pumice_insight::redact::redact(&s)
}

fn tail(path: &std::path::Path, max: u64) -> String {
    let read = || -> std::io::Result<String> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(max)))?;
        let mut buf = vec![];
        f.read_to_end(&mut buf)?;
        let text = String::from_utf8_lossy(&buf).into_owned();
        // A cut in the middle of a line leaves half a line at the start.
        Ok(if len > max { text.split_once('\n').map_or(String::new(), |(_, rest)| rest.to_string()) } else { text })
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_starts_at_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.log");
        std::fs::write(&f, "first line\nsecond line\nthird\n").unwrap();
        assert_eq!(tail(&f, 10), "third\n");
        assert_eq!(tail(&f, 1000), "first line\nsecond line\nthird\n");
        assert_eq!(tail(&dir.path().join("none"), 10), "");
    }

    #[tokio::test]
    async fn clearing_the_cache_keeps_installed_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = crate::Pumice::open(Paths::at(dir.path())).unwrap();
        for f in ["cache/icons/a", "tmp/b", "store/ab/cd", "instances/x/minecraft/mods/m.jar"] {
            let f = dir.path().join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "1234").unwrap();
        }
        assert_eq!(p.call("app.clearCache", Value::Null).await.unwrap()["bytes"], 8);
        assert!(!dir.path().join("cache").exists());
        assert!(dir.path().join("store/ab/cd").exists());
        assert!(dir.path().join("instances/x/minecraft/mods/m.jar").exists());
    }
}
