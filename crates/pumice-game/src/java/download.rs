//! Download a Java runtime: Mojang's own builds first, then Adoptium, then Azul.

use super::{JavaRuntime, MANAGED_FILE, Managed, Need, probe};
use crate::platform::Platform;
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::BTreeMap;
use std::time::Duration;

/// The number in this address never changes, whatever the content.
const MOJANG_ALL: &str = "https://piston-meta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
const TTL: Duration = Duration::from_secs(6 * 3600);

/// A download that is ready to start. Run `downloads`, then `finish`.
pub struct Plan {
    pub downloads: Vec<Download>,
    staging: PathBuf,
    target: PathBuf,
    kind: Kind,
    provider: &'static str,
    hash: String,
    need: Need,
}

enum Kind {
    /// Mojang: one download per file.
    Files {
        links: Vec<(String, String)>,
    },
    Archive(PathBuf),
}

pub async fn plan(ctx: &Ctx, need: Need) -> Result<Plan> {
    // The versions that ask for 16 run on 17, which still gets fixes and may be needed anyway.
    let need = if need.major == 16 { Need { major: 17, ..need } } else { need };
    let platform = Platform::current().with_arch(need.arch);
    // Mojang's Java 8 dates from 2015 on Windows; many mods need a later update.
    let order: [&str; 3] = if need.major == 8 { ["adoptium", "mojang", "azul"] } else { ["mojang", "adoptium", "azul"] };
    let mut last = None;
    for provider in order {
        let r = match provider {
            "mojang" => mojang(ctx, need, &platform).await,
            "adoptium" => adoptium(ctx, need, &platform).await,
            _ => azul(ctx, need, &platform).await,
        };
        match r {
            Ok(Some(p)) => return Ok(p),
            Ok(None) => {}
            Err(e) => {
                tracing::info!(provider, "no Java {} from here: {e}", need.major);
                last = Some(e);
            }
        }
    }
    Err(match last {
        Some(e) => e.context(format!("Finding Java {} to download", need.major)),
        None => Error::unsupported(format!("Nobody publishes Java {} for {}", need.major, platform.id()))
            .hint("Install it by hand and choose it in the instance's Java settings."),
    })
}

#[derive(Deserialize)]
struct MojangBuild {
    manifest: MojangManifestRef,
    version: MojangVersion,
}
#[derive(Deserialize)]
struct MojangManifestRef {
    sha1: String,
    url: String,
}
#[derive(Deserialize)]
struct MojangVersion {
    name: String,
}
#[derive(Deserialize)]
struct MojangFiles {
    files: BTreeMap<String, MojangFile>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum MojangFile {
    Directory,
    File {
        #[serde(default)]
        executable: bool,
        downloads: BTreeMap<String, crate::meta::model::FileRef>,
    },
    Link {
        target: String,
    },
}

type MojangAll = BTreeMap<String, BTreeMap<String, Vec<MojangBuild>>>;

async fn mojang(ctx: &Ctx, need: Need, platform: &Platform) -> Result<Option<Plan>> {
    let Some(key) = platform.mojang_java() else { return Ok(None) };
    let all: MojangAll = ctx.net.get_json_cached(MOJANG_ALL, TTL).await?;
    let Some((component, build)) = newest(&all, key, need.major) else { return Ok(None) };
    let text = ctx.net.get_text_cached(&build.manifest.url, Duration::from_secs(365 * 86_400)).await?;
    let files: MojangFiles = serde_json::from_str(&text).ctx("Reading Mojang's Java file list")?;

    let id = fsx::sanitize_filename(&format!("mojang-{component}-{}-{}", build.version.name, need.arch.as_str()));
    let (staging, target) = dirs(ctx, &id);
    let mut downloads = vec![];
    let mut links = vec![];
    for (name, f) in files.files {
        // The compressed variant is a quarter smaller, but covers half of the files and would
        // need another decoder. Plain files can be resumed and checked by the shared downloader.
        match f {
            MojangFile::File { executable, downloads: d } => {
                let raw = d.get("raw").ctx("Reading Mojang's Java file list")?;
                downloads.push(
                    Download::new(&raw.url, fsx::safe_join(&staging, &name)?)
                        .size(raw.size)
                        .hash(raw.sha1.clone().map(Hash::Sha1))
                        .executable(executable),
                );
            }
            MojangFile::Link { target } => links.push((name, target)),
            MojangFile::Directory => {}
        }
    }
    Ok(Some(Plan { downloads, staging, target, kind: Kind::Files { links }, provider: "mojang", hash: build.manifest.sha1.clone(), need }))
}

fn newest<'a>(all: &'a MojangAll, platform: &str, major: u32) -> Option<(&'a str, &'a MojangBuild)> {
    all.get(platform)?
        .iter()
        .filter(|(c, _)| c.starts_with("java-runtime-") && !c.ends_with("-snapshot") || c.as_str() == "jre-legacy")
        .flat_map(|(c, builds)| builds.iter().map(move |b| (c.as_str(), b)))
        .filter(|(_, b)| probe::major_of(&b.version.name) == Some(major))
        .max_by(|a, b| probe::compare_versions(&a.1.version.name, &b.1.version.name).then(a.0.cmp(b.0)))
}

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    release_name: String,
}
#[derive(Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}
#[derive(Deserialize)]
struct AdoptiumPackage {
    name: String,
    size: u64,
    checksum: String,
    link: String,
}

async fn adoptium(ctx: &Ctx, need: Need, platform: &Platform) -> Result<Option<Plan>> {
    let (os, arch) = platform.adoptium();
    for image in ["jre", "jdk"] {
        let url = format!(
            "https://api.adoptium.net/v3/assets/latest/{}/hotspot?os={os}&architecture={arch}&image_type={image}&vendor=eclipse",
            need.major
        );
        let assets: Vec<AdoptiumAsset> = match ctx.net.get_json_cached(&url, TTL).await {
            Ok(v) => v,
            Err(e) if e.code == ErrorCode::NotFound => continue,
            Err(e) => return Err(e),
        };
        if let Some(a) = assets.into_iter().next() {
            let p = a.binary.package;
            let id = format!("temurin-{}-{}", a.release_name, need.arch.as_str());
            return Ok(Some(archive(ctx, need, "adoptium", &id, &p.name, p.link, Some(p.size), p.checksum)));
        }
    }
    Ok(None)
}

#[derive(Deserialize)]
struct AzulPackage {
    package_uuid: String,
    java_version: Vec<u32>,
}
#[derive(Deserialize)]
struct AzulDetail {
    name: String,
    download_url: String,
    sha256_hash: String,
    #[serde(default)]
    size: Option<u64>,
}

async fn azul(ctx: &Ctx, need: Need, platform: &Platform) -> Result<Option<Plan>> {
    let (os, arch) = platform.azul();
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    for image in ["jre", "jdk"] {
        let url = format!(
            "https://api.azul.com/metadata/v1/zulu/packages/?java_version={}&os={os}&arch={arch}&archive_type={ext}\
             &java_package_type={image}&javafx_bundled=false&crac_supported=false&latest=true&release_status=ga\
             &availability_types=CA&page_size=10",
            need.major
        );
        let list: Vec<AzulPackage> = ctx.net.get_json_cached(&url, TTL).await?;
        // `latest` returns the previous update too.
        let Some(best) = list.into_iter().max_by(|a, b| a.java_version.cmp(&b.java_version)) else { continue };
        if !best.package_uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err(Error::corrupt("Azul sent an unexpected package id"));
        }
        let d: AzulDetail =
            ctx.net.get_json_cached(&format!("https://api.azul.com/metadata/v1/zulu/packages/{}", best.package_uuid), TTL).await?;
        let id = d.name.trim_end_matches(".tar.gz").trim_end_matches(".zip").to_string();
        return Ok(Some(archive(ctx, need, "azul", &id, &d.name, d.download_url, d.size, d.sha256_hash)));
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn archive(ctx: &Ctx, need: Need, provider: &'static str, id: &str, file: &str, url: String, size: Option<u64>, sha256: String) -> Plan {
    let (staging, target) = dirs(ctx, &fsx::sanitize_filename(id));
    let dest = ctx.paths.java().join(format!(".download-{}", fsx::sanitize_filename(file)));
    Plan {
        downloads: vec![Download::new(url, &dest).size(size).hash(Hash::Sha256(sha256.clone()))],
        staging,
        target,
        kind: Kind::Archive(dest),
        provider,
        hash: sha256,
        need,
    }
}

/// The staging name is stable, so an interrupted download continues where it stopped.
fn dirs(ctx: &Ctx, id: &str) -> (PathBuf, PathBuf) {
    (ctx.paths.java().join(format!(".staging-{id}")), ctx.paths.java().join(id))
}

impl Plan {
    /// Unpack, check that it is the Java we wanted, and only then make it visible.
    pub async fn finish(self, _ctx: &Ctx) -> Result<JavaRuntime> {
        fsx::blocking(move || {
            match &self.kind {
                Kind::Files { links } => {
                    for (name, target) in links {
                        link(&self.staging, name, target)?;
                    }
                }
                Kind::Archive(file) => {
                    fsx::remove_all(&self.staging)?;
                    std::fs::create_dir_all(&self.staging)?;
                    unpack(file, &self.staging)?;
                }
            }
            let exe = find_java(&self.staging, 5).ok_or_else(|| Error::corrupt("The Java download contains no java program"))?;
            let rt = probe::probe(&exe)?;
            if rt.major != self.need.major || rt.arch() != Some(self.need.arch) {
                return Err(Error::corrupt(format!(
                    "The Java download is version {} ({}) instead of {} ({})",
                    rt.version,
                    rt.arch,
                    self.need.major,
                    self.need.arch.as_str()
                )));
            }
            let java = fsx::rel_str(&self.staging, &exe).ctx("Finding java")?;
            let vendor = match self.provider {
                "mojang" => "Mojang".to_string(),
                _ => rt.vendor.clone(),
            };
            let record = Managed {
                java: java.clone(),
                version: rt.version.clone(),
                major: rt.major,
                arch: rt.arch.clone(),
                vendor: vendor.clone(),
                provider: self.provider.into(),
                hash: self.hash.clone(),
                installed_at: now_ms(),
            };
            fsx::write_json(&self.staging.join(MANAGED_FILE), &record)?;
            fsx::remove_all(&self.target)?;
            fsx::rename_retry(&self.staging, &self.target).ctx("Finishing the Java installation")?;
            if let Kind::Archive(file) = &self.kind {
                let _ = std::fs::remove_file(file);
            }
            Ok(JavaRuntime { path: self.target.join(java), vendor, managed: true, ..rt })
        })
        .await
    }
}

fn find_java(dir: &Path, depth: usize) -> Option<PathBuf> {
    if let Some(e) = probe::executable(dir) {
        return Some(e);
    }
    if depth == 0 {
        return None;
    }
    let mut subs: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    subs.iter().find_map(|d| find_java(d, depth - 1))
}

fn unpack(file: &Path, dest: &Path) -> Result<()> {
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        zipx::extract_all(&mut zipx::open(file)?, dest)?;
        return Ok(());
    }
    untar_gz(file, dest)
}

/// Unpack a `.tar.gz` without letting any entry leave `dest`.
pub fn untar_gz(file: &Path, dest: &Path) -> Result<()> {
    let f = std::io::BufReader::new(std::fs::File::open(file)?);
    let mut tar = tar::Archive::new(flate2::bufread::GzDecoder::new(f));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().trim_start_matches("./").to_string();
        if name.is_empty() {
            continue;
        }
        let out = fsx::safe_join(dest, name.trim_end_matches('/'))?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else if kind.is_file() {
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&out)?)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if entry.header().mode()? & 0o111 != 0 { 0o755 } else { 0o644 };
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode))?;
            }
        } else if kind.is_symlink()
            && let Some(target) = entry.link_name()?
        {
            link(dest, name.trim_end_matches('/'), &target.to_string_lossy())?;
        }
    }
    Ok(())
}

/// Create a relative link whose target stays inside `root`. On Windows, where links need special
/// rights, copy the file instead.
fn link(root: &Path, name: &str, target: &str) -> Result<()> {
    let at = fsx::safe_join(root, name)?;
    let mut rel: Vec<&str> = name.split('/').collect();
    rel.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                rel.pop().ok_or_else(|| Error::corrupt(format!("Unsafe link in the archive: {name}")))?;
            }
            p => rel.push(p),
        }
    }
    if target.starts_with('/') {
        return Err(Error::corrupt(format!("Unsafe link in the archive: {name}")));
    }
    let real = fsx::safe_join(root, &rel.join("/"))?;
    if let Some(p) = at.parent() {
        std::fs::create_dir_all(p)?;
    }
    if std::fs::symlink_metadata(&at).is_ok() {
        std::fs::remove_file(&at)?;
    }
    #[cfg(unix)]
    {
        let _ = real;
        std::os::unix::fs::symlink(target, &at)?;
    }
    #[cfg(not(unix))]
    if real.is_file() {
        std::fs::copy(&real, &at)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_component_by_version() {
        let build = |v: &str| json!([{"manifest": {"sha1": "a", "url": "u"}, "version": {"name": v}}]);
        let all: MojangAll = serde_json::from_value(json!({
            "windows-x64": {
                "java-runtime-alpha": build("16.0.1.9.1"), "java-runtime-beta": build("17.0.1.12.1"),
                "java-runtime-gamma": build("17.0.21.1-1"), "java-runtime-gamma-snapshot": build("17.0.22-1"),
                "java-runtime-zeta": build("29.0.1-1"), "jre-legacy": build("8u51-cacert462b08"), "minecraft-java-exe": build("14")
            },
            "linux-i386": {"java-runtime-gamma": [], "jre-legacy": build("8u202")}
        }))
        .unwrap();
        let get = |p, m| newest(&all, p, m).map(|(c, _)| c.to_string());
        assert_eq!(get("windows-x64", 8).as_deref(), Some("jre-legacy"));
        assert_eq!(get("windows-x64", 17).as_deref(), Some("java-runtime-gamma"));
        assert_eq!(get("windows-x64", 29).as_deref(), Some("java-runtime-zeta"), "future runtimes work without a new release");
        assert_eq!(get("windows-x64", 14), None);
        assert_eq!(get("linux-i386", 17), None);
        assert_eq!(get("mars", 8), None);
    }

    #[test]
    fn links_stay_inside() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("legal/java.base")).unwrap();
        std::fs::write(d.path().join("legal/java.base/LICENSE"), b"x").unwrap();
        link(d.path(), "legal/java.compiler/LICENSE", "../java.base/LICENSE").unwrap();
        assert_eq!(std::fs::read(d.path().join("legal/java.compiler/LICENSE")).unwrap(), b"x");
        assert!(link(d.path(), "a", "../../etc/passwd").is_err());
        assert!(link(d.path(), "a", "/etc/passwd").is_err());
    }

    #[test]
    fn tar_archives_unpack() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("j.tar.gz");
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(std::fs::File::create(&file).unwrap(), flate2::Compression::fast()));
        let mut h = tar::Header::new_gnu();
        h.set_size(2);
        h.set_mode(0o755);
        h.set_cksum();
        b.append_data(&mut h, "jre/bin/java", &b"hi"[..]).unwrap();
        b.into_inner().unwrap().finish().unwrap();
        let out = d.path().join("out");
        untar_gz(&file, &out).unwrap();
        assert_eq!(std::fs::read(out.join("jre/bin/java")).unwrap(), b"hi");
    }
}
