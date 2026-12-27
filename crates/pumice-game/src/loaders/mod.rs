//! Mod loaders: which versions exist, and how each one is put on top of the game.

pub mod fabric;
pub mod forge;
pub mod optifine;
pub mod processors;

use pumice_base::instance::LoaderKind;
use pumice_base::prelude::*;
use std::cmp::Ordering;
use std::time::Duration;

/// Loader lists change a few times a day at most.
pub(crate) const LIST_TTL: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersion {
    pub version: String,
    /// Not a beta, or marked as recommended by its authors.
    pub stable: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoaderList {
    pub kind: LoaderKind,
    /// Newest first. Empty when the loader does not support this Minecraft version.
    pub versions: Vec<LoaderVersion>,
    /// The version to pick unless the user has a reason not to.
    pub recommended: Option<String>,
    pub note: Option<Text>,
    /// Set when the list could not be read, for example offline.
    pub error: Option<Error>,
}

/// Compare loader versions: numbers first, then a finished version beats a beta of the same number.
pub fn compare(a: &str, b: &str) -> Ordering {
    fn split(s: &str) -> (Vec<u64>, Option<Vec<u64>>) {
        let nums = |s: &str| s.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect::<Vec<u64>>();
        let s = s.split('+').next().unwrap_or(s);
        match s.split_once('-') {
            Some((main, pre)) => (nums(main), Some(nums(pre))),
            None => (nums(s), None),
        }
    }
    let ((am, ap), (bm, bp)) = (split(a), split(b));
    am.cmp(&bm).then_with(|| match (ap, bp) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x.cmp(&y),
    })
}

/// Versions of a loader for one Minecraft version, newest first, and the recommended one.
pub async fn list(ctx: &Ctx, kind: LoaderKind, mc: &str) -> Result<(Vec<LoaderVersion>, Option<String>)> {
    let versions = match kind {
        LoaderKind::Fabric | LoaderKind::Quilt => fabric::list(ctx, kind, mc).await?,
        LoaderKind::Neoforge => forge::list_neoforge(ctx, mc).await?,
        LoaderKind::Forge => return forge::list_forge(ctx, mc).await,
        LoaderKind::Optifine => vec![],
    };
    let recommended = versions.iter().find(|v| v.stable).or(versions.first()).map(|v| v.version.clone());
    Ok((versions, recommended))
}

/// Everything known about loaders for one Minecraft version. One dead server does not hide the rest.
pub async fn list_all(ctx: &Ctx, mc: &str) -> Vec<LoaderList> {
    let kinds = [LoaderKind::Fabric, LoaderKind::Neoforge, LoaderKind::Forge, LoaderKind::Quilt];
    let mut out: Vec<LoaderList> = futures_util::future::join_all(kinds.map(|kind| async move {
        match list(ctx, kind, mc).await {
            Ok((versions, recommended)) => {
                let note = note(kind, mc, &versions);
                LoaderList { kind, versions, recommended, note, error: None }
            }
            Err(e) => LoaderList { kind, versions: vec![], recommended: None, note: None, error: Some(e) },
        }
    }))
    .await;
    out.push(LoaderList {
        kind: LoaderKind::Optifine,
        versions: vec![],
        recommended: None,
        note: Some(text!(
            "loader.optifine.note",
            "OptiFine does not allow launchers to download it. Get the file from optifine.net and add it here. Sodium with Iris does the same job on Fabric and NeoForge."
        )),
        error: None,
    });
    out
}

fn note(kind: LoaderKind, mc: &str, versions: &[LoaderVersion]) -> Option<Text> {
    if versions.is_empty() {
        return Some(text!("loader.unsupported", "Not available for Minecraft {version}.", version = mc));
    }
    if !versions.iter().any(|v| v.stable) {
        return Some(text!("loader.onlyBeta", "Only test versions exist for Minecraft {version} so far.", version = mc));
    }
    (kind == LoaderKind::Forge).then(|| {
        text!("loader.forge.support", "Forge is paid for by the ads on its download page. If you use it, consider supporting its authors.")
    })
}

/// Turn "the newest" (an empty version) into an exact version, and check an exact one exists.
pub async fn resolve(ctx: &Ctx, kind: LoaderKind, mc: &str, version: &str) -> Result<String> {
    if kind == LoaderKind::Optifine {
        return Ok(version.to_string());
    }
    let (versions, recommended) = match list(ctx, kind, mc).await {
        Ok(v) => v,
        // Offline, but the exact version was given: it may be installed already.
        Err(e) if !version.is_empty() && e.code == ErrorCode::Network => return Ok(version.to_string()),
        Err(e) => return Err(e),
    };
    let name = display_name(kind);
    if version.is_empty() || version == "latest" || version == "recommended" {
        return recommended.ok_or_else(|| {
            Error::unsupported(format!("{name} is not available for Minecraft {mc}")).hint("Pick another loader or another version.")
        });
    }
    if versions.is_empty() {
        return Err(
            Error::unsupported(format!("{name} is not available for Minecraft {mc}")).hint("Pick another loader or another version.")
        );
    }
    if !versions.iter().any(|v| v.version == version) {
        return Err(Error::not_found(format!("{name} {version} does not exist for Minecraft {mc}")));
    }
    Ok(version.to_string())
}

pub fn display_name(kind: LoaderKind) -> &'static str {
    match kind {
        LoaderKind::Fabric => "Fabric",
        LoaderKind::Quilt => "Quilt",
        LoaderKind::Forge => "Forge",
        LoaderKind::Neoforge => "NeoForge",
        LoaderKind::Optifine => "OptiFine",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering() {
        let mut v = vec!["0.31.0-beta.9", "0.30.2", "0.31.0-beta.10", "0.30.2-beta.1", "0.31.0", "0.4.0"];
        v.sort_by(|a, b| compare(b, a));
        assert_eq!(v, ["0.31.0", "0.31.0-beta.10", "0.31.0-beta.9", "0.30.2", "0.30.2-beta.1", "0.4.0"]);
        assert_eq!(compare("21.1.269", "21.1.99"), Ordering::Greater);
        assert_eq!(compare("26.4.1.7-beta", "26.4.1.6-beta"), Ordering::Greater);
        assert_eq!(compare("26.1.0.0-alpha.15+pre-3", "26.1.0.0-alpha.14+snapshot-11"), Ordering::Greater);
        assert_eq!(compare("26.1.2.71", "26.1.2.71-beta"), Ordering::Greater);
    }
}
