//! Forge and NeoForge: version lists and installer files.

use super::processors::InstallProfile;
use super::{LIST_TTL, LoaderVersion, compare};
use crate::meta::maven::Coord;
use crate::meta::model::VersionJson;
use pumice_base::instance::LoaderKind;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_base::zipx;
use std::collections::BTreeMap;

const NEO_API: &str = "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged";
const NEO_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged";
const FORGE_FILES: &str = "https://files.minecraftforge.net/net/minecraftforge/forge";
const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";

#[derive(Deserialize)]
struct NeoVersions {
    versions: Vec<String>,
}

pub async fn list_neoforge(ctx: &Ctx, mc: &str) -> Result<Vec<LoaderVersion>> {
    // The first NeoForge builds were still called "forge", with the game version in front.
    let artifact = if mc == "1.20.1" { "forge" } else { "neoforge" };
    let all: NeoVersions = ctx.net.get_json_cached(&format!("{NEO_API}/{artifact}"), LIST_TTL).await?;
    Ok(neo_for(&all.versions, mc))
}

fn neo_for(all: &[String], mc: &str) -> Vec<LoaderVersion> {
    let mut v: Vec<LoaderVersion> = all
        .iter()
        .filter_map(|v| {
            let (game, version) = neo_game(v)?;
            (game == mc).then(|| LoaderVersion { stable: !version.contains('-'), version })
        })
        .collect();
    v.sort_by(|a, b| compare(&b.version, &a.version));
    v
}

/// Minecraft version of a NeoForge version, and the version without a game prefix.
fn neo_game(v: &str) -> Option<(String, String)> {
    if let Some((mc, rest)) = v.split_once('-')
        && mc.starts_with("1.")
        && rest.starts_with(|c: char| c.is_ascii_digit())
    {
        return Some((mc.into(), rest.into()));
    }
    let main = v.split(['-', '+']).next()?;
    let parts: Vec<&str> = main.split('.').collect();
    let number = |s: &str| s.parse::<u32>().ok();
    let game = match parts.as_slice() {
        // 0.25w14craftmine.5-beta
        ["0", name, _] if number(name).is_none() => name.to_string(),
        [a, b, c, _] if number(a)? >= 26 => {
            let base = if *c == "0" { format!("{a}.{b}") } else { format!("{a}.{b}.{c}") };
            match v.split_once('+') {
                Some((_, pre)) => format!("{base}-{pre}"),
                None => base,
            }
        }
        [a, b, _] if (20..26).contains(&number(a)?) => {
            number(b)?;
            if *b == "0" { format!("1.{a}") } else { format!("1.{a}.{b}") }
        }
        _ => return None,
    };
    Some((game, v.into()))
}

#[derive(Deserialize)]
struct Promotions {
    promos: BTreeMap<String, String>,
}

type ForgeIndex = BTreeMap<String, Vec<String>>;

async fn forge_index(ctx: &Ctx) -> Result<ForgeIndex> {
    ctx.net.get_json_cached(&format!("{FORGE_FILES}/maven-metadata.json"), LIST_TTL).await
}

/// Forge writes `1.7.10-pre4` with an underscore.
fn forge_game(mc: &str) -> String {
    mc.replace("-pre", "_pre")
}

/// `1.7.10-10.13.4.1614-1.7.10` becomes `10.13.4.1614`.
fn forge_short<'a>(full: &'a str, game: &str) -> &'a str {
    let s = full.strip_prefix(game).and_then(|s| s.strip_prefix('-')).unwrap_or(full);
    s.split('-').next().unwrap_or(s)
}

pub async fn list_forge(ctx: &Ctx, mc: &str) -> Result<(Vec<LoaderVersion>, Option<String>)> {
    let (index, promos) = futures_util::try_join!(forge_index(ctx), async {
        ctx.net.get_json_cached::<Promotions>(&format!("{FORGE_FILES}/promotions_slim.json"), LIST_TTL).await
    })?;
    Ok(forge_for(&index, &promos.promos, mc))
}

fn forge_for(index: &ForgeIndex, promos: &BTreeMap<String, String>, mc: &str) -> (Vec<LoaderVersion>, Option<String>) {
    let game = forge_game(mc);
    let Some(builds) = index.get(&game).filter(|_| has_installer(mc)) else { return (vec![], None) };
    let recommended = promos.get(&format!("{mc}-recommended"));
    let versions: Vec<LoaderVersion> = builds
        .iter()
        .rev()
        .map(|f| {
            let version = forge_short(f, &game).to_string();
            // Forge marks one build; the ones after it were not approved yet.
            LoaderVersion { stable: recommended == Some(&version), version }
        })
        .collect();
    let exists = |v: &&String| versions.iter().any(|x| &x.version == *v);
    let pick = recommended
        .filter(exists)
        .or(promos.get(&format!("{mc}-latest")).filter(exists))
        .cloned()
        .or_else(|| versions.first().map(|v| v.version.clone()));
    (versions, pick)
}

/// Before 1.5.2 Forge was a zip to paste into the game's jar.
fn has_installer(mc: &str) -> bool {
    !mc.starts_with("1.") || crate::platform::compare_dotted(mc, "1.5.2").is_ge()
}

/// Everything an installer contains, ready for the download and processor phases.
pub struct Prepared {
    pub json: VersionJson,
    /// `None` for the legacy format, which has no steps to run.
    pub profile: Option<InstallProfile>,
    pub installer: PathBuf,
    /// Forge 1.5.2 replaces classes inside signed packages: the signatures of the game's jar have
    /// to go.
    pub strip_signatures: bool,
}

pub async fn installer_url(ctx: &Ctx, kind: LoaderKind, mc: &str, version: &str) -> Result<String> {
    Ok(match kind {
        LoaderKind::Neoforge if mc == "1.20.1" => {
            let full = format!("1.20.1-{version}");
            format!("{NEO_MAVEN}/forge/{full}/forge-{full}-installer.jar")
        }
        LoaderKind::Neoforge => format!("{NEO_MAVEN}/neoforge/{version}/neoforge-{version}-installer.jar"),
        _ => {
            let game = forge_game(mc);
            let index = forge_index(ctx).await?;
            // Some builds carry a branch suffix that only this list knows.
            let full = index
                .get(&game)
                .and_then(|b| b.iter().find(|f| forge_short(f, &game) == version))
                .cloned()
                .unwrap_or_else(|| format!("{game}-{version}"));
            format!("{FORGE_MAVEN}/{full}/forge-{full}-installer.jar")
        }
    })
}

/// Download an installer and check it against the checksum its Maven publishes. Installers
/// contain programs that will run, so nothing without a matching checksum is accepted.
pub async fn installer(ctx: &Ctx, kind: LoaderKind, mc: &str, version: &str, task: &TaskCtx) -> Result<PathBuf> {
    let url = installer_url(ctx, kind, mc, version).await?;
    let name = url.rsplit('/').next().unwrap_or("installer.jar");
    let file = ctx.paths.cache().join("installers").join(fsx::sanitize_filename(name));
    let known = file.with_extension("jar.sha1");
    let sha1 = match std::fs::read_to_string(&known) {
        Ok(s) => s,
        Err(_) => {
            let s = ctx.net.get_text(&format!("{url}.sha1")).await?.trim().to_ascii_lowercase();
            if !pumice_base::store::is_sha1(&s) {
                return Err(Error::corrupt("The server sent an invalid checksum for the installer"));
            }
            fsx::write_atomic(&known, s.as_bytes())?;
            s
        }
    };
    let d = Download::new(&url, &file).sha1(sha1.trim());
    let probe = d.clone();
    if !fsx::blocking(move || Ok(probe.is_intact())).await? {
        ctx.net.fetch(&d, task).await?;
    }
    Ok(file)
}

#[derive(Deserialize)]
struct Legacy {
    install: LegacyInstall,
    #[serde(rename = "versionInfo")]
    version_info: VersionJson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyInstall {
    path: String,
    file_path: String,
    #[serde(default)]
    strip_meta: bool,
}

/// Read an installer and unpack the libraries it carries.
pub async fn prepare(ctx: &Ctx, installer: PathBuf) -> Result<Prepared> {
    let libraries = ctx.paths.libraries();
    fsx::blocking(move || {
        let mut zip = zipx::open(&installer)?;
        let raw: Value = zipx::read_json(&mut zip, "install_profile.json")?.ctx("This is not a Forge installer")?;
        if raw.get("versionInfo").is_some() {
            let l: Legacy = serde_json::from_value(raw)?;
            let bytes = zipx::read_entry(&mut zip, &l.install.file_path)?.ctx("The installer is incomplete")?;
            let out = fsx::safe_join(&libraries, &Coord::parse(&l.install.path)?.path())?;
            fsx::write_atomic(&out, &bytes)?;
            return Ok(Prepared {
                json: clean_legacy(l.version_info, &l.install.path),
                profile: None,
                installer,
                strip_signatures: l.install.strip_meta,
            });
        }
        let profile: InstallProfile = serde_json::from_value(raw)?;
        let json: VersionJson =
            zipx::read_json(&mut zip, profile.json.trim_start_matches('/'))?.ctx("The installer has no version file")?;
        for lib in json.libraries.iter().chain(&profile.libraries) {
            let Some(a) = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()).filter(|a| a.url.is_empty()) else { continue };
            let path = match &a.path {
                Some(p) => p.clone(),
                None => Coord::parse(&lib.name)?.path(),
            };
            let out = fsx::safe_join(&libraries, &path)?;
            let want = a.sha1.as_deref().unwrap_or("");
            if out.is_file() && sha1_file(&out).is_ok_and(|(h, _)| h.eq_ignore_ascii_case(want)) {
                continue;
            }
            // Not inside: one of the steps creates it later.
            if let Some(bytes) = zipx::read_entry(&mut zip, &format!("maven/{path}"))? {
                fsx::write_atomic(&out, &bytes)?;
                if !want.is_empty() && !sha1_file(&out)?.0.eq_ignore_ascii_case(want) {
                    let _ = std::fs::remove_file(&out);
                    return Err(Error::corrupt("The installer is damaged").hint("Try again."));
                }
            }
        }
        Ok(Prepared { json, profile: Some(profile), installer, strip_signatures: false })
    })
    .await
}

/// Remove what only matters to servers, and the native libraries that Mojang's own file lists in
/// a newer build with checksums.
fn clean_legacy(mut json: VersionJson, own: &str) -> VersionJson {
    const VANILLA_KNOWS_BETTER: [&str; 3] = ["org.lwjgl.lwjgl:", "net.java.jinput:", "net.java.jutils:"];
    json.libraries.retain(|l| l.clientreq != Some(false) && !VANILLA_KNOWS_BETTER.iter().any(|g| l.name.starts_with(g)));
    if let Some(l) = json.libraries.iter_mut().find(|l| l.name == own) {
        // It came out of the installer: an artifact with an empty address is never downloaded.
        l.url = None;
        l.downloads = Some(crate::meta::model::LibraryDownloads {
            artifact: Some(crate::meta::model::FileRef::default()),
            classifiers: BTreeMap::new(),
        });
    }
    json
}

/// Copy a jar without its signature files.
pub fn strip_signatures(from: &Path, to: &Path) -> Result<()> {
    let mut src = zipx::open(from)?;
    let tmp = to.with_extension("jar.tmp");
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut out = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&tmp)?));
    for i in 0..src.len() {
        let e = src.by_index_raw(i)?;
        let name = e.name()?.to_ascii_uppercase();
        if !name.starts_with("META-INF/") {
            out.raw_copy_file(e)?;
        }
    }
    std::io::Write::flush(&mut out.finish()?)?;
    fsx::rename_retry(&tmp, to)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_names() {
        let game = |v| neo_game(v).map(|(g, _)| g);
        for (v, mc) in [
            ("20.2.93", "1.20.2"),
            ("21.1.269", "1.21.1"),
            ("21.11.48", "1.21.11"),
            ("21.0.167", "1.21"),
            ("26.4.1.7-beta", "26.4.1"),
            ("26.4.0.34-beta", "26.4"),
            ("26.1.0.0-alpha.13+snapshot-10", "26.1-snapshot-10"),
            ("26.1.0.0-alpha.15+pre-3", "26.1-pre-3"),
            ("0.25w14craftmine.5-beta", "25w14craftmine"),
            ("1.20.1-47.1.106", "1.20.1"),
        ] {
            assert_eq!(game(v).as_deref(), Some(mc), "{v}");
        }
        assert_eq!(game("47.1.82"), None);
        let all: Vec<String> = ["26.4.1.6-beta", "26.4.1.7-beta", "26.3.0.119", "21.1.9", "21.1.10", "21.11.1"].map(String::from).into();
        let v = neo_for(&all, "1.21.1");
        assert_eq!(v.iter().map(|v| v.version.as_str()).collect::<Vec<_>>(), ["21.1.10", "21.1.9"], "21.11 is another game version");
        assert!(v[0].stable && !neo_for(&all, "26.4.1")[0].stable);
    }

    #[test]
    fn forge_names() {
        assert_eq!(forge_short("1.7.10-10.13.4.1614-1.7.10", "1.7.10"), "10.13.4.1614");
        assert_eq!(forge_short("26.4.1-68.0.2", "26.4.1"), "68.0.2");
        assert_eq!(forge_game("1.7.10-pre4"), "1.7.10_pre4");
        let index: ForgeIndex = serde_json::from_value(json!({
            "1.20.1": ["1.20.1-47.4.10", "1.20.1-47.4.31", "1.20.1-47.4.32"], "26.4.1": ["26.4.1-68.0.1", "26.4.1-68.0.2"], "1.4.7": ["1.4.7-6.6.2.534"]
        }))
        .unwrap();
        let promos: BTreeMap<String, String> =
            serde_json::from_value(json!({"1.20.1-recommended": "47.4.10", "1.20.1-latest": "47.4.32", "26.4.1-latest": "68.0.2"}))
                .unwrap();
        let (v, pick) = forge_for(&index, &promos, "1.20.1");
        assert_eq!((v[0].version.as_str(), v[0].stable, pick.as_deref()), ("47.4.32", false, Some("47.4.10")));
        assert_eq!(forge_for(&index, &promos, "26.4.1").1.as_deref(), Some("68.0.2"));
        assert!(forge_for(&index, &promos, "1.4.7").0.is_empty(), "jar mods are not supported");
    }

    #[test]
    fn legacy_libraries_are_cleaned() {
        let json: VersionJson = serde_json::from_value(json!({
            "id": "f", "libraries": [
                {"name": "net.minecraftforge:forge:1", "url": "https://maven.minecraftforge.net/"},
                {"name": "org.jline:jline:3.5.1", "clientreq": false},
                {"name": "org.lwjgl.lwjgl:lwjgl:2.9.0"},
                {"name": "com.google.guava:guava:17.0"}
            ]
        }))
        .unwrap();
        let j = clean_legacy(json, "net.minecraftforge:forge:1");
        assert_eq!(j.libraries.len(), 2);
        assert_eq!(j.libraries[0].downloads.as_ref().unwrap().artifact.as_ref().unwrap().url, "");
        assert!(j.libraries[1].downloads.is_none());
    }

    #[test]
    fn signatures_are_removed() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.jar"), d.path().join("b.jar"));
        let mut w = zipx::Writer::create(&a).unwrap();
        for n in ["META-INF/MANIFEST.MF", "META-INF/MOJANG_C.SF", "net/x.class"] {
            w.add_bytes(n, b"x").unwrap();
        }
        w.finish().unwrap();
        strip_signatures(&a, &b).unwrap();
        let mut z = zipx::open(&b).unwrap();
        assert!(zipx::read_entry(&mut z, "META-INF/MOJANG_C.SF").unwrap().is_none());
        assert!(zipx::read_entry(&mut z, "net/x.class").unwrap().is_some());
    }
}
