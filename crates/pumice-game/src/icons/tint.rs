//! Colours the game adds to grey textures: leaves, grass, potions, leather and spawn eggs.

use super::model::{Item, Scene, split};
use pumice_base::prelude::*;

const WHITE: [u8; 3] = [255; 3];
/// Leaves of oak, jungle, acacia and dark oak, and vines, as items.
const LEAVES: u32 = 0x48_B518;

const fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// The colour of a dye on cloth.
pub fn dye(name: &str) -> [u8; 3] {
    rgb(match name {
        "orange" => 0xF9_801D,
        "magenta" => 0xC7_4EBD,
        "light_blue" => 0x3A_B3DA,
        "yellow" => 0xFE_D83D,
        "lime" => 0x80_C71F,
        "pink" => 0xF3_8BAA,
        "gray" => 0x47_4F52,
        "light_gray" | "silver" => 0x9D_9D97,
        "cyan" => 0x16_9C9C,
        "purple" => 0x89_32B8,
        "blue" => 0x3C_44AA,
        "brown" => 0x83_5432,
        "green" => 0x5E_7C16,
        "red" => 0xB0_2E26,
        "black" => 0x1D_1D21,
        _ => 0xF9_FFFE,
    })
}

/// A potion by its name. `None` for water and those without an effect.
fn potion(name: &str) -> Option<u32> {
    let name = split(name).1;
    let name = name.strip_prefix("long_").or_else(|| name.strip_prefix("strong_")).unwrap_or(name);
    Some(match name {
        "swiftness" => 0x33_EBFF,
        "slowness" => 0x8B_AFE0,
        "strength" => 0xFF_C700,
        "healing" => 0xF8_2423,
        "harming" => 0xA9_656A,
        "leaping" => 0xFD_FF84,
        "regeneration" => 0xCD_5CAB,
        "fire_resistance" => 0xFF_9900,
        "water_breathing" => 0x98_DAC0,
        "invisibility" => 0xF6_F6F6,
        "night_vision" => 0xC2_FF66,
        "weakness" => 0x48_4D48,
        "poison" => 0x87_A363,
        "turtle_master" => 0x8D_82E6,
        "slow_falling" => 0xF3_CFB9,
        "luck" => 0x59_C106,
        "infested" => 0x8C_9B8C,
        "oozing" => 0x99_FFA3,
        "weaving" => 0x78_695A,
        "wind_charged" => 0xBD_C9FF,
        _ => return None,
    })
}
const WATER: u32 = 0x38_5DC6;

/// Grass in a mild climate, as items show it. Taken from the colour map of the game, so that a
/// resource pack can change it.
fn grass(s: &Scene, temperature: f64, downfall: f64) -> [u8; 3] {
    let Some(map) = s.texture("colormap/grass") else { return rgb(0x7C_BD6B) };
    let t = temperature.clamp(0.0, 1.0);
    let place = |v: f64, size: u32| (((1.0 - v) * f64::from(size - 1)) as u32).min(size - 1);
    let p = map.get_pixel(place(t, map.width()), place(downfall.clamp(0.0, 1.0) * t, map.height()));
    [p.0[0], p.0[1], p.0[2]]
}

fn number(v: &Value) -> Option<[u8; 3]> {
    if let Some(n) = v.as_i64() {
        return Some(rgb(n as u32));
    }
    let a = v.as_array()?;
    let c = |i: usize| a.get(i).and_then(Value::as_f64).map(|f| (f * 255.0).round().clamp(0.0, 255.0) as u8);
    Some([c(0)?, c(1)?, c(2)?])
}

/// One of the `tints` of an item definition.
pub fn of_definition(s: &Scene, v: &Value, item: &Item) -> [u8; 3] {
    let default = v.get("default").and_then(number).unwrap_or(WHITE);
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.5);
    match v.get("type").and_then(Value::as_str).map_or("", |t| split(t).1) {
        "constant" => v.get("value").and_then(number).unwrap_or(WHITE),
        "dye" => item.color.map_or(default, rgb),
        "grass" => grass(s, n("temperature"), n("downfall")),
        "potion" => item.potion.as_deref().and_then(potion).map_or(default, rgb),
        _ => default,
    }
}

/// Before 1.21.4 these colours were part of the code.
pub fn of_old_item(s: &Scene, name: &str, item: &Item) -> Vec<[u8; 3]> {
    if item.namespace != "minecraft" {
        return vec![];
    }
    if let Some(mob) = name.strip_suffix("_spawn_egg") {
        return egg(mob).map(|(a, b)| vec![rgb(a), rgb(b)]).unwrap_or_default();
    }
    match name {
        "birch_leaves" => vec![rgb(0x80_A755)],
        "spruce_leaves" => vec![rgb(0x61_9961)],
        "mangrove_leaves" => vec![rgb(0x92_C648)],
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "vine" => vec![rgb(LEAVES)],
        "lily_pad" | "waterlily" => vec![rgb(0x71_C35C)],
        "grass_block" | "grass" | "short_grass" | "tall_grass" | "double_grass" | "fern" | "large_fern" | "double_fern" => {
            // The block tints index 0, and plants made of flat layers do as well.
            vec![grass(s, 0.5, 1.0)]
        }
        "potion" | "splash_potion" | "lingering_potion" | "bottle_drinkable" | "bottle_splash" | "bottle_lingering" => {
            vec![rgb(item.potion.as_deref().and_then(potion).unwrap_or(WATER))]
        }
        "tipped_arrow" => vec![rgb(item.potion.as_deref().and_then(potion).unwrap_or(WATER))],
        "leather_helmet" | "leather_chestplate" | "leather_leggings" | "leather_boots" | "leather_horse_armor" => {
            vec![rgb(item.color.unwrap_or(0xA0_6540))]
        }
        "filled_map" => vec![WHITE, rgb(0x46_402E)],
        "firework_star" | "firework_charge" => vec![WHITE, rgb(0x8A_8A8A)],
        _ => vec![],
    }
}

/// Shell and spots of a spawn egg. Since 1.21.5 each has a texture of its own.
fn egg(mob: &str) -> Option<(u32, u32)> {
    let all = "allay:00DAFF:00ADFF armadillo:AD716D:824848 axolotl:FBC1E3:A62D74 bat:4C3E30:0F0F0F bee:EDC343:43241B blaze:F6B201:FFF87E \
        bogged:8A9C72:314D1B breeze:AF94DF:9166DF camel:FCC369:CB9337 cat:EFC88E:957256 cave_spider:0C424E:A80E0E chicken:A1A1A1:FF0000 \
        cod:C1A76A:E5C48B cow:443626:A1A1A1 creeper:0DA70B:000000 dolphin:223B4D:F9F9F9 donkey:534539:867566 drowned:8FF1D7:799C65 \
        elder_guardian:CECCBA:747693 ender_dragon:1C1C1C:E079FA enderman:161616:000000 endermite:161616:6E6E6E evoker:959B9B:1E1C1A \
        fox:D5B69F:CC6920 frog:D07444:FFC77C ghast:F9F9F9:BCBCBC glow_squid:095656:85F1BC goat:A5947C:55493E guardian:5A8272:F17D30 \
        hoglin:C66E55:5F6464 horse:C09E7D:EEE500 husk:797061:E6CC94 iron_golem:DBCDC1:74A332 llama:C09E7D:995F40 magma_cube:340000:FCFC00 \
        mooshroom:A00F10:B7B7B7 mule:1B0200:51331D ocelot:EFDE7D:564434 panda:E7E7E7:1B1B22 parrot:0DA70B:FF0000 phantom:43518A:88FF00 \
        pig:F0A5A2:DB635F piglin:995F40:F9F3A4 piglin_brute:592A10:F9F3A4 pillager:532F36:959B9B polar_bear:EEEEDE:D5D6CD \
        pufferfish:F6B201:37C3F2 rabbit:995F40:734831 ravager:757470:5B5049 salmon:A00F10:0E8474 sheep:E7E7E7:FFB5B5 shulker:946794:4D3852 \
        silverfish:6E6E6E:303030 skeleton:C1C1C1:494949 skeleton_horse:68684F:E5E5D8 slime:51A03E:7EBF6E sniffer:871E09:25AB70 \
        snow_golem:D9F2F2:81A4A4 spider:342D27:A80E0E squid:223B4D:708899 stray:617677:DDEAEA strider:9C3436:4D494D tadpole:6D533D:160A00 \
        trader_llama:EAA430:456296 tropical_fish:EF6915:FFF9EF turtle:E7E7E7:00AFAF vex:7A90A4:E8EDF1 villager:563C33:BD8B72 \
        vindicator:959B9B:275E61 wandering_trader:456296:EAA430 warden:0F4649:39D6E0 witch:340000:51A03E wither:141414:4D72A0 \
        wither_skeleton:141414:474D4D wolf:D7D3D3:CEAF96 zoglin:C66E55:E6E6E6 zombie:00AFAF:799C65 zombie_horse:315234:97C284 \
        zombie_villager:563C33:799C65 zombified_piglin:EA9393:4C7129";
    let mut parts = all.split_ascii_whitespace().find_map(|l| l.strip_prefix(mob)?.strip_prefix(':'))?.split(':');
    let mut hex = || u32::from_str_radix(parts.next()?, 16).ok();
    Some((hex()?, hex()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_by_name() {
        assert_eq!(egg("creeper"), Some((0x0D_A70B, 0)));
        assert_eq!(egg("zombie"), Some((0x00_AFAF, 0x79_9C65)));
        assert_eq!(egg("nothing"), None);
        assert_eq!(potion("minecraft:long_swiftness"), Some(0x33_EBFF));
        assert_eq!(potion("minecraft:water"), None);
        assert_eq!(number(&json!(-12_012_264)), Some(rgb(LEAVES)));
        assert_eq!(number(&json!([1.0, 0.0, 0.5])), Some([255, 0, 128]));
    }
}
