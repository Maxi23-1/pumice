//! What a path inside a pack means: category, merge rule, companions, junk, and pattern matching.

use pumice_base::prelude::*;
use regex::RegexSet;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "PackCategory")]
pub enum Category {
    Block,
    Item,
    Entity,
    Gui,
    Font,
    Particle,
    Painting,
    Environment,
    Sounds,
    /// Block and item models, item definitions and equipment.
    Models,
    Blockstates,
    Lang,
    Shaders,
    /// OptiFine and compatible mods: connected textures, custom items, random and custom entities.
    Optifine,
    Other,
}

/// `(namespace, rest)` of `assets/<namespace>/<rest>`.
pub fn split_asset(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix("assets/")?.split_once('/')
}

pub fn category(path: &str) -> Category {
    let Some((_, rest)) = split_asset(path) else { return Category::Other };
    let mut parts = rest.split('/');
    let first = parts.next().unwrap_or_default();
    let second = parts.next().unwrap_or_default();
    match first {
        "textures" => match second {
            "block" | "blocks" => Category::Block,
            "item" | "items" => Category::Item,
            "entity" | "models" | "trims" | "palettes" => Category::Entity,
            "gui" | "mob_effect" | "map" => Category::Gui,
            "font" => Category::Font,
            "particle" => Category::Particle,
            "painting" => Category::Painting,
            "environment" | "colormap" | "misc" | "effect" => Category::Environment,
            _ => Category::Other,
        },
        "optifine" | "mcpatcher" | "citresewn" | "continuity" | "etf" | "emf" | "animatica" | "fabricskyboxes" => {
            Category::Optifine
        }
        "models" | "items" | "equipment" => Category::Models,
        "blockstates" => Category::Blockstates,
        "lang" => Category::Lang,
        "font" => Category::Font,
        "sounds" | "sounds.json" => Category::Sounds,
        "particles" => Category::Particle,
        "shaders" | "post_effect" => Category::Shaders,
        _ => Category::Other,
    }
}

/// What happens when several packs contain the same path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MergeKind {
    /// The first pack wins, like in the game.
    Override,
    LangJson,
    /// `.lang` files, before 1.13.
    LangLines,
    Sounds,
    Atlas,
    Font,
    Blockstates,
    Regional,
    Splashes,
    /// `items/*.json`, since 1.21.4.
    ItemDefinition,
    /// `overrides` of item models, before 1.21.4.
    ItemOverrides,
}

/// Item definitions replaced model overrides in this format (24w45a, 1.21.4).
pub const ITEM_DEFINITIONS_SINCE: u32 = 44;

pub fn merge_kind(path: &str, major: u32) -> MergeKind {
    let Some((ns, rest)) = split_asset(path) else { return MergeKind::Override };
    let (dir, _) = rest.split_once('/').unwrap_or((rest, ""));
    let json = rest.ends_with(".json");
    match dir {
        "lang" if json => MergeKind::LangJson,
        "lang" if rest.ends_with(".lang") => MergeKind::LangLines,
        "sounds.json" => MergeKind::Sounds,
        "regional_compliancies.json" => MergeKind::Regional,
        "atlases" if json => MergeKind::Atlas,
        "font" if json => MergeKind::Font,
        "blockstates" if json => MergeKind::Blockstates,
        "items" if json => MergeKind::ItemDefinition,
        "models" if json && rest.starts_with("models/item/") && major < ITEM_DEFINITIONS_SINCE => {
            MergeKind::ItemOverrides
        }
        "texts" if ns == "minecraft" && rest == "texts/splashes.txt" => MergeKind::Splashes,
        _ => MergeKind::Override,
    }
}

/// The file whose choice of pack decides for this one, and whether the game itself ties them.
///
/// `stone.png.mcmeta` belongs to `stone.png`. `stone_n.png` (normals), `stone_s.png` (specular)
/// and `stone_e.png` (emissive) belong to `stone.png`, a convention of shader packs and OptiFine.
pub fn companion_of(path: &str) -> Option<(String, bool)> {
    if let Some(base) = path.strip_suffix(".mcmeta") {
        return Some((base.to_string(), true));
    }
    let stem = path.strip_suffix(".png")?;
    let base = ["_n", "_s", "_e"].iter().find_map(|s| stem.strip_suffix(s))?;
    (!base.is_empty() && !base.ends_with('/')).then(|| (format!("{base}.png"), false))
}

/// Editor leftovers and system files that no version of the game reads.
pub fn is_junk(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(lower.as_str(), "thumbs.db" | "desktop.ini" | ".ds_store" | ".gitignore" | ".gitattributes" | ".gitkeep")
        || matches!(
            ext,
            "psd"
                | "psb"
                | "xcf"
                | "kra"
                | "pdn"
                | "ase"
                | "aseprite"
                | "bbmodel"
                | "blend"
                | "bak"
                | "tmp"
                | "zip"
                | "rar"
                | "7z"
                | "exe"
                | "lnk"
        )
        || name.starts_with("._")
        || name.ends_with('~')
        || path.split('/').any(|p| p == "__MACOSX" || p == ".git")
}

/// Normalise a name from an archive. `None` when it tries to leave the pack or cannot exist.
pub fn clean(name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    let name = name.strip_prefix("./").unwrap_or(&name);
    let ok = !name.is_empty()
        && name.len() < 1024
        && !name.bytes().any(|b| b < 0x20 || b == b':' || b == 0x7f)
        && name.trim_end_matches('/').split('/').all(|p| !p.is_empty() && p != "." && p != "..");
    ok.then(|| name.to_string())
}

/// Names the game refuses since 1.11: resource locations are lowercase.
pub fn is_valid_location(path: &str) -> bool {
    path.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-'))
}

/// User-written patterns: exact paths, folders (`a/b/`) and globs with `*`, `**` and `?`.
#[derive(Debug, Default)]
pub struct Patterns {
    exact: HashMap<String, usize>,
    set: Option<RegexSet>,
    /// Index of each regex in the original list.
    index: Vec<usize>,
}

/// Which pattern matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Exact(usize),
    Glob(usize),
}

impl Hit {
    pub fn index(self) -> usize {
        let (Hit::Exact(i) | Hit::Glob(i)) = self;
        i
    }
}

impl Patterns {
    pub fn new<'a>(patterns: impl Iterator<Item = &'a str>) -> Result<Self> {
        let mut out = Self::default();
        let mut regexes = Vec::new();
        for (i, p) in patterns.enumerate() {
            let p = p.trim_start_matches('/');
            if p.is_empty() {
                return Err(Error::invalid("A file pattern is empty"));
            }
            if p.contains(['*', '?']) || p.ends_with('/') {
                regexes.push(glob_regex(p));
                out.index.push(i);
            } else {
                out.exact.insert(p.to_string(), i);
            }
        }
        if !regexes.is_empty() {
            let set = RegexSet::new(&regexes)
                .map_err(|e| Error::invalid(format!("The file patterns are too complex: {e}")))?;
            out.set = Some(set);
        }
        Ok(out)
    }

    /// An exact path beats every pattern. Among patterns the last one in the list wins.
    pub fn find(&self, path: &str) -> Option<Hit> {
        if let Some(i) = self.exact.get(path) {
            return Some(Hit::Exact(*i));
        }
        let set = self.set.as_ref()?;
        set.matches(path).iter().next_back().map(|i| Hit::Glob(self.index[i]))
    }
}

fn glob_regex(glob: &str) -> String {
    let mut out = String::from("(?s)^");
    let mut rest = glob;
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix("**/") {
            out.push_str("(?:.*/)?");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("**") {
            out.push_str(".*");
            rest = r;
        } else {
            match c {
                '*' => out.push_str("[^/]*"),
                '?' => out.push_str("[^/]"),
                c => out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    if glob.ends_with('/') {
        out.push_str(".*");
    }
    out.push('$');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        let c = |p: &str| category(&format!("assets/minecraft/{p}"));
        assert_eq!(c("textures/block/stone.png"), Category::Block);
        assert_eq!(c("textures/blocks/stone.png"), Category::Block);
        assert_eq!(c("textures/gui/sprites/a.png"), Category::Gui);
        assert_eq!(c("items/stick.json"), Category::Models);
        assert_eq!(c("sounds.json"), Category::Sounds);
        assert_eq!(c("post_effect/blur.json"), Category::Shaders);
        assert_eq!(c("optifine/ctm/x.properties"), Category::Optifine);
        assert_eq!(c("atlases/blocks.json"), Category::Other);
        assert_eq!(category("pack.mcmeta"), Category::Other);
    }

    #[test]
    fn companions() {
        assert_eq!(companion_of("a/stone.png.mcmeta"), Some(("a/stone.png".into(), true)));
        assert_eq!(companion_of("a/stone_n.png.mcmeta"), Some(("a/stone_n.png".into(), true)));
        assert_eq!(companion_of("a/stone_n.png"), Some(("a/stone.png".into(), false)));
        assert_eq!(companion_of("a/stone.png"), None);
        assert_eq!(companion_of("a/_n.png"), None);
    }

    #[test]
    fn names_from_archives() {
        assert_eq!(clean("assets\\minecraft\\a.png").unwrap(), "assets/minecraft/a.png");
        for bad in ["../a", "a/../b", "/etc/passwd", "C:/x", "a//b", "a\0b", "", "a/./b", "..", "..\\x"] {
            assert!(clean(bad).is_none(), "{bad:?}");
        }
        assert!(
            is_junk("assets/minecraft/textures/Thumbs.db") && is_junk("__MACOSX/assets/a.png") && is_junk("a/b.PSD")
        );
        assert!(!is_junk("assets/minecraft/textures/block/stone.png"));
    }

    #[test]
    fn patterns() {
        let list = [
            "assets/minecraft/textures/block/",
            "assets/*/textures/item/*.png",
            "**/stone*.png",
            "assets/a.json",
            "**/*_n.png",
        ];
        let p = Patterns::new(list.into_iter()).unwrap();
        assert_eq!(p.find("assets/minecraft/textures/block/x/y.png"), Some(Hit::Glob(0)));
        assert_eq!(p.find("assets/foo/textures/item/a.png"), Some(Hit::Glob(1)));
        assert_eq!(p.find("assets/foo/textures/item/a/b.png"), None);
        assert_eq!(p.find("assets/minecraft/textures/block/stone_n.png"), Some(Hit::Glob(4)), "the last pattern wins");
        assert_eq!(p.find("stone1.png"), Some(Hit::Glob(2)));
        assert_eq!(p.find("assets/a.json"), Some(Hit::Exact(3)));
        assert_eq!(p.find("assets/axjson"), None);
        assert!(Patterns::new(["/"].into_iter()).is_err());
    }
}
