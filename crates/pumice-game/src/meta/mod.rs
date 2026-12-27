//! Mojang's version manifest and version files.

pub mod libraries;
pub mod maven;
pub mod merge;
pub mod model;
pub mod rules;

use model::VersionJson;
use parking_lot::Mutex;
use pumice_base::net::Download;
use pumice_base::prelude::*;
use std::time::{Duration, Instant};

pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MANIFEST_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VersionKind {
    Release,
    Snapshot,
    Beta,
    Alpha,
    AprilFools,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestVersion {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub sha1: String,
    pub release_time: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Latest {
    pub release: String,
    pub snapshot: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub latest: Latest,
    /// Newest first, as Mojang sends it.
    pub versions: Vec<ManifestVersion>,
}

impl ManifestVersion {
    pub fn released_ms(&self) -> i64 {
        parse_time(&self.release_time).unwrap_or(0)
    }

    pub fn version_kind(&self) -> VersionKind {
        match self.kind.as_str() {
            "release" => VersionKind::Release,
            "old_beta" => VersionKind::Beta,
            "old_alpha" => VersionKind::Alpha,
            _ if self.is_april_fools() => VersionKind::AprilFools,
            _ => VersionKind::Snapshot,
        }
    }

    /// Joke versions carry no marker. The date finds all but one, and the type keeps real
    /// releases of that day (26.1.1) out.
    fn is_april_fools(&self) -> bool {
        self.id == "1.RV-Pre1" || self.release_time.get(5..10) == Some("04-01")
    }

    pub fn java_major(&self) -> u32 {
        java_by_date(self.released_ms())
    }
}

impl Manifest {
    pub fn find(&self, id: &str) -> Option<&ManifestVersion> {
        self.versions.iter().find(|v| v.id == id)
    }

    /// Accept `latest`, `latest-release`, `latest-snapshot` and exact ids.
    pub fn resolve(&self, id: &str) -> Result<&ManifestVersion> {
        let id = match id {
            "latest" | "latest-release" | "release" => self.latest.release.as_str(),
            "latest-snapshot" | "snapshot" => self.latest.snapshot.as_str(),
            other => other,
        };
        self.find(id).ok_or_else(|| {
            Error::not_found(format!("Minecraft {id} does not exist"))
                .hint("Check the version number. New versions can take a few minutes to appear.")
        })
    }
}

/// Java needed by a version, from the day it came out. Only for lists and for files that lack the
/// field: the version file itself is always right.
pub fn java_by_date(released_ms: i64) -> u32 {
    const STEPS: [(&str, u32); 4] = [
        ("2025-12-16T12:42:29+00:00", 25), // 26.1-snapshot-1
        ("2024-04-03T11:49:39+00:00", 21), // 24w14a
        ("2021-11-16T17:04:48+00:00", 17), // 1.18-pre2
        ("2021-05-12T11:19:15+00:00", 16), // 21w19a
    ];
    STEPS.iter().find(|(t, _)| parse_time(t).is_some_and(|t| released_ms >= t)).map_or(8, |(_, j)| *j)
}

pub fn parse_time(s: &str) -> Option<i64> {
    pumice_base::chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp_millis())
}

#[derive(Default)]
struct MetaCache {
    manifest: Mutex<Option<(Instant, Arc<Manifest>)>>,
}

/// The manifest, from memory, from the disk cache or from Mojang, in that order. Offline, the
/// last copy is used whatever its age.
pub async fn manifest(ctx: &Ctx) -> Result<Arc<Manifest>> {
    let cache = ctx.ext::<MetaCache>();
    if let Some((at, m)) = cache.manifest.lock().as_ref()
        && at.elapsed() < MANIFEST_TTL
    {
        return Ok(m.clone());
    }
    let text = ctx.net.get_text_cached(MANIFEST_URL, MANIFEST_TTL).await.ctx("Reading the list of Minecraft versions")?;
    let m: Arc<Manifest> = Arc::new(serde_json::from_str(&text).ctx("Reading the list of Minecraft versions")?);
    *cache.manifest.lock() = Some((Instant::now(), m.clone()));
    Ok(m)
}

/// Folder of a version inside the shared `versions` folder. Ids come from Mojang and from loaders,
/// and can contain spaces, but never a path.
pub fn version_dir(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    fsx::safe_join(&ctx.paths.versions(), id)
        .ok()
        .filter(|p| p.parent() == Some(&ctx.paths.versions()))
        .ok_or_else(|| Error::invalid(format!("\"{id}\" is not a valid version")))
}

pub fn version_file(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    Ok(version_dir(ctx, id)?.join(format!("{id}.json")))
}

/// The vanilla version file, downloaded when missing or when Mojang issued a new one.
pub async fn version_json(ctx: &Ctx, id: &str) -> Result<VersionJson> {
    let file = version_file(ctx, id)?;
    let entry = match manifest(ctx).await {
        Ok(m) => m.resolve(id)?.clone(),
        // Never seen the manifest and no network, but the version may be installed.
        Err(e) if file.exists() => {
            tracing::info!("using the installed file of {id}: {e}");
            return read_version_file(&file).await;
        }
        Err(e) => return Err(e),
    };
    let d = Download::new(&entry.url, &file).sha1(&entry.sha1);
    let probe = d.clone();
    if !fsx::blocking(move || Ok(probe.is_intact())).await?
        && let Err(e) = ctx.net.fetch(&d, &TaskCtx::silent()).await
        && !(file.exists() && e.code == ErrorCode::Network)
    {
        return Err(e.context(format!("Reading Minecraft {id}")));
    }
    read_version_file(&file).await
}

pub async fn read_version_file(file: &Path) -> Result<VersionJson> {
    let file = file.to_path_buf();
    fsx::blocking(move || fsx::read_json(&file)).await
}

/// Major Java version that a Minecraft version needs.
pub async fn required_java(ctx: &Ctx, mc_version: &str) -> Result<u32> {
    let file = version_file(ctx, mc_version)?;
    let v = if file.exists() { read_version_file(&file).await? } else { version_json(ctx, mc_version).await? };
    Ok(java_of(&v))
}

/// 1.6.x has no Java field at all, so fall back to the date.
pub fn java_of(v: &VersionJson) -> u32 {
    v.java_version
        .as_ref()
        .map(|j| j.major_version)
        .unwrap_or_else(|| java_by_date(v.release_time.as_deref().and_then(parse_time).unwrap_or(0)))
}

#[cfg(test)]
pub(crate) fn set_manifest(ctx: &Ctx, m: Manifest) {
    *ctx.ext::<MetaCache>().manifest.lock() = Some((Instant::now(), Arc::new(m)));
}

#[cfg(test)]
pub(crate) fn sample_manifest() -> Manifest {
    serde_json::from_str(include_str!("../../tests/fixtures/manifest.json")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn april_fools_rule() {
        let m = sample_manifest();
        let fools: Vec<&str> = m.versions.iter().filter(|v| v.version_kind() == VersionKind::AprilFools).map(|v| v.id.as_str()).collect();
        assert_eq!(
            fools,
            [
                "26w14a",
                "25w14craftmine",
                "24w14potato",
                "23w13a_or_b",
                "22w13oneblockatatime",
                "20w14infinite",
                "3D Shareware v1.34",
                "1.RV-Pre1",
                "15w14a"
            ]
        );
        let kind = |id: &str| m.find(id).unwrap().version_kind();
        assert_eq!(kind("26.1.1"), VersionKind::Release, "a real release came out on April 1st");
        assert_eq!(kind("25w46a"), VersionKind::Snapshot);
        assert_eq!(kind("b1.7.3"), VersionKind::Beta);
        assert_eq!(kind("a1.2.6"), VersionKind::Alpha);
    }

    #[test]
    fn java_table_and_latest() {
        let m = sample_manifest();
        for (id, java) in [
            ("26.4.1", 25),
            ("26.1-snapshot-1", 25),
            ("1.21.11", 21),
            ("24w14a", 21),
            ("24w14potato", 17),
            ("1.20.1", 17),
            ("1.18-pre2", 17),
            ("1.18-pre1", 16),
            ("1.17.1", 16),
            ("21w19a", 16),
            ("21w18a", 8),
            ("1.12.2", 8),
            ("rd-132211", 8),
        ] {
            assert_eq!(m.find(id).unwrap().java_major(), java, "{id}");
        }
        assert_eq!(m.resolve("latest").unwrap().id, "26.4.1");
        assert!(m.resolve("1.22").is_err());
        let v: VersionJson = serde_json::from_str(r#"{"id":"1.6.4","releaseTime":"2013-09-19T15:52:37+00:00"}"#).unwrap();
        assert_eq!(java_of(&v), 8);
    }

    #[test]
    fn version_folders_cannot_escape() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(dir.path());
        assert!(version_dir(&ctx, "1.14 Pre-Release 3").is_ok());
        for bad in ["../x", "a/b", "", "C:x"] {
            assert!(version_dir(&ctx, bad).is_err(), "{bad}");
        }
    }
}
