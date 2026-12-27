//! Items of worlds older than 1.13: numbers instead of names, and one name for many things.

use super::model::Item;

/// In the order of the second number of wool. Dyes count the other way round.
const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];
const WOODS: [&str; 6] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];

/// Blocks from number 1 on. `-` was never an item.
const BLOCKS: &str = "stone grass dirt cobblestone planks sapling bedrock water water lava lava sand gravel gold_ore iron_ore coal_ore log \
    leaves sponge glass lapis_ore lapis_block dispenser sandstone noteblock bed golden_rail detector_rail sticky_piston web tallgrass \
    deadbush piston - wool - yellow_flower red_flower brown_mushroom red_mushroom gold_block iron_block double_stone_slab stone_slab \
    brick_block tnt bookshelf mossy_cobblestone obsidian torch fire mob_spawner oak_stairs chest redstone diamond_ore diamond_block \
    crafting_table wheat farmland furnace furnace sign wooden_door ladder rail stone_stairs sign lever stone_pressure_plate iron_door \
    wooden_pressure_plate redstone_ore redstone_ore redstone_torch redstone_torch stone_button snow_layer ice snow cactus clay reeds \
    jukebox fence pumpkin netherrack soul_sand glowstone portal lit_pumpkin cake repeater repeater stained_glass trapdoor monster_egg \
    stonebrick brown_mushroom_block red_mushroom_block iron_bars glass_pane melon_block pumpkin_seeds melon_seeds vine fence_gate \
    brick_stairs stone_brick_stairs mycelium waterlily nether_brick nether_brick_fence nether_brick_stairs nether_wart enchanting_table \
    brewing_stand cauldron end_portal end_portal_frame end_stone dragon_egg redstone_lamp redstone_lamp double_wooden_slab wooden_slab \
    cocoa sandstone_stairs emerald_ore ender_chest tripwire_hook string emerald_block spruce_stairs birch_stairs jungle_stairs \
    command_block beacon cobblestone_wall flower_pot carrot potato wooden_button skull anvil trapped_chest light_weighted_pressure_plate \
    heavy_weighted_pressure_plate comparator comparator daylight_detector redstone_block quartz_ore hopper quartz_block quartz_stairs \
    activator_rail dropper stained_hardened_clay stained_glass_pane leaves2 log2 acacia_stairs dark_oak_stairs slime barrier iron_trapdoor \
    prismarine sea_lantern hay_block carpet hardened_clay coal_block packed_ice double_plant banner banner daylight_detector red_sandstone \
    red_sandstone_stairs double_stone_slab2 stone_slab2 spruce_fence_gate birch_fence_gate jungle_fence_gate dark_oak_fence_gate \
    acacia_fence_gate spruce_fence birch_fence jungle_fence dark_oak_fence acacia_fence spruce_door birch_door jungle_door acacia_door \
    dark_oak_door end_rod chorus_plant chorus_flower purpur_block purpur_pillar purpur_stairs purpur_slab purpur_slab end_bricks beetroots \
    grass_path end_gateway repeating_command_block chain_command_block frosted_ice magma nether_wart_block red_nether_brick bone_block \
    structure_void observer white_shulker_box orange_shulker_box magenta_shulker_box light_blue_shulker_box yellow_shulker_box \
    lime_shulker_box pink_shulker_box gray_shulker_box silver_shulker_box cyan_shulker_box purple_shulker_box blue_shulker_box \
    brown_shulker_box green_shulker_box red_shulker_box black_shulker_box white_glazed_terracotta orange_glazed_terracotta \
    magenta_glazed_terracotta light_blue_glazed_terracotta yellow_glazed_terracotta lime_glazed_terracotta pink_glazed_terracotta \
    gray_glazed_terracotta silver_glazed_terracotta cyan_glazed_terracotta purple_glazed_terracotta blue_glazed_terracotta \
    brown_glazed_terracotta green_glazed_terracotta red_glazed_terracotta black_glazed_terracotta concrete concrete_powder - - structure_block";

/// Items from number 256 on.
const ITEMS: &str = "iron_shovel iron_pickaxe iron_axe flint_and_steel apple bow arrow coal diamond iron_ingot gold_ingot iron_sword \
    wooden_sword wooden_shovel wooden_pickaxe wooden_axe stone_sword stone_shovel stone_pickaxe stone_axe diamond_sword diamond_shovel \
    diamond_pickaxe diamond_axe stick bowl mushroom_stew golden_sword golden_shovel golden_pickaxe golden_axe string feather gunpowder \
    wooden_hoe stone_hoe iron_hoe diamond_hoe golden_hoe wheat_seeds wheat bread leather_helmet leather_chestplate leather_leggings \
    leather_boots chainmail_helmet chainmail_chestplate chainmail_leggings chainmail_boots iron_helmet iron_chestplate iron_leggings \
    iron_boots diamond_helmet diamond_chestplate diamond_leggings diamond_boots golden_helmet golden_chestplate golden_leggings \
    golden_boots flint porkchop cooked_porkchop painting golden_apple sign wooden_door bucket water_bucket lava_bucket minecart saddle \
    iron_door redstone snowball boat leather milk_bucket brick clay_ball reeds paper book slime_ball chest_minecart furnace_minecart egg \
    compass fishing_rod clock glowstone_dust fish cooked_fish dye bone sugar cake bed repeater cookie filled_map shears melon \
    pumpkin_seeds melon_seeds beef cooked_beef chicken cooked_chicken rotten_flesh ender_pearl blaze_rod ghast_tear gold_nugget \
    nether_wart potion glass_bottle spider_eye fermented_spider_eye blaze_powder magma_cream brewing_stand cauldron ender_eye \
    speckled_melon spawn_egg experience_bottle fire_charge writable_book written_book emerald item_frame flower_pot carrot potato \
    baked_potato poisonous_potato map golden_carrot skull carrot_on_a_stick nether_star pumpkin_pie fireworks firework_charge \
    enchanted_book comparator netherbrick quartz tnt_minecart hopper_minecart prismarine_shard prismarine_crystals rabbit cooked_rabbit \
    rabbit_stew rabbit_foot rabbit_hide armor_stand iron_horse_armor golden_horse_armor diamond_horse_armor lead name_tag \
    command_block_minecart mutton cooked_mutton banner end_crystal spruce_door birch_door jungle_door acacia_door dark_oak_door \
    chorus_fruit chorus_fruit_popped beetroot beetroot_seeds beetroot_soup dragon_breath splash_potion spectral_arrow tipped_arrow \
    lingering_potion shield elytra spruce_boat birch_boat jungle_boat acacia_boat dark_oak_boat totem_of_undying shulker_shell - iron_nugget \
    knowledge_book";

/// Numbers of mobs, for spawn eggs.
const MOBS: &[(u32, &str)] = &[
    (4, "elder_guardian"),
    (5, "wither_skeleton"),
    (6, "stray"),
    (23, "husk"),
    (27, "zombie_villager"),
    (28, "skeleton_horse"),
    (29, "zombie_horse"),
    (31, "donkey"),
    (32, "mule"),
    (34, "evoker"),
    (35, "vex"),
    (36, "vindicator"),
    (50, "creeper"),
    (51, "skeleton"),
    (52, "spider"),
    (54, "zombie"),
    (55, "slime"),
    (56, "ghast"),
    (57, "zombified_piglin"),
    (58, "enderman"),
    (59, "cave_spider"),
    (60, "silverfish"),
    (61, "blaze"),
    (62, "magma_cube"),
    (65, "bat"),
    (66, "witch"),
    (67, "endermite"),
    (68, "guardian"),
    (69, "shulker"),
    (90, "pig"),
    (91, "sheep"),
    (92, "cow"),
    (93, "chicken"),
    (94, "squid"),
    (95, "wolf"),
    (96, "mooshroom"),
    (98, "ocelot"),
    (100, "horse"),
    (101, "rabbit"),
    (102, "polar_bear"),
    (103, "llama"),
    (105, "parrot"),
    (120, "villager"),
];

fn by_number(n: usize) -> Option<&'static str> {
    let name = match n {
        1..=255 => BLOCKS.split_ascii_whitespace().nth(n - 1)?,
        256..=2255 => ITEMS.split_ascii_whitespace().nth(n - 256)?,
        2256..=2267 => [
            "record_13",
            "record_cat",
            "record_blocks",
            "record_chirp",
            "record_far",
            "record_mall",
            "record_mellohi",
            "record_stal",
            "record_strad",
            "record_ward",
            "record_11",
            "record_wait",
        ][n - 2256],
        _ => return None,
    };
    (name != "-").then_some(name)
}

/// The potion of a number, from before 1.9.
pub fn potion(damage: u32) -> Option<&'static str> {
    Some(match damage & 15 {
        1 => "regeneration",
        2 => "swiftness",
        3 => "fire_resistance",
        4 => "poison",
        5 => "healing",
        6 => "night_vision",
        8 => "weakness",
        9 => "strength",
        10 => "slowness",
        11 => "leaping",
        12 => "harming",
        13 => "water_breathing",
        14 => "invisibility",
        _ => return None,
    })
}

/// The names under which files of any version may know this item, most exact first.
pub fn names(item: &Item) -> Vec<String> {
    let mut out = Vec::with_capacity(4);
    let mut add = |s: &str| {
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.to_string());
        }
    };
    if item.namespace != "minecraft" {
        add(&item.id);
        return out;
    }
    let numbered = item.id.parse().ok().map(by_number);
    let id = match numbered {
        Some(name) => name.unwrap_or_default(),
        None => &item.id,
    };
    let d = item.damage as usize;
    let of = |list: &[&'static str]| list.get(d).copied().unwrap_or(list[0]);
    let color = COLORS[d % 16];
    let own_color = |c: &str| c.replace("light_gray", "silver");
    match id {
        "stone" => add(of(&["stone", "granite", "polished_granite", "diorite", "polished_diorite", "andesite", "polished_andesite"])),
        "stone_granite" => add("granite"),
        "dirt" => add(of(&["dirt", "coarse_dirt", "podzol"])),
        "planks" => add(&format!("{}_planks", of(&WOODS))),
        "sapling" => add(&format!("{}_sapling", of(&WOODS))),
        "log" => add(&format!("{}_log", WOODS[d % 4])),
        "log2" => add(&format!("{}_log", WOODS[4 + d % 2])),
        "leaves" => add(&format!("{}_leaves", WOODS[d % 4])),
        "leaves2" => add(&format!("{}_leaves", WOODS[4 + d % 2])),
        "wooden_slab" | "double_wooden_slab" => add(&format!("{}_slab", WOODS[d % 8 % 6])),
        "sand" => add(of(&["sand", "red_sand"])),
        "sandstone" => add(of(&["sandstone", "chiseled_sandstone", "cut_sandstone", "smooth_sandstone"])),
        "red_sandstone" => add(of(&["red_sandstone", "chiseled_red_sandstone", "cut_red_sandstone", "smooth_red_sandstone"])),
        "sponge" => add(of(&["sponge", "wet_sponge"])),
        "tallgrass" => {
            add(if d == 2 { "fern" } else { "short_grass" });
            add(if d == 2 { "fern" } else { "tall_grass" });
        }
        "double_plant" => {
            add(of(&["sunflower", "lilac", "tall_grass", "large_fern", "rose_bush", "peony"]));
            add(of(&["sunflower", "syringa", "double_grass", "double_fern", "double_rose", "paeonia"]));
        }
        "yellow_flower" => add("dandelion"),
        "red_flower" => {
            add(of(&[
                "poppy",
                "blue_orchid",
                "allium",
                "azure_bluet",
                "red_tulip",
                "orange_tulip",
                "white_tulip",
                "pink_tulip",
                "oxeye_daisy",
            ]));
            add(of(&[
                "poppy",
                "blue_orchid",
                "allium",
                "houstonia",
                "red_tulip",
                "orange_tulip",
                "white_tulip",
                "pink_tulip",
                "oxeye_daisy",
            ]));
        }
        "wool" | "carpet" | "stained_glass" | "stained_glass_pane" | "concrete" | "concrete_powder" | "bed" => {
            // Numbered beds, from before 1.12, are all red.
            let color = if id == "bed" && d == 0 && !matches!(numbered, None) { "red" } else { color };
            add(&format!("{color}_{id}"));
            add(&format!("{}_{id}", own_color(color)));
        }
        "stained_hardened_clay" => {
            add(&format!("{color}_terracotta"));
            add(&format!("{}_stained_hardened_clay", own_color(color)));
        }
        "banner" => add(&format!("{}_banner", COLORS[15 - d % 16])),
        "dye" => {
            let c = COLORS[15 - d % 16];
            add(match d {
                0 => "ink_sac",
                3 => "cocoa_beans",
                4 => "lapis_lazuli",
                15 => "bone_meal",
                _ => "",
            });
            add(&format!("{c}_dye"));
            add(&format!("dye_{}", own_color(c)));
        }
        "stone_slab" | "double_stone_slab" => {
            let new = [
                "smooth_stone_slab",
                "sandstone_slab",
                "oak_slab",
                "cobblestone_slab",
                "brick_slab",
                "stone_brick_slab",
                "nether_brick_slab",
                "quartz_slab",
            ];
            add(new[d % 8]);
            add(if d % 8 == 0 { "stone_slab" } else { new[d % 8] });
        }
        "stone_slab2" | "double_stone_slab2" => add("red_sandstone_slab"),
        "monster_egg" => {
            let kinds = ["stone", "cobblestone", "stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks", "chiseled_stone_bricks"];
            add(&format!("infested_{}", of(&kinds)));
            add(of(&kinds));
        }
        "stonebrick" => {
            add(of(&["stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks", "chiseled_stone_bricks"]));
            add(of(&["stonebrick", "mossy_stonebrick", "cracked_stonebrick", "chiseled_stonebrick"]));
        }
        "cobblestone_wall" => add(of(&["cobblestone_wall", "mossy_cobblestone_wall"])),
        "quartz_block" => add(of(&["quartz_block", "chiseled_quartz_block", "quartz_pillar"])),
        "prismarine" => add(of(&["prismarine", "prismarine_bricks", "dark_prismarine"])),
        "anvil" => {
            add(["anvil", "chipped_anvil", "damaged_anvil"][(if d > 2 { d / 4 } else { d }) % 3]);
            add("anvil_intact");
        }
        "coal" => add(of(&["coal", "charcoal"])),
        "golden_apple" => add(of(&["golden_apple", "enchanted_golden_apple"])),
        "fish" => add(of(&["cod", "salmon", "tropical_fish", "pufferfish"])),
        "cooked_fish" => add(of(&["cooked_cod", "cooked_salmon"])),
        "skull" => {
            add(of(&["skeleton_skull", "wither_skeleton_skull", "zombie_head", "player_head", "creeper_head", "dragon_head"]));
            add(of(&["skull_skeleton", "skull_wither", "skull_zombie", "skull_char", "skull_creeper", "skull_dragon"]));
        }
        "spawn_egg" => {
            if let Some((_, mob)) = MOBS.iter().find(|(n, _)| *n == item.damage) {
                add(&format!("{mob}_spawn_egg"));
            }
        }
        "potion" => {
            if item.damage & 0x4000 != 0 {
                add("splash_potion");
                add("bottle_splash");
            }
            add("potion");
            add("bottle_drinkable");
        }
        "splash_potion" => add("bottle_splash"),
        "lingering_potion" => add("bottle_lingering"),
        "grass" => {
            // The name of the block until 1.13, and of the plant until 1.20.3.
            if numbered.is_some() {
                add("grass_block");
            }
            add("short_grass");
            add("grass_block");
        }
        _ => {}
    }
    let renamed = match id {
        "noteblock" => "note_block",
        "golden_rail" => "powered_rail",
        "web" => "cobweb",
        "deadbush" => "dead_bush",
        "brick_block" => "bricks",
        "mob_spawner" => "spawner",
        "stone_stairs" => "cobblestone_stairs",
        "wooden_door" => "oak_door",
        "sign" => "oak_sign",
        "wooden_pressure_plate" => "oak_pressure_plate",
        "wooden_button" => "oak_button",
        "snow_layer" => "snow",
        "snow" if numbered.is_some() => "snow_block",
        "reeds" => "sugar_cane",
        "fence" => "oak_fence",
        "fence_gate" => "oak_fence_gate",
        "trapdoor" => "oak_trapdoor",
        "lit_pumpkin" => "jack_o_lantern",
        "melon_block" => "melon",
        "melon" if numbered.is_some() => "melon_slice",
        "waterlily" => "lily_pad",
        "nether_brick" => "nether_bricks",
        "netherbrick" => "nether_brick",
        "quartz_ore" => "nether_quartz_ore",
        "slime" => "slime_block",
        "hardened_clay" => "terracotta",
        "end_bricks" => "end_stone_bricks",
        "grass_path" => "dirt_path",
        "magma" => "magma_block",
        "red_nether_brick" => "red_nether_bricks",
        "silver_shulker_box" => "light_gray_shulker_box",
        "silver_glazed_terracotta" => "light_gray_glazed_terracotta",
        "boat" => "oak_boat",
        "fireworks" => "firework_rocket",
        "firework_charge" => "firework_star",
        "speckled_melon" => "glistering_melon_slice",
        "chorus_fruit_popped" => "popped_chorus_fruit",
        "scute" => "turtle_scute",
        "chain" => "iron_chain",
        "zombie_pigman_spawn_egg" => "zombified_piglin_spawn_egg",
        _ => "",
    };
    add(renamed);
    if let Some(n) = id.strip_prefix("record_") {
        add(&format!("music_disc_{n}"));
    }
    add(id);
    out
}

/// File names of textures that differ from the name of the item in versions before 1.8.
pub fn textures(item: &Item) -> Vec<String> {
    let name = names(item).pop().unwrap_or_default();
    let color = COLORS[item.damage as usize % 16].replace("light_gray", "silver");
    let wood = |list: &[&str]| WOODS[item.damage as usize % list.len()].replace("dark_oak", "big_oak");
    let mut out = vec![];
    match name.as_str() {
        "wool" => out.push(format!("wool_colored_{color}")),
        "stained_hardened_clay" => out.push(format!("hardened_clay_stained_{color}")),
        "stained_glass" => out.push(format!("glass_{color}")),
        "dye" => out.push(format!("dye_powder_{}", COLORS[15 - item.damage as usize % 16].replace("light_gray", "silver"))),
        "planks" => out.push(format!("planks_{}", wood(&WOODS))),
        "sapling" => out.push(format!("sapling_{}", wood(&WOODS))),
        "log" => out.push(format!("log_{}", wood(&WOODS[..4]))),
        n => {
            // Tools were called `gold_sword` and `wood_sword`.
            for (new, old) in [("golden_", "gold_"), ("wooden_", "wood_")] {
                if let Some(rest) = n.strip_prefix(new) {
                    out.push(format!("{old}{rest}"));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(id: &str, damage: u32) -> String {
        names(&Item { namespace: "minecraft".into(), id: id.into(), damage, ..Default::default() }).remove(0)
    }

    #[test]
    fn numbers_become_names() {
        for (id, damage, want) in [
            ("1", 0, "stone"),
            ("1", 3, "diorite"),
            ("2", 0, "grass_block"),
            ("35", 14, "red_wool"),
            ("50", 0, "torch"),
            ("54", 0, "chest"),
            ("89", 0, "glowstone"),
            ("130", 0, "ender_chest"),
            ("145", 0, "anvil"),
            ("155", 0, "quartz_block"),
            ("173", 0, "coal_block"),
            ("198", 0, "end_rod"),
            ("218", 0, "observer"),
            ("219", 0, "white_shulker_box"),
            ("251", 1, "orange_concrete"),
            ("256", 0, "iron_shovel"),
            ("264", 0, "diamond"),
            ("276", 0, "diamond_sword"),
            ("310", 0, "diamond_helmet"),
            ("322", 1, "enchanted_golden_apple"),
            ("345", 0, "compass"),
            ("351", 4, "lapis_lazuli"),
            ("355", 0, "red_bed"),
            ("364", 0, "cooked_beef"),
            ("373", 0, "potion"),
            ("383", 50, "creeper_spawn_egg"),
            ("388", 0, "emerald"),
            ("397", 1, "wither_skeleton_skull"),
            ("403", 0, "enchanted_book"),
            ("416", 0, "armor_stand"),
            ("443", 0, "elytra"),
            ("449", 0, "totem_of_undying"),
            ("2256", 0, "music_disc_13"),
        ] {
            assert_eq!(first(id, damage), want, "{id}:{damage}");
        }
        assert!(names(&Item { namespace: "minecraft".into(), id: "9999".into(), ..Default::default() }).is_empty());
    }

    #[test]
    fn names_that_changed() {
        assert_eq!(first("wool", 5), "lime_wool");
        assert_eq!(first("log2", 1), "dark_oak_log");
        assert_eq!(first("record_cat", 0), "music_disc_cat");
        assert_eq!(first("diamond", 0), "diamond");
        assert_eq!(potion(8258), Some("swiftness"));
    }
}
