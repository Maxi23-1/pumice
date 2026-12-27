//! Small hand-kept tables, for facts no catalogue publishes.

use crate::model::{PerformanceImpact, squash};
use PerformanceImpact::*;

/// Effect on frame rate or memory, by mod id or slug without punctuation. Only clear cases.
const IMPACT: &[(&str, PerformanceImpact)] = &[
    ("badoptimizations", Improves),
    ("bobby", Medium),
    ("c2me", Improves),
    ("clumps", Improves),
    ("continuity", Low),
    ("cullleaves", Improves),
    ("distanthorizons", High),
    ("dynamicfps", Improves),
    ("ebe", Improves),
    ("embeddium", Improves),
    ("enhancedblockentities", Improves),
    ("entityculling", Improves),
    ("ferritecore", Improves),
    ("immediatelyfast", Improves),
    ("iris", Low),
    ("krypton", Improves),
    ("lazydfu", Improves),
    ("lithium", Improves),
    ("memoryleakfix", Improves),
    ("modernfix", Improves),
    ("moreculling", Improves),
    ("nvidium", Improves),
    ("oculus", Low),
    ("optifine", Improves),
    ("phosphor", Improves),
    ("physicsmod", High),
    ("rubidium", Improves),
    ("saturn", Improves),
    ("scalablelux", Improves),
    ("sodium", Improves),
    ("soundphysicsremastered", Medium),
    ("starlight", Improves),
    ("threadtweak", Improves),
    ("vmp", Improves),
];

pub fn impact(id: &str) -> Option<PerformanceImpact> {
    let key = squash(id);
    IMPACT.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// From the tags of a catalogue, or the table when they say nothing.
pub fn impact_of(slug: &str, categories: &[String]) -> Option<PerformanceImpact> {
    if let Some(i) = impact(slug) {
        return Some(i);
    }
    categories.iter().find_map(|c| match c.to_ascii_lowercase().as_str() {
        "optimization" | "performance" => Some(Improves),
        "potato" | "low" => Some(Low),
        "medium" => Some(Medium),
        "high" | "screenshot" => Some(High),
        _ => None,
    })
}

/// Pairs that do not work together although neither says so in its metadata.
pub const INCOMPATIBLE: &[(&str, &str, &str)] = &[
    ("optifine", "sodium", "Both replace the world renderer."),
    ("optifine", "embeddium", "Both replace the world renderer."),
    ("optifine", "rubidium", "Both replace the world renderer."),
    ("optifine", "iris", "Both load shader packs."),
    ("optifine", "oculus", "Both load shader packs."),
    ("optifine", "canvas", "Both replace the world renderer."),
    ("sodium", "embeddium", "Embeddium is a fork of Sodium; keep one of them."),
    ("sodium", "rubidium", "Rubidium is a port of Sodium; keep one of them."),
    ("embeddium", "rubidium", "Embeddium is the successor of Rubidium; keep one of them."),
    ("canvas", "sodium", "Both replace the world renderer."),
    ("canvas", "iris", "Both load shader packs."),
    ("iris", "oculus", "Oculus is a port of Iris; keep one of them."),
    ("phosphor", "starlight", "Both replace the light engine."),
    ("scalablelux", "starlight", "Both replace the light engine."),
    ("lithium", "radium", "Radium is a port of Lithium; keep one of them."),
    ("lithium", "canary", "Canary is a port of Lithium; keep one of them."),
];

/// Licences approved by the OSI or FSF, by SPDX prefix.
pub fn is_open_source(license: &str) -> Option<bool> {
    let l = license.trim().to_ascii_lowercase();
    if l.is_empty() || l == "custom" || l == "other" || l == "unspecified" {
        return None;
    }
    const OPEN: &[&str] = &[
        "mit",
        "apache",
        "gpl",
        "lgpl",
        "agpl",
        "mpl",
        "bsd",
        "0bsd",
        "isc",
        "unlicense",
        "cc0",
        "zlib",
        "epl",
        "eupl",
        "artistic",
        "bsl",
        "wtfpl",
        "osl",
        "cddl",
        "ms-pl",
        "ncsa",
        "bluo",
        "upl",
        "postgresql",
    ];
    // BUSL looks like BSL and is not open source; "arr" is "all rights reserved".
    Some(!l.starts_with("busl") && OPEN.iter().any(|o| l.starts_with(o)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(impact("Entity-Culling"), Some(Improves));
        assert_eq!(impact_of("some-shader", &["potato".into()]), Some(Low));
        assert_eq!(impact_of("x", &[]), None);
        assert_eq!(is_open_source("LGPL-3.0-only"), Some(true));
        assert_eq!(is_open_source("LicenseRef-All-Rights-Reserved"), Some(false));
        assert_eq!(is_open_source("custom"), None);
        assert!(IMPACT.windows(2).all(|w| w[0].0 < w[1].0), "keep the table sorted");
        assert!(INCOMPATIBLE.iter().all(|(a, b, _)| a != b));
    }
}
