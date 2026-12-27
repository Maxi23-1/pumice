//! Facts about one pack, for the list of resource packs.

use crate::checks::{self, Warning};
use crate::formats::{self, Compat, Format, FormatRange};
use crate::mcmeta::{self, Span};
use crate::pack::{Layout, Pack, PackKind};
use crate::paths::{self, Category};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PackCategoryFiles")]
pub struct CategoryFiles {
    pub category: Category,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PackOverlayInfo")]
pub struct OverlayInfo {
    pub directory: String,
    pub formats: Option<FormatRange>,
    /// It applies to the version asked for.
    pub active: bool,
}

/// Everything known about one resource pack.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ResourcePackInfo")]
pub struct PackInfo {
    pub path: PathBuf,
    /// File name without `.zip` and colour codes.
    pub name: String,
    pub kind: PackKind,
    pub layout: Layout,
    pub size: u64,
    pub description: Vec<Span>,
    pub formats: Option<FormatRange>,
    /// The same as game versions, for example `1.21.2 - 1.21.4`.
    pub versions: Option<String>,
    /// Relation to the version asked for. Null when none was given.
    pub compat: Option<Compat>,
    /// Usual texture size: 16, 32, 128...
    pub resolution: Option<u32>,
    pub icon_url: Option<String>,
    /// Resource files, without overlays.
    pub files: usize,
    pub categories: Vec<CategoryFiles>,
    pub overlays: Vec<OverlayInfo>,
    /// Codes of languages it adds or changes.
    pub languages: Vec<String>,
    /// Names of the packs it was merged from, when Pumice made it.
    pub merged_from: Vec<String>,
    pub warnings: Vec<Warning>,
}

/// Describe an open pack. `icon_url` is the address of its icon, used when it has one.
pub fn describe(pack: &Pack, target: Option<Format>, icon_url: String) -> PackInfo {
    let view = pack.view(target);
    let mut categories: BTreeMap<Category, usize> = BTreeMap::new();
    let mut languages: Vec<String> = pack.meta.languages.keys().cloned().collect();
    for (path, _) in &view {
        *categories.entry(paths::category(path)).or_default() += 1;
        if let Some((_, rest)) = paths::split_asset(path)
            && let Some(code) =
                rest.strip_prefix("lang/").and_then(|f| f.strip_suffix(".json").or_else(|| f.strip_suffix(".lang")))
        {
            languages.push(code.to_ascii_lowercase());
        }
    }
    languages.sort();
    languages.dedup();
    let formats = pack.meta.declared();
    PackInfo {
        path: pack.path.clone(),
        name: mcmeta::strip_codes(&pack.name()),
        kind: pack.kind(),
        layout: pack.layout,
        size: pack.size,
        description: pack.meta.description.clone(),
        formats,
        versions: formats.and_then(|r| formats::versions_text(&r)),
        compat: target.map(|t| pack.meta.compat(t)),
        resolution: pack.resolution(),
        icon_url: pack.find("pack.png").map(|_| icon_url),
        files: view.len(),
        categories: categories.into_iter().map(|(category, files)| CategoryFiles { category, files }).collect(),
        overlays: pack
            .meta
            .overlays
            .iter()
            .map(|o| OverlayInfo {
                directory: o.dir.clone(),
                formats: o.range(),
                active: target.is_some_and(|t| o.applies(t)),
            })
            .collect(),
        languages,
        merged_from: merged_from(pack).unwrap_or_default(),
        warnings: checks::of_pack(pack, target, None),
    }
}

fn merged_from(pack: &Pack) -> Option<Vec<String>> {
    let v: Value = serde_json::from_slice(&pack.read(pack.find(crate::build::PROVENANCE)?).ok()?).ok()?;
    Some(v["sources"].as_array()?.iter().filter_map(|s| s["name"].as_str().map(str::to_owned)).collect())
}
