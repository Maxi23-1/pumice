//! Warnings about a merged pack: things that will look wrong in the game.

use crate::formats::{Compat, Format, versions_text};
use crate::lenient;
use crate::pack::{Layout, Pack};
use crate::par;
use crate::paths::{self, split_asset};
use crate::resolve::{LeftOut, Outcome, Resolved, Resolver};
use pumice_base::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Paths listed with each warning. The count is always complete.
const SAMPLE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RespackSeverity")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RespackWarningCode")]
pub enum WarningCode {
    SourceMissing,
    SourceChanged,
    /// A texture pack from before 1.6.1.
    LegacyPack,
    BedrockPack,
    FormatTooOld,
    FormatTooNew,
    /// The game does not accept the version information of the pack.
    FormatRejected,
    PackProblem,
    ConditionalOverlays,
    DataFolder,
    InvalidNames,
    /// Files that the target version looks for somewhere else.
    UnusedPaths,
    ShadersOtherVersion,
    ShadersMixed,
    BrokenFiles,
    /// Normal maps, animations or emissive textures left out with their texture.
    CompanionsLeftOut,
    MixedModels,
    /// Connected textures or custom items moved to their own folder.
    SetsMoved,
    SetsSplit,
    MissingTextures,
    /// Missing here, but a mod may provide them.
    MaybeMissingTextures,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackWarning")]
pub struct Warning {
    pub code: WarningCode,
    pub severity: Severity,
    pub text: Text,
    /// Index of the source it is about.
    pub source: Option<usize>,
    /// Number of files affected, 0 when it is about the whole pack.
    pub count: usize,
    /// The first files affected.
    pub paths: Vec<String>,
}

impl Warning {
    fn new(code: WarningCode, severity: Severity, source: Option<usize>, text: Text) -> Self {
        Self { code, severity, text, source, count: 0, paths: vec![] }
    }

    fn files(mut self, paths: impl IntoIterator<Item = String>) -> Self {
        for p in paths {
            self.count += 1;
            if self.paths.len() < SAMPLE {
                self.paths.push(p);
            }
        }
        self
    }
}

/// Problems of a single pack, whatever it is merged with.
pub fn of_pack(pack: &Pack, target: Option<Format>, source: Option<usize>) -> Vec<Warning> {
    use Severity as S;
    use WarningCode as C;
    let mut out = Vec::new();
    match pack.layout {
        Layout::LegacyTexture => {
            out.push(Warning::new(C::LegacyPack, S::Error, source, text!("respack.warn.legacy", "This is a texture pack from before Minecraft 1.6.1. The files changed names and places since then, so it has to be converted first (Mojang's Texture Ender does it) and then updated to your version.")));
            return out;
        }
        Layout::Bedrock => {
            out.push(Warning::new(
                C::BedrockPack,
                S::Error,
                source,
                text!(
                    "respack.warn.bedrock",
                    "This pack is for Minecraft: Bedrock Edition and does not work in Java Edition."
                ),
            ));
            return out;
        }
        Layout::Resource => {}
    }
    if let Some(target) = target {
        let versions = pack.meta.declared().and_then(|r| versions_text(&r)).unwrap_or_else(|| "?".into());
        match pack.meta.compat(target) {
            Compat::TooOld => out.push(Warning::new(
                C::FormatTooOld,
                S::Warning,
                source,
                text!(
                    "respack.warn.tooOld",
                    "Made for older versions ({versions}). Some textures may be missing or misplaced.",
                    versions = versions
                ),
            )),
            Compat::TooNew => out.push(Warning::new(
                C::FormatTooNew,
                S::Warning,
                source,
                text!(
                    "respack.warn.tooNew",
                    "Made for newer versions ({versions}). Some textures may be missing or misplaced.",
                    versions = versions
                ),
            )),
            Compat::Rejected => out.push(Warning::new(
                C::FormatRejected,
                S::Info,
                source,
                text!(
                    "respack.warn.rejected",
                    "The game does not accept the version numbers of this pack and lists it as incompatible."
                ),
            )),
            Compat::Compatible | Compat::Unknown => {}
        }
    }
    for p in &pack.problems {
        out.push(Warning::new(C::PackProblem, S::Info, source, Text::raw(p.clone())));
    }
    if pack.refused > 0 {
        let mut w = Warning::new(
            C::InvalidNames,
            S::Warning,
            source,
            text!("respack.warn.refused", "{count} files have unsafe names and were ignored.", count = pack.refused),
        );
        w.count = pack.refused;
        out.push(w);
    }
    if !pack.meta.conditional_overlays.is_empty() {
        let sections = pack.meta.conditional_overlays.join(", ");
        out.push(Warning::new(
            C::ConditionalOverlays,
            S::Warning,
            source,
            text!(
                "respack.warn.conditional",
                "Parts of this pack depend on installed mods ({sections}). Those parts are not merged.",
                sections = sections
            ),
        ));
    }
    if pack.entries().iter().any(|e| e.path.starts_with("data/")) {
        out.push(Warning::new(
            C::DataFolder,
            S::Info,
            source,
            text!("respack.warn.data", "This pack also contains a data pack. Only its resources are merged."),
        ));
    }
    out
}

/// A place that changed between versions.
struct Moved {
    /// Start of the path after the namespace.
    prefix: &'static str,
    suffix: &'static str,
    /// Read from this format on.
    since: u32,
    /// No longer read from this format on.
    until: u32,
}

/// From the format history of the Minecraft Wiki. Only moves that are certain are listed.
const MOVED: &[Moved] = &[
    Moved { prefix: "textures/blocks/", suffix: "", since: 1, until: 4 },
    Moved { prefix: "textures/items/", suffix: "", since: 1, until: 4 },
    Moved { prefix: "textures/block/", suffix: "", since: 4, until: u32::MAX },
    Moved { prefix: "textures/item/", suffix: "", since: 4, until: u32::MAX },
    Moved { prefix: "lang/", suffix: ".lang", since: 1, until: 4 },
    Moved { prefix: "lang/", suffix: ".json", since: 4, until: u32::MAX },
    Moved { prefix: "font/", suffix: ".json", since: 4, until: u32::MAX },
    Moved { prefix: "atlases/", suffix: ".json", since: 12, until: u32::MAX },
    Moved { prefix: "textures/font/unicode_page_", suffix: ".png", since: 1, until: 15 },
    Moved { prefix: "textures/gui/widgets.png", suffix: "", since: 1, until: 16 },
    Moved { prefix: "textures/gui/icons.png", suffix: "", since: 1, until: 16 },
    Moved { prefix: "textures/gui/sprites/", suffix: "", since: 16, until: u32::MAX },
    Moved { prefix: "textures/map/map_icons.png", suffix: "", since: 1, until: 30 },
    Moved { prefix: "textures/models/armor/", suffix: "", since: 1, until: 37 },
    Moved { prefix: "textures/entity/equipment/", suffix: "", since: 37, until: u32::MAX },
    Moved { prefix: "items/", suffix: ".json", since: 44, until: u32::MAX },
    Moved { prefix: "shaders/core/", suffix: ".json", since: 1, until: 52 },
    Moved { prefix: "textures/environment/moon_phases.png", suffix: "", since: 1, until: 70 },
    Moved { prefix: "textures/environment/sun.png", suffix: "", since: 1, until: 70 },
    Moved { prefix: "textures/entity/bed/", suffix: "", since: 1, until: 86 },
    Moved { prefix: "textures/trims/color_palettes/", suffix: "", since: 1, until: 89 },
];

fn is_read_by(rest: &str, major: u32) -> bool {
    !MOVED
        .iter()
        .any(|m| rest.starts_with(m.prefix) && rest.ends_with(m.suffix) && !(m.since..m.until).contains(&major))
}

/// Problems that come from the combination.
pub fn of_result(r: &Resolver<'_>, res: &Resolved) -> Vec<Warning> {
    use Severity as S;
    use WarningCode as C;
    let target = r.project.target.format;
    let mut out = Vec::new();
    // Before 1.19.3 models could use images from any folder, and atlases still allow it.
    let mut referenced = models(r, res, &mut out);
    if target.major >= FREE_FOLDERS_UNTIL && !has_atlases(res) {
        referenced.clear();
    }
    let mut unused: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut invalid: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut shaders: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut companions: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for a in &res.assets {
        let rest = split_asset(&a.path).map_or("", |(_, r)| r);
        if matches!(a.outcome, Outcome::Out(LeftOut::Companion)) && !res.split_sets.iter().any(|s| s.path == a.path) {
            if let Some(c) = a.candidates.first() {
                companions.entry(c.source).or_default().push(a.path.to_string());
            }
            continue;
        }
        for &s in a.used() {
            if a.path.starts_with("assets/minecraft/")
                && !is_read_by(rest, target.major)
                && !referenced.contains(&*a.path)
            {
                unused.entry(s).or_default().push(a.path.to_string());
            }
            // Mods and the oldest versions read other names, the rest of the game does not.
            if target.major >= 3 && !paths::is_valid_location(&a.path) {
                invalid.entry(s).or_default().push(a.path.to_string());
            }
            if rest.starts_with("shaders/") || rest.starts_with("post_effect/") {
                shaders.entry(s).or_default().push(a.path.to_string());
            }
        }
    }
    for (s, files) in unused {
        out.push(
            Warning::new(
                C::UnusedPaths,
                S::Warning,
                Some(s),
                text!(
                    "respack.warn.unused",
                    "{count} files are in a place that the chosen version does not read, so they have no effect.",
                    count = files.len()
                ),
            )
            .files(files),
        );
    }
    for (s, files) in invalid {
        out.push(
            Warning::new(
                C::InvalidNames,
                S::Warning,
                Some(s),
                text!(
                    "respack.warn.names",
                    "{count} files have names with capitals, spaces or symbols. The game ignores them.",
                    count = files.len()
                ),
            )
            .files(files),
        );
    }
    if shaders.len() > 1 {
        let files = shaders.values().flatten().cloned().collect::<Vec<_>>();
        out.push(
            Warning::new(
                C::ShadersMixed,
                S::Warning,
                None,
                text!(
                    "respack.warn.shadersMixed",
                    "{count} packs replace the game's shaders. They were made separately and may not work together.",
                    count = shaders.len()
                ),
            )
            .files(files),
        );
    }
    for (s, files) in shaders {
        let fits = r.packs[s].as_deref().is_some_and(|p| p.meta.compat(target) == Compat::Compatible);
        if !fits {
            out.push(Warning::new(C::ShadersOtherVersion, S::Warning, Some(s), text!("respack.warn.shadersVersion", "This pack replaces the game's shaders and was made for another version. That often breaks the picture. Leave its shaders folder out if something looks wrong.")).files(files));
        }
    }
    for (s, files) in companions {
        out.push(Warning::new(C::CompanionsLeftOut, S::Info, Some(s), text!("respack.warn.companions", "{count} animation, normal, specular or emissive files were left out because their texture comes from another pack.", count = files.len())).files(files));
    }
    for (fixed, code, severity) in [(true, C::SetsMoved, S::Info), (false, C::SetsSplit, S::Warning)] {
        let files: Vec<_> = res.split_sets.iter().filter(|s| s.fixed == fixed).map(|s| s.path.to_string()).collect();
        if files.is_empty() {
            continue;
        }
        let text = if fixed {
            text!(
                "respack.warn.setsMoved",
                "{count} sets of connected textures or custom items shared a folder with another pack. They were moved to a folder of their own.",
                count = files.len()
            )
        } else {
            text!(
                "respack.warn.setsSplit",
                "{count} sets of connected textures or custom items take some of their images from another pack.",
                count = files.len()
            )
        };
        out.push(Warning::new(code, severity, None, text).files(files));
    }
    let mut broken: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (s, path, why) in &res.broken {
        broken.entry(*s).or_default().push(format!("{path}: {why}"));
    }
    for (s, files) in broken {
        out.push(
            Warning::new(
                C::BrokenFiles,
                S::Warning,
                Some(s),
                text!(
                    "respack.warn.broken",
                    "{count} files could not be read and are skipped when merging.",
                    count = files.len()
                ),
            )
            .files(files),
        );
    }
    out.sort_by_key(|w| w.severity);
    out
}

/// From 1.19.3 on, block and item images outside the usual folders need an atlas file.
const FREE_FOLDERS_UNTIL: u32 = 12;

fn has_atlases(res: &Resolved) -> bool {
    res.assets.iter().any(|a| !a.is_out() && a.path.contains("/atlases/"))
}

/// What a model refers to.
#[derive(Default)]
struct Refs {
    textures: Vec<String>,
    has_elements: bool,
}

fn refs(bytes: &[u8]) -> Option<Refs> {
    let v = lenient::parse(bytes).ok()?;
    let mut out = Refs { has_elements: v.get("elements").is_some(), ..Default::default() };
    for t in v.get("textures").and_then(Value::as_object).into_iter().flat_map(|o| o.values()) {
        // Since 26.1 a texture can be an object with its sprite and options.
        let Some(id) = t.as_str().or_else(|| t["sprite"].as_str()) else { continue };
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        // Trim textures are made by the game from palettes; no pack contains them.
        if id.starts_with('#') || path == "missingno" || path.starts_with("trims/") || path.is_empty() {
            continue;
        }
        out.textures.push(format!("assets/{ns}/textures/{path}.png"));
    }
    Some(out)
}

/// Check the images that models use. Returns all of them.
fn models(r: &Resolver<'_>, res: &Resolved, out: &mut Vec<Warning>) -> HashSet<String> {
    let list: Vec<(usize, usize)> = res
        .assets
        .iter()
        .filter(|a| a.path.ends_with(".json") && split_asset(&a.path).is_some_and(|(_, p)| p.starts_with("models/")))
        .filter_map(|a| {
            let source = *a.used().first()?;
            Some((source, a.candidate(source)?.entry))
        })
        .collect();
    let parsed = par::map(&list, par::readers(), 32, |&(s, e)| refs(&r.read(s, e).ok()?));

    // Atlases can create sprites out of other images, so with them nothing is certain.
    let has_atlases = has_atlases(res);
    let mut referenced = HashSet::new();
    let own_textures: BTreeSet<&str> = res
        .assets
        .iter()
        .filter(|a| !a.is_out() && a.path.ends_with(".png"))
        .filter_map(|a| split_asset(&a.path))
        .map(|(ns, _)| ns)
        .collect();
    let mut missing: BTreeMap<(usize, bool), BTreeSet<String>> = BTreeMap::new();
    let mut mixed: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for (&(source, entry), refs) in list.iter().zip(parsed) {
        let Some(refs) = refs else { continue };
        for texture in refs.textures {
            referenced.insert(texture.clone());
            let found = res.find(&texture).filter(|a| !a.is_out());
            if let Some(a) = found {
                let taken = a.used().first().is_some_and(|s| *s != source);
                if refs.has_elements && taken && a.differs() && a.candidate(source).is_some() {
                    let model = r.packs[source].as_deref().map(|p| p.entry(entry).path.to_string());
                    mixed.entry(source).or_default().extend(model);
                }
                continue;
            }
            let ns = split_asset(&texture).map_or("", |(ns, _)| ns);
            let certain = match (ns, r.vanilla) {
                ("minecraft", Some(v)) if v.find(&texture).is_some() => continue,
                ("minecraft", Some(_)) => !has_atlases,
                // Without the game files there is no telling what exists.
                ("minecraft", None) => continue,
                _ if own_textures.contains(ns) => false,
                _ => continue,
            };
            missing.entry((source, certain)).or_default().insert(texture);
        }
    }
    for ((s, certain), files) in missing {
        let w = if certain {
            Warning::new(
                WarningCode::MissingTextures,
                Severity::Warning,
                Some(s),
                text!(
                    "respack.warn.missing",
                    "{count} textures used by models of this pack are nowhere to be found. They will show as pink and black squares.",
                    count = files.len()
                ),
            )
        } else {
            Warning::new(
                WarningCode::MaybeMissingTextures,
                Severity::Info,
                Some(s),
                text!(
                    "respack.warn.maybeMissing",
                    "{count} textures used by models of this pack are not in the merged pack. That is fine if a mod or an atlas provides them.",
                    count = files.len()
                ),
            )
        };
        out.push(w.files(files));
    }
    for (s, files) in mixed {
        out.push(
            Warning::new(
                WarningCode::MixedModels,
                Severity::Info,
                Some(s),
                text!(
                    "respack.warn.mixedModels",
                    "{count} custom shapes of this pack use textures of another pack and may look wrong.",
                    count = files.len()
                ),
            )
            .files(files),
        );
    }
    referenced
}

/// Warning about a source that cannot be used at all.
pub fn missing_source(source: usize, name: &str) -> Warning {
    Warning::new(
        WarningCode::SourceMissing,
        Severity::Error,
        Some(source),
        text!(
            "respack.warn.sourceMissing",
            "{name} is no longer where it was. Add it again or remove it from the project.",
            name = name
        ),
    )
}

pub fn unreadable_source(source: usize, why: &Error) -> Warning {
    Warning::new(WarningCode::SourceMissing, Severity::Error, Some(source), Text::raw(why.message.clone()))
}

pub fn changed_source(source: usize, name: &str) -> Warning {
    Warning::new(
        WarningCode::SourceChanged,
        Severity::Info,
        Some(source),
        text!("respack.warn.sourceChanged", "{name} changed since it was added.", name = name),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_by_version() {
        assert!(is_read_by("textures/blocks/stone.png", 3) && !is_read_by("textures/blocks/stone.png", 4));
        assert!(!is_read_by("lang/en_us.json", 3) && is_read_by("lang/en_us.json", 4));
        assert!(is_read_by("textures/gui/icons.png", 15) && !is_read_by("textures/gui/icons.png", 18));
        assert!(is_read_by("anything/else", 104));
    }

    #[test]
    fn model_references() {
        let r = refs(br##"{"textures":{"a":"block/x","b":"#a","c":{"sprite":"my:y","force_translucent":true},"d":"minecraft:trims/items/q","e":5},"elements":[]}"##).unwrap();
        assert_eq!(r.textures, ["assets/minecraft/textures/block/x.png", "assets/my/textures/y.png"]);
        assert!(r.has_elements);
    }
}
