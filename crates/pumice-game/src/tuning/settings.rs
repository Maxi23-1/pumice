//! Suggestions for the game's own settings, from what the computer can do.
//!
//! Nothing here runs on its own: the user sees each change with its reason and picks the ones to
//! apply. Only those keys of `options.txt` are edited.

use super::hardware::{Hardware, Tier};
use super::options::{self, Options};
use super::profiles;
use crate::{launch, meta};
use pumice_base::{hooks, prelude::*, zipx};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Gain {
    /// More frames per second or fewer stutters.
    Speed,
    /// Looks better, and this computer can take it.
    Quality,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Suggestion {
    /// Key in `options.txt`.
    pub key: String,
    pub title: Text,
    /// As written in the file. `null` when the game has not saved it yet.
    pub current: Option<String>,
    pub suggested: String,
    pub gain: Gain,
    pub why: Text,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct GameSettings {
    pub tier: Tier,
    pub hardware: Hardware,
    /// Empty when the settings already fit.
    pub suggestions: Vec<Suggestion>,
}

// Days on which the format of a key changed, for instances that have no options.txt yet.
const V1_3: &str = "2012-08-01";
const V1_7: &str = "2013-10-22";
const V1_8: &str = "2014-09-02";
const V1_13: &str = "2018-07-18";
const V1_16: &str = "2020-06-23";
const V1_18: &str = "2021-11-30";
const V1_21_11: &str = "2025-12-09";

struct Builder<'a> {
    now: &'a Options,
    released_ms: i64,
    out: Vec<Suggestion>,
}

impl Builder<'_> {
    /// Whether this version knows the key. The file says it best; without one, the date does.
    fn knows(&self, key: &str, since: &str, until: Option<&str>) -> bool {
        if !self.now.is_empty() {
            return self.now.get(key).is_some();
        }
        let at = |day: &str| meta::parse_time(&format!("{day}T00:00:00Z")).unwrap_or(i64::MAX);
        self.released_ms >= at(since) && until.is_none_or(|u| self.released_ms < at(u))
    }

    fn push(&mut self, key: &str, title: Text, suggested: impl ToString, gain: Gain, why: Text) {
        let current = self.now.get(key).map(str::to_string);
        // Newer versions put quotes around words. Keep the style of the file.
        let quoted = current.as_deref().is_some_and(|c| c.starts_with('"'));
        let suggested = if quoted { format!("\"{}\"", suggested.to_string()) } else { suggested.to_string() };
        if current.as_deref() != Some(&suggested) {
            self.out.push(Suggestion { key: key.into(), title, current, suggested, gain, why });
        }
    }

    /// The value now, or the one the game would start with.
    fn number(&self, key: &str, default: f64) -> f64 {
        self.now.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
    }

    fn is(&self, key: &str, values: &[&str], default: bool) -> bool {
        self.now.get(key).map_or(default, |v| values.contains(&v.trim_matches('"')))
    }
}

/// Compare the options with what suits the computer. `released_ms` is the date of the game version.
pub fn suggest(now: &Options, tier: Tier, released_ms: i64) -> Vec<Suggestion> {
    let mut b = Builder { now, released_ms, out: vec![] };
    let by_tier = |v: [f64; 4]| v[tier as usize];
    const NO_LIMIT: f64 = f64::MAX;

    if b.knows("renderDistance", V1_7, None) {
        let title = text!("tuning.game.renderDistance", "Render distance");
        let (max, current) = (by_tier([6.0, 8.0, 12.0, NO_LIMIT]), b.number("renderDistance", 12.0));
        if current > max {
            let why = text!(
                "tuning.game.renderDistance.less",
                "Has the largest effect of all settings. {n} chunks suit this computer better.",
                n = max as u32
            );
            b.push("renderDistance", title, max as u32, Gain::Speed, why);
        } else if tier == Tier::High && current < 16.0 {
            b.push(
                "renderDistance",
                title,
                16,
                Gain::Quality,
                text!(
                    "tuning.game.renderDistance.more",
                    "This computer can show more of the world. Lower it again if the frame rate drops with your mods."
                ),
            );
        }
    } else if b.knows("viewDistance", "2010-01-01", Some(V1_7)) {
        // Old versions count the other way round: 0 is far, 3 is tiny.
        let min = by_tier([2.0, 1.0, 0.0, 0.0]);
        if b.number("viewDistance", 0.0) < min {
            b.push(
                "viewDistance",
                text!("tuning.game.renderDistance", "Render distance"),
                min as u32,
                Gain::Speed,
                text!("tuning.game.viewDistance.less", "Has the largest effect of all settings."),
            );
        }
    }
    let max = by_tier([5.0, 6.0, 8.0, NO_LIMIT]);
    if b.knows("simulationDistance", V1_18, None) && b.number("simulationDistance", 12.0) > max {
        b.push(
            "simulationDistance",
            text!("tuning.game.simulationDistance", "Simulation distance"),
            max as u32,
            Gain::Speed,
            text!(
                "tuning.game.simulationDistance.less",
                "Mobs, crops and redstone far away take processor time. This only matters in your own worlds."
            ),
        );
    }
    if tier <= Tier::Low {
        let title = text!("tuning.game.graphics", "Graphics");
        let why = text!("tuning.game.graphics.fast", "Fast graphics draw leaves and weather in a cheaper way.");
        if b.knows("cutoutLeaves", V1_21_11, None) && b.is("cutoutLeaves", &["true"], true) {
            b.push(
                "cutoutLeaves",
                text!("tuning.game.leaves", "See-through leaves"),
                false,
                Gain::Speed,
                text!("tuning.game.leaves.off", "Forests get much cheaper to draw when leaves are solid."),
            );
        }
        if b.knows("graphicsMode", V1_16, Some(V1_21_11)) && b.number("graphicsMode", 1.0) > 0.0 {
            b.push("graphicsMode", title, 0, Gain::Speed, why);
        } else if b.knows("fancyGraphics", "2010-01-01", Some(V1_16)) && b.is("fancyGraphics", &["true"], true) {
            b.push("fancyGraphics", title, false, Gain::Speed, why);
        }
        if b.knows("entityShadows", V1_8, None) && b.is("entityShadows", &["true"], true) {
            b.push(
                "entityShadows",
                text!("tuning.game.entityShadows", "Entity shadows"),
                false,
                Gain::Speed,
                text!("tuning.game.entityShadows.off", "Helps where there are many animals or mobs."),
            );
        }
        // Not suggested without a file: the way this one is written changed several times.
        if now.get("renderClouds").is_some() {
            let (on, value) = if tier == Tier::VeryLow {
                (b.is("renderClouds", &["true", "fast"], true), "false")
            } else {
                (b.is("renderClouds", &["true"], true), "fast")
            };
            if on {
                b.push(
                    "renderClouds",
                    text!("tuning.game.clouds", "Clouds"),
                    value,
                    Gain::Speed,
                    text!("tuning.game.clouds.less", "Flat clouds, or none, are cheaper to draw."),
                );
            }
        }
    }
    if tier <= Tier::Medium && now.get("improvedTransparency").is_some() && b.is("improvedTransparency", &["true"], false) {
        b.push(
            "improvedTransparency",
            text!("tuning.game.transparency", "Improved transparency"),
            false,
            Gain::Speed,
            text!("tuning.game.transparency.off", "Draws the picture in several layers, which is heavy for this graphics card."),
        );
    }
    let min = by_tier([2.0, 1.0, 0.0, 0.0]);
    if b.knows("particles", V1_3, None) && b.number("particles", 0.0) < min {
        b.push(
            "particles",
            text!("tuning.game.particles", "Particles"),
            min as u32,
            Gain::Speed,
            text!("tuning.game.particles.less", "Prevents drops in fights, rain and farms."),
        );
    }
    let max = by_tier([0.0, 1.0, 2.0, NO_LIMIT]);
    if b.knows("biomeBlendRadius", V1_13, None) && b.number("biomeBlendRadius", 2.0) > max {
        b.push(
            "biomeBlendRadius",
            text!("tuning.game.biomeBlend", "Biome blend"),
            max as u32,
            Gain::Speed,
            text!("tuning.game.biomeBlend.less", "New areas appear faster. Colours change more sharply between biomes."),
        );
    }
    let max = by_tier([0.5, 0.75, 1.0, NO_LIMIT]);
    if b.knows("entityDistanceScaling", V1_16, None) && b.number("entityDistanceScaling", 1.0) > max {
        b.push(
            "entityDistanceScaling",
            text!("tuning.game.entityDistance", "Entity distance"),
            format!("{max:?}"),
            Gain::Speed,
            text!("tuning.game.entityDistance.less", "Mobs and items far away are not drawn."),
        );
    }
    // 1.8 came with this off. It is faster on everything made since 2008.
    if now.get("useVbo").is_some() && b.is("useVbo", &["false"], false) {
        b.push(
            "useVbo",
            text!("tuning.game.vbo", "VBOs"),
            true,
            Gain::Speed,
            text!("tuning.game.vbo.on", "Keeps the world in the memory of the graphics card instead of sending it for each frame."),
        );
    }
    b.out
}

async fn released(ctx: &Ctx, inst: &Instance) -> Result<i64> {
    Ok(match crate::install::load_plan(ctx, &inst.id).await? {
        Some(p) => p.released_ms,
        None => meta::manifest(ctx).await?.resolve(&inst.mc_version)?.released_ms(),
    })
}

async fn preview(ctx: &Ctx, inst: &Instance) -> Result<GameSettings> {
    let released_ms = released(ctx, inst).await?;
    let file = options::path(ctx, &inst.id);
    fsx::blocking(move || {
        let hardware = Hardware::read(true);
        let tier = hardware.tier();
        Ok(GameSettings { suggestions: suggest(&Options::load(&file)?, tier, released_ms), tier, hardware })
    })
    .await
}

/// Change exactly these keys.
fn write(ctx: &Ctx, inst: &Instance, values: &BTreeMap<String, String>) -> Result<()> {
    // Values that a profile left behind would be mistaken for the user's own.
    profiles::restore(ctx, &inst.id)?;
    let file = options::path(ctx, &inst.id);
    let mut o = Options::load(&file)?;
    if o.is_empty()
        && let Some(v) = data_version(ctx, inst)
    {
        // Without its own number the game takes the file for an ancient one and converts it.
        o.set("version", Some(&v.to_string()));
    }
    for (k, v) in values {
        o.set(k, Some(v));
    }
    // The name of a preset is only right while all of its values are.
    if o.get("graphicsPreset").is_some() {
        o.set("graphicsPreset", Some("\"custom\""));
    }
    o.save(&file)
}

/// Number of the save format, which the game's file states since 1.14.
fn data_version(ctx: &Ctx, inst: &Instance) -> Option<i64> {
    let jar = meta::version_dir(ctx, &inst.mc_version).ok()?.join(format!("{}.jar", inst.mc_version));
    let v: Value = zipx::read_json(&mut zipx::open(&jar).ok()?, "version.json").ok()??;
    v.get("world_version")?.as_i64()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ApplyParams {
    pub instance: String,
    /// Keys and values to write, normally `key` and `suggested` of the chosen suggestions.
    pub values: BTreeMap<String, String>,
}

pub fn register(r: &mut Registry) {
    r.add(
        "tuning.gameSettings",
        Scope::InstancesRead,
        "Suggest changes to the in-game settings that suit this computer. Changes nothing.",
        |ctx, p: crate::InstanceParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            preview(&ctx, &inst).await
        },
    );
    r.add(
        "tuning.applyGameSettings",
        Scope::InstancesWrite,
        "Write the chosen in-game settings to options.txt. Every other line stays as it is.",
        |ctx, p: ApplyParams| async move {
            let inst = ctx.instances.find(&p.instance)?;
            for (k, v) in &p.values {
                options::check(k, v)?;
            }
            // The game writes the whole file when it closes, which would undo the change.
            if launch::is_running(&ctx, &inst.id) {
                return Err(
                    Error::conflict(format!("{} is running", inst.name)).hint("Close the game first, or change the settings in the game.")
                );
            }
            if !p.values.is_empty() {
                hooks::before_change(&ctx, &inst.id, text!("tuning.reason.applySettings", "Before changing the game settings")).await;
                let (c, i) = (ctx.clone(), inst.clone());
                fsx::blocking(move || write(&c, &i, &p.values)).await?;
            }
            preview(&ctx, &inst).await
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODERN: i64 = 1_790_000_000_000;

    fn find<'a>(l: &'a [Suggestion], key: &str) -> Option<&'a str> {
        l.iter().find(|s| s.key == key).map(|s| s.suggested.as_str())
    }

    #[test]
    fn follows_the_computer() {
        let o = Options::parse(
            "version:5141\ncutoutLeaves:true\nentityDistanceScaling:1.0\nentityShadows:true\nrenderClouds:\"true\"\nrenderDistance:16\nsimulationDistance:12\nparticles:0\nbiomeBlendRadius:2\ngraphicsPreset:\"fancy\"\n",
        );
        assert_eq!(suggest(&o, Tier::High, MODERN), []);
        let low = suggest(&o, Tier::Low, MODERN);
        assert_eq!(find(&low, "renderDistance"), Some("8"));
        assert_eq!(find(&low, "renderClouds"), Some("\"fast\""));
        assert_eq!(find(&low, "entityDistanceScaling"), Some("0.75"));
        assert!(find(&low, "graphicsMode").is_none() && find(&low, "useVbo").is_none(), "keys of other versions");
        assert!(low.iter().all(|s| s.gain == Gain::Speed));
        // Applying everything leaves nothing to say, for every class of computer.
        for tier in [Tier::VeryLow, Tier::Low, Tier::Medium, Tier::High] {
            let mut o = o.clone();
            for s in suggest(&o, tier, MODERN) {
                o.set(&s.key, Some(&s.suggested));
            }
            assert_eq!(suggest(&o, tier, MODERN), [], "{tier:?}");
        }
        // Someone who already plays with less keeps it.
        let modest = Options::parse("renderDistance:4\nparticles:2\n");
        assert_eq!(suggest(&modest, Tier::Low, MODERN), []);
    }

    #[test]
    fn old_versions_have_other_keys() {
        let day = |d: &str| meta::parse_time(&format!("{d}T12:00:00Z")).unwrap();
        let keys = |d: &str| suggest(&Options::default(), Tier::VeryLow, day(d)).into_iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys("2011-07-08"), ["viewDistance", "fancyGraphics"]);
        let k = keys("2017-09-18");
        assert!(k.contains(&"renderDistance".into()) && k.contains(&"fancyGraphics".into()) && !k.contains(&"simulationDistance".into()));
        let k = keys("2024-08-08");
        assert!(k.contains(&"graphicsMode".into()) && !k.contains(&"cutoutLeaves".into()));
        assert!(keys("2026-10-01").contains(&"cutoutLeaves".into()));
        let vbo = Options::parse("useVbo:false\n");
        assert_eq!(find(&suggest(&vbo, Tier::High, day("2015-12-09")), "useVbo"), Some("true"));
    }

    #[tokio::test]
    async fn writes_only_the_chosen_keys() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        let inst = ctx.instances.create(Instance::new("a".into(), "A".into(), "26.4.1".into(), None)).unwrap();
        let text = "version:5141\nfov:0.0\nrenderDistance:16\nkey_key.jump:key.keyboard.space\ngraphicsPreset:\"fancy\"\n";
        let file = options::path(&ctx, "a");
        std::fs::write(&file, text).unwrap();
        write(&ctx, &inst, &[("renderDistance".into(), "8".into())].into()).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text.replace(":16", ":8").replace("fancy", "custom"));
    }
}
