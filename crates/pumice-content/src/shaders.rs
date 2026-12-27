//! Can this instance show shaders, and if not, what is missing.

use crate::model::Version;
use crate::modrinth;
use crate::scan;
use crate::search::Target;
use futures_util::future::join_all;
use pumice_base::content::{ContentEntry, ContentKind};
use pumice_base::instance::{GameKind, LoaderKind};
use pumice_base::prelude::*;

const IRIS: (&str, &str, &str) = ("YL57xq9U", "iris", "Iris Shaders");
const SODIUM: (&str, &str, &str) = ("AANobbMI", "sodium", "Sodium");
const OCULUS: (&str, &str, &str) = ("GchcoXML", "oculus", "Oculus");
const EMBEDDIUM: (&str, &str, &str) = ("sk9rgfiA", "embeddium", "Embeddium");

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ShaderParams {
    pub instance: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ShaderLoader {
    /// `iris`, `oculus`, `optifine` or `canvas`.
    pub id: String,
    pub name: String,
    pub version: String,
    /// Null when it is the instance's own loader.
    pub path: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShaderSuggestion {
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub name: String,
    /// Version for this instance. Null when offline.
    pub version_id: Option<String>,
    pub version: Option<String>,
    pub installed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShaderSupport {
    /// Shader packs work right now.
    pub ready: bool,
    /// The one in use, or one that is switched off.
    pub loader: Option<ShaderLoader>,
    /// Shader pack formats that work: values for the `shaderLoaders` search filter. Vanilla core
    /// shaders are resource packs and work in every instance.
    pub formats: Vec<String>,
    /// What to install, together, to get shaders. Empty when nothing is needed or possible.
    pub suggestions: Vec<ShaderSuggestion>,
    pub message: Text,
    /// Shader packs in the instance.
    pub packs: u32,
}

fn find(inst: &Instance, entries: &[ContentEntry]) -> Option<ShaderLoader> {
    if let Some(l) = inst.loader.as_ref().filter(|l| l.kind == LoaderKind::Optifine) {
        return Some(ShaderLoader {
            id: "optifine".into(),
            name: "OptiFine".into(),
            version: l.version.clone(),
            path: None,
            enabled: true,
        });
    }
    let known = ["iris", "oculus", "optifine", "canvas"];
    let mut found: Vec<ShaderLoader> = entries
        .iter()
        .filter(|e| e.kind == ContentKind::Mod)
        .filter_map(|e| {
            let id = known.iter().find(|k| e.mod_ids.iter().any(|m| m == *k))?;
            Some(ShaderLoader {
                id: id.to_string(),
                name: e.name.clone(),
                version: e.version.clone(),
                path: Some(e.path.clone()),
                enabled: e.enabled,
            })
        })
        .collect();
    found.sort_by_key(|l| !l.enabled);
    found.into_iter().next()
}

fn formats_of(loader: &str) -> &'static [&'static str] {
    match loader {
        // Iris and Oculus read OptiFine's format as well as their own additions.
        "iris" | "oculus" => &["iris", "optifine"],
        "optifine" => &["optifine"],
        "canvas" => &["canvas"],
        _ => &[],
    }
}

/// Formats that work with what is installed.
pub fn formats(inst: &Instance, entries: &[ContentEntry]) -> Vec<String> {
    // Rust Edition reads its own shaders and the packs made for Iris and OptiFine, without a mod.
    if inst.game == GameKind::Horizon {
        return ["horizon", "iris", "optifine"].map(String::from).to_vec();
    }
    let active = find(inst, entries).filter(|l| l.enabled);
    active.map(|l| formats_of(&l.id).iter().map(|s| s.to_string()).collect()).unwrap_or_default()
}

pub async fn support(ctx: &Ctx, p: ShaderParams) -> Result<ShaderSupport> {
    let inst = ctx.instances.find(&p.instance)?;
    let entries = scan::scan(ctx, &inst.id).await?.entries;
    let packs = entries.iter().filter(|e| e.kind == ContentKind::Shaderpack).count() as u32;
    let loader = find(&inst, &entries);
    let formats = formats(&inst, &entries);
    let mut out = ShaderSupport { ready: !formats.is_empty(), loader, formats, suggestions: vec![], message: Text::default(), packs };
    if inst.game == GameKind::Horizon {
        out.message = text!("shaders.horizon", "Rust Edition loads shader packs by itself.");
        return Ok(out);
    }
    if let Some(l) = &out.loader {
        out.message = if l.enabled {
            text!("shaders.ready", "{name} loads the shader packs.", name = l.name.clone())
        } else {
            text!("shaders.disabled", "{name} is installed but switched off.", name = l.name.clone())
        };
        return Ok(out);
    }
    let sets: &[&[(&str, &str, &str)]] = match inst.loader.as_ref().map(|l| l.kind) {
        Some(LoaderKind::Fabric | LoaderKind::Quilt) => &[&[IRIS, SODIUM]],
        // Iris came to NeoForge with 1.21; before that there was only Oculus.
        Some(LoaderKind::Neoforge) => &[&[IRIS, SODIUM], &[OCULUS, EMBEDDIUM]],
        Some(LoaderKind::Forge) => &[&[OCULUS, EMBEDDIUM]],
        Some(LoaderKind::Optifine) | None => {
            out.message = text!(
                "shaders.needsModLoader",
                "Shader packs need Iris or OptiFine. Add a mod loader such as Fabric to this instance first."
            );
            return Ok(out);
        }
    };
    let target = Target::of(&inst);
    let q = target.query(ContentKind::Mod);
    let mut offline = false;
    for set in sets {
        let found = join_all(set.iter().map(|(id, ..)| modrinth::project_versions(ctx, id, &q))).await;
        let mut picks: Vec<Option<Version>> = Vec::new();
        for f in found {
            match f {
                Ok(list) => picks.push(target.choose(list)),
                Err(e) if e.code == ErrorCode::Network => offline = true,
                Err(e) => return Err(e),
            }
        }
        // All of them or none: Iris without a matching Sodium does not start.
        if !offline && picks.iter().any(Option::is_none) {
            continue;
        }
        picks.resize(set.len(), None);
        out.suggestions = set
            .iter()
            .zip(picks)
            .map(|((id, slug, name), v)| ShaderSuggestion {
                provider: modrinth::ID.into(),
                project_id: id.to_string(),
                slug: slug.to_string(),
                name: name.to_string(),
                version: v.as_ref().map(|v| v.number.clone()),
                version_id: v.map(|v| v.id),
                installed: entries.iter().any(|e| e.enabled && e.mod_ids.iter().any(|m| m == slug)),
            })
            .collect();
        out.message = text!("shaders.install", "Install {name} to use shader packs.", name = set[0].2);
        return Ok(out);
    }
    out.message =
        text!("shaders.none", "There is no shader loader for Minecraft {mc} with this mod loader yet.", mc = inst.mc_version.clone());
    Ok(out)
}
