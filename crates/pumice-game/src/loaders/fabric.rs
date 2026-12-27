//! Fabric and Quilt share their metadata format and their server layout.

use super::{LIST_TTL, LoaderVersion, compare};
use crate::meta::maven::Coord;
use crate::meta::model::VersionJson;
use pumice_base::instance::LoaderKind;
use pumice_base::prelude::*;
use std::io::Write;
use std::time::Duration;

#[derive(Deserialize)]
struct GameEntry {
    version: String,
}

#[derive(Deserialize)]
struct LoaderEntry {
    version: String,
    /// Fabric only.
    stable: Option<bool>,
}

pub(crate) fn base(kind: LoaderKind) -> &'static str {
    if kind == LoaderKind::Quilt { "https://meta.quiltmc.org/v3" } else { "https://meta.fabricmc.net/v2" }
}

pub async fn list(ctx: &Ctx, kind: LoaderKind, mc: &str) -> Result<Vec<LoaderVersion>> {
    // Two small global lists instead of one large list per game version.
    let (games, loaders) = futures_util::try_join!(
        async { ctx.net.get_json_cached::<Vec<GameEntry>>(&format!("{}/versions/game", base(kind)), LIST_TTL).await },
        async { ctx.net.get_json_cached::<Vec<LoaderEntry>>(&format!("{}/versions/loader", base(kind)), LIST_TTL).await },
    )?;
    if !games.iter().any(|g| g.version == mc) {
        return Ok(vec![]);
    }
    Ok(sorted(kind, loaders))
}

fn sorted(kind: LoaderKind, loaders: Vec<LoaderEntry>) -> Vec<LoaderVersion> {
    let mut v: Vec<LoaderVersion> = loaders
        .into_iter()
        .map(|l| LoaderVersion {
            // Fabric marks only the newest build; every finished version is stable in practice.
            stable: if kind == LoaderKind::Fabric { l.stable == Some(true) || !l.version.contains('-') } else { !l.version.contains('-') },
            version: l.version,
        })
        .collect();
    v.sort_by(|a, b| compare(&b.version, &a.version));
    v
}

/// The loader's version file. Quilt lists builds that have no file: then the next older stable
/// one is used, and the version really installed is returned.
pub async fn profile(ctx: &Ctx, kind: LoaderKind, mc: &str, version: &str, server: bool) -> Result<(String, VersionJson)> {
    let side = if server { "server" } else { "profile" };
    let mut tries = vec![version.to_string()];
    if kind == LoaderKind::Quilt
        && let Ok(all) = list(ctx, kind, mc).await
    {
        tries.extend(all.into_iter().filter(|v| v.stable && compare(&v.version, version).is_lt()).map(|v| v.version).take(4));
    }
    let mut first_error = None;
    for v in tries {
        let url = format!("{}/versions/loader/{}/{}/{side}/json", base(kind), encode(mc), encode(&v));
        // A published profile never changes, so keep it for a long time.
        match ctx.net.get_json_cached::<VersionJson>(&url, Duration::from_secs(30 * 86_400)).await {
            Ok(json) => {
                if v != version {
                    tracing::warn!("{} {version} has no profile for {mc}, using {v}", kind.as_str());
                    ctx.events.emit(Event::Notice {
                        level: pumice_base::events::LogLevel::Warn,
                        title: text!("loader.fallback.title", "Using {name} {used}", name = super::display_name(kind), used = v),
                        body: Some(text!(
                            "loader.fallback.body",
                            "Version {wanted} is listed, but its files for Minecraft {mc} are missing on the server.",
                            wanted = version,
                            mc = mc
                        )),
                        action: None,
                    });
                }
                return Ok((v, json));
            }
            Err(e) if matches!(e.code, ErrorCode::NotFound | ErrorCode::External) => {
                first_error.get_or_insert(e);
            }
            Err(e) => return Err(e.context(format!("Reading {} {v}", super::display_name(kind)))),
        }
    }
    Err(Error::unsupported(format!("{} {version} cannot be installed on Minecraft {mc}", super::display_name(kind)))
        .hint("Pick another loader version.")
        .details(json!({ "cause": first_error.map(|e| e.message) })))
}

fn encode(s: &str) -> String {
    // Ids such as "1.14 Pre-Release 3" contain spaces.
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

/// A small jar that only names its class path. This is what the official installers create, and
/// unlike a `-cp` argument it works on every system the server folder is copied to.
pub fn write_server_jar(dir: &Path, kind: LoaderKind, profile: &VersionJson) -> Result<String> {
    let (jar, main, properties) = if kind == LoaderKind::Quilt {
        ("quilt-server-launch.jar", "org.quiltmc.loader.impl.launch.server.QuiltServerLauncher", "quilt-server-launcher.properties")
    } else {
        ("fabric-server-launch.jar", "net.fabricmc.loader.impl.launch.server.FabricServerLauncher", "fabric-server-launcher.properties")
    };
    let mut paths = vec![];
    for l in &profile.libraries {
        // `+` and `%` have a meaning in the URLs of a manifest class path.
        paths.push(format!("libraries/{}", Coord::parse(&l.name)?.path()).replace('%', "%25").replace(' ', "%20"));
    }
    let manifest = format!(
        "Manifest-Version: 1.0\r\n{}{}\r\n",
        fold(&format!("Main-Class: {main}")),
        fold(&format!("Class-Path: {}", paths.join(" ")))
    );
    let file = dir.join(jar);
    let tmp = dir.join(format!("{jar}.tmp"));
    // Not `zipx::Writer`: it reserves room for sizes above 4 GB, and `java -jar` crashes on that.
    let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp)?);
    let mut add = |name: &str, text: &str| -> Result<()> {
        z.start_file(name, zip::write::SimpleFileOptions::default()).ctx("Writing the server launcher")?;
        Ok(z.write_all(text.as_bytes())?)
    };
    add("META-INF/MANIFEST.MF", &manifest)?;
    if let Some(main) = &profile.main_class {
        add(
            if kind == LoaderKind::Quilt { "quilt-server-launch.properties" } else { "fabric-server-launch.properties" },
            &format!("launch.mainClass={main}\n"),
        )?;
    }
    z.finish().ctx("Writing the server launcher")?;
    fsx::rename_retry(&tmp, &file)?;
    fsx::write_atomic(&dir.join(properties), b"serverJar=server.jar\n")?;
    Ok(jar.into())
}

/// Manifest lines hold at most 72 bytes; longer ones continue after a leading space.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut width = 0;
    for c in line.chars() {
        if width + c.len_utf8() > 70 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quilt_list_is_sorted_and_flagged() {
        let l = |v: &str| LoaderEntry { version: v.into(), stable: None };
        let v = sorted(LoaderKind::Quilt, vec![l("0.20.0-beta.9"), l("0.30.2"), l("0.31.0-beta.9"), l("0.30.0")]);
        assert_eq!(v.iter().map(|v| v.version.as_str()).collect::<Vec<_>>(), ["0.31.0-beta.9", "0.30.2", "0.30.0", "0.20.0-beta.9"]);
        assert_eq!(v.iter().find(|v| v.stable).unwrap().version, "0.30.2");
    }

    #[test]
    fn server_jar_manifest_unfolds_to_the_class_path() {
        let d = tempfile::tempdir().unwrap();
        let p: VersionJson = serde_json::from_value(json!({
            "id": "x", "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotServer",
            "libraries": [{"name": "net.fabricmc:sponge-mixin:0.17.5+mixin.0.8.7"}, {"name": "net.fabricmc:fabric-loader:0.20.1"}]
        }))
        .unwrap();
        let jar = write_server_jar(d.path(), LoaderKind::Fabric, &p).unwrap();
        let file = d.path().join(jar);
        assert!(!std::fs::read(&file).unwrap().windows(4).any(|w| w == [1, 0, 16, 0]), "java -jar crashes on a ZIP64 field");
        let mut z = pumice_base::zipx::open(&file).unwrap();
        let m = String::from_utf8(pumice_base::zipx::read_entry(&mut z, "META-INF/MANIFEST.MF").unwrap().unwrap()).unwrap();
        assert!(m.lines().all(|l| l.len() <= 72));
        let all = super::super::processors::manifest_attribute(&m, "Class-Path").unwrap();
        assert_eq!(
            all,
            "libraries/net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar \
             libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"
        );
    }
}
