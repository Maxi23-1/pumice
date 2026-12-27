//! `versions.*`: what can be installed.

use crate::loaders::{self, LoaderList};
use crate::meta::{self, VersionKind};
use pumice_base::prelude::*;
use std::collections::HashSet;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionListParams {
    /// Only these kinds. Empty for all.
    #[serde(default)]
    pub kinds: Vec<VersionKind>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameVersion {
    pub id: String,
    pub kind: VersionKind,
    pub released_at: i64,
    /// Java version it needs, worked out from its release date.
    pub java: u32,
    /// The game's jar is already on this computer.
    pub installed: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct LatestVersions {
    pub release: String,
    /// The same as `release` when no snapshot is newer.
    pub snapshot: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoadersParams {
    pub mc_version: String,
}

/// Versions whose client jar is present. One directory listing plus one look per folder.
pub fn installed(ctx: &Ctx) -> HashSet<String> {
    let Ok(dir) = std::fs::read_dir(ctx.paths.versions()) else { return HashSet::new() };
    dir.flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| ctx.paths.versions().join(id).join(format!("{id}.jar")).is_file())
        .collect()
}

pub fn register(r: &mut Registry) {
    r.add(
        "versions.list",
        Scope::Basic,
        "List every Minecraft version, newest first. Works offline with the last known list.",
        |ctx, p: VersionListParams| async move {
            let m = meta::manifest(&ctx).await?;
            fsx::blocking(move || {
                let have = installed(&ctx);
                Ok(m.versions
                    .iter()
                    .map(|v| GameVersion {
                        id: v.id.clone(),
                        kind: v.version_kind(),
                        released_at: v.released_ms(),
                        java: v.java_major(),
                        installed: have.contains(&v.id),
                    })
                    .filter(|v| p.kinds.is_empty() || p.kinds.contains(&v.kind))
                    .collect::<Vec<_>>())
            })
            .await
        },
    );
    r.add("versions.latest", Scope::Basic, "The newest release and the newest snapshot.", |ctx, _: NoParams| async move {
        let m = meta::manifest(&ctx).await?;
        Ok(LatestVersions { release: m.latest.release.clone(), snapshot: m.latest.snapshot.clone() })
    });
    r.add(
        "versions.loaders",
        Scope::Basic,
        "List the mod loaders for a Minecraft version, with their versions and the recommended one.",
        |ctx, p: LoadersParams| async move {
            let mc =
                meta::manifest(&ctx).await.ok().and_then(|m| m.resolve(&p.mc_version).ok().map(|v| v.id.clone())).unwrap_or(p.mc_version);
            Ok::<Vec<LoaderList>, Error>(loaders::list_all(&ctx, &mc).await)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn list_filters_and_flags() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        meta::set_manifest(&ctx, meta::sample_manifest());
        fsx::write_atomic(&ctx.paths.versions().join("1.20.1/1.20.1.jar"), b"x").unwrap();
        let mut r = Registry::default();
        register(&mut r);
        let v = r.call(&ctx, "versions.list", json!({"kinds": ["release"]})).await.unwrap();
        let list = v.as_array().unwrap();
        assert!(list.iter().all(|x| x["kind"] == "release"));
        let one = list.iter().find(|x| x["id"] == "1.20.1").unwrap();
        assert_eq!((one["installed"].as_bool(), one["java"].as_u64()), (Some(true), Some(17)));
        assert_eq!(list[0]["id"], "26.4.1", "newest first");
        let fools = r.call(&ctx, "versions.list", json!({"kinds": ["april_fools"]})).await.unwrap();
        assert_eq!(fools.as_array().unwrap().len(), 9);
    }
}
