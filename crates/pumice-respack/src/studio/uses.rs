//! Which blocks and items show a texture, so that it can be seen in place while it is painted.

use parking_lot::Mutex;
use pumice_base::prelude::*;
use pumice_game::icons::{Archive, Files};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "StudioUseKind")]
pub enum UseKind {
    Item,
    Model,
}

/// Something that can be drawn with `/studio/<draft>/<kind>/<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[schemars(rename = "StudioUse")]
pub struct Use {
    pub kind: UseKind,
    /// `minecraft/furnace` for items, `minecraft/block/furnace_on` for models.
    pub id: String,
}

/// Models by the texture they name.
type Index = HashMap<String, Vec<String>>;

#[derive(Default)]
struct Last(Mutex<Option<(PathBuf, Arc<Index>)>>);

fn index(ctx: &Ctx, jar: &Archive) -> Arc<Index> {
    let last = ctx.ext::<Last>();
    let mut last = last.0.lock();
    if let Some((_, i)) = last.as_ref().filter(|(p, _)| *p == jar.path) {
        return i.clone();
    }
    let mut out = Index::new();
    for name in jar.names() {
        let Some(id) = name.strip_prefix("assets/minecraft/models/").and_then(|n| n.strip_suffix(".json")) else { continue };
        let Some(v) = jar.read(&name).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        for t in v.get("textures").and_then(Value::as_object).into_iter().flat_map(|t| t.values()) {
            let Some(t) = t.as_str().or_else(|| t.get("sprite").and_then(Value::as_str)).filter(|t| !t.starts_with('#')) else { continue };
            out.entry(t.strip_prefix("minecraft:").unwrap_or(t).to_string()).or_default().push(id.to_string());
        }
    }
    let out = Arc::new(out);
    *last = Some((jar.path.clone(), out.clone()));
    out
}

/// Things made from the texture at `path`, the most fitting first.
pub fn of(ctx: &Ctx, jar: &Archive, path: &str) -> Vec<Use> {
    let Some(texture) = path.strip_prefix("assets/minecraft/textures/").and_then(|p| p.strip_suffix(".png")) else { return vec![] };
    let item = |name: &str| Use { kind: UseKind::Item, id: format!("minecraft/{name}") };
    if let Some(name) = by_code(texture) {
        return vec![item(&name)];
    }
    let own = texture.rsplit('/').next().unwrap_or(texture);
    let index = index(ctx, jar);
    let mut models: Vec<&String> = index.get(texture).into_iter().flatten().collect();
    // `furnace_front` belongs to `furnace`: the longest shared beginning wins, then the shortest name.
    let shared = |m: &str| m.rsplit('/').next().unwrap_or(m).bytes().zip(own.bytes()).take_while(|(a, b)| a == b).count();
    models.sort_by_key(|m| (std::cmp::Reverse(shared(m)), m.len(), m.to_string()));
    let names: HashSet<String> = jar
        .names()
        .into_iter()
        .filter(|n| n.starts_with("assets/minecraft/items/") || n.starts_with("assets/minecraft/models/item/"))
        .collect();
    let is_item = |n: &str| ["items", "models/item"].iter().any(|d| names.contains(&format!("assets/minecraft/{d}/{n}.json")));
    let mut out: Vec<Use> = Vec::new();
    for m in models {
        let name = m.rsplit('/').next().unwrap_or(m);
        let base =
            ["_inventory", "_top", "_bottom", "_side", "_post", "_on", "_off", "0", "_stage0"].iter().find_map(|s| name.strip_suffix(s));
        let known = [Some(name), base].into_iter().flatten().find(|n| is_item(n));
        let one = known.map(item).unwrap_or_else(|| Use { kind: UseKind::Model, id: format!("minecraft/{m}") });
        if !out.contains(&one) {
            out.push(one);
        }
        if out.len() == 12 {
            break;
        }
    }
    out
}

/// Textures of things whose shape is in the code of the game.
fn by_code(texture: &str) -> Option<String> {
    let rest = texture.strip_prefix("entity/")?;
    let (folder, name) = rest.rsplit_once('/').unwrap_or(("", rest));
    Some(match (folder, name) {
        ("chest", "normal") => "chest".into(),
        ("chest", "trapped") => "trapped_chest".into(),
        ("chest", "ender") => "ender_chest".into(),
        ("chest", "copper") => "copper_chest".into(),
        ("bed", color) => format!("{color}_bed"),
        ("shulker", "shulker") => "shulker_box".into(),
        ("shulker", s) => format!("{}_shulker_box", s.strip_prefix("shulker_")?),
        ("creeper", "creeper") => "creeper_head".into(),
        ("zombie", "zombie") => "zombie_head".into(),
        ("skeleton", "skeleton") => "skeleton_skull".into(),
        ("skeleton", "wither_skeleton") => "wither_skeleton_skull".into(),
        ("piglin", "piglin") => "piglin_head".into(),
        ("enderdragon", "dragon") => "dragon_head".into(),
        ("player/wide", "steve") => "player_head".into(),
        ("conduit", "base") => "conduit".into(),
        ("decorated_pot", "decorated_pot_side" | "decorated_pot_base") => "decorated_pot".into(),
        ("shield" | "", "shield_base_nopattern") => "shield".into(),
        ("banner" | "", "banner_base") => "white_banner".into(),
        _ => return None,
    })
}
