//! Graphics presets. The game has the same five in its own settings (`docs/graphics.md`). Here they can be
//! set before the first start, which matters on a slow computer.

use super::mods::{GRAPHICS, write_lines};
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HorizonPreset {
    Fastest,
    Fast,
    Balanced,
    Quality,
    Ultra,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonGraphics {
    /// `null` when the settings are the player's own mix.
    pub preset: Option<HorizonPreset>,
    /// Chunks.
    pub render_distance: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HorizonGraphicsParams {
    pub instance: String,
    pub preset: HorizonPreset,
}

const ALL: [HorizonPreset; 5] =
    [HorizonPreset::Fastest, HorizonPreset::Fast, HorizonPreset::Balanced, HorizonPreset::Quality, HorizonPreset::Ultra];

/// Keys of `options.txt`, which are the ones of the Java Edition, in the order of [`ALL`].
const TABLE: [(&str, [&str; 5]); 10] = [
    ("renderDistance", ["6", "8", "12", "16", "24"]),
    ("simulationDistance", ["5", "6", "8", "12", "12"]),
    ("renderClouds", ["\"false\"", "\"false\"", "\"fast\"", "\"true\"", "\"true\""]),
    ("particles", ["2", "2", "1", "0", "0"]),
    ("entityShadows", ["false", "false", "true", "true", "true"]),
    ("biomeBlendRadius", ["0", "0", "1", "2", "3"]),
    ("mipmapLevels", ["0", "0", "2", "4", "4"]),
    ("entityDistanceScaling", ["0.5", "0.5", "0.75", "1.0", "1.5"]),
    ("cutoutLeaves", ["false", "false", "true", "true", "true"]),
    ("weatherRadius", ["3", "3", "5", "10", "10"]),
];
/// Keys of its own, in `horizon-graphics.txt`.
const OWN: [(&str, [&str; 5]); 3] = [
    ("lodDistance", ["0", "0", "0", "64", "128"]),
    ("opaqueIce", ["true", "false", "false", "false", "false"]),
    ("ditherCutoutMips", ["false", "false", "false", "false", "true"]),
];

fn file(ctx: &Ctx, inst: &Instance, name: &str) -> PathBuf {
    ctx.paths.game_dir(&inst.id).join(name)
}

pub(super) fn get(ctx: &Ctx, inst: &Instance) -> Result<HorizonGraphics> {
    // No key is in both files.
    let text = ["options.txt", GRAPHICS].map(|f| std::fs::read_to_string(file(ctx, inst, f)).unwrap_or_default()).join("\n");
    let value = |key: &str| text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim()));
    let same = |a: &str, b: &str| a == b || a.parse::<f64>().is_ok_and(|a| b.parse::<f64>().is_ok_and(|b| (a - b).abs() < 1e-6));
    let preset =
        (0..ALL.len()).find(|n| TABLE.iter().chain(&OWN).all(|(k, v)| value(k).is_some_and(|now| same(now, v[*n])))).map(|n| ALL[n]);
    Ok(HorizonGraphics { preset, render_distance: value("renderDistance").and_then(|v| v.parse().ok()) })
}

pub(super) fn set(ctx: &Ctx, inst: &Instance, preset: HorizonPreset) -> Result<HorizonGraphics> {
    let n = ALL.iter().position(|p| *p == preset).unwrap_or(2);
    for (name, table) in [("options.txt", &TABLE[..]), (GRAPHICS, &OWN[..])] {
        let lines: Vec<_> = table.iter().map(|(k, v)| (k.to_string(), v[n].to_string())).collect();
        write_lines(&file(ctx, inst, name), &lines)?;
    }
    get(ctx, inst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_is_recognised_until_something_changes() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let i = ctx.instances.create(Instance::new("h".into(), "H".into(), "26.4.1".into(), None)).unwrap();
        assert_eq!(get(&ctx, &i).unwrap().preset, None);
        for p in ALL {
            assert_eq!(set(&ctx, &i, p).unwrap().preset, Some(p));
        }
        write_lines(&file(&ctx, &i, "options.txt"), &[("renderDistance".into(), "31".into())]).unwrap();
        let g = get(&ctx, &i).unwrap();
        assert_eq!((g.preset, g.render_distance), (None, Some(31)));
    }
}
