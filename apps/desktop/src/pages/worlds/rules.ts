// Friendly names for game rules. 26.x renamed them all, so both spellings lead to one entry.
import type { Gamerule } from "../../api/types";
import { hasKey, t } from "../../lib/i18n";
import { pretty } from "./shared";

const OLD: Record<string, string> = {
  do_daylight_cycle: "advance_time",
  do_weather_cycle: "advance_weather",
  do_fire_tick: "fire_tick",
  do_mob_spawning: "spawn_mobs",
  do_mob_loot: "mob_drops",
  do_tile_drops: "block_drops",
  do_entity_drops: "entity_drops",
  do_immediate_respawn: "immediate_respawn",
  do_insomnia: "spawn_phantoms",
  do_patrol_spawning: "spawn_patrols",
  do_trader_spawning: "spawn_wandering_traders",
  do_warden_spawning: "spawn_wardens",
  do_limited_crafting: "limited_crafting",
  do_vines_spread: "spread_vines",
  natural_regeneration: "natural_health_regeneration",
  announce_advancements: "show_advancement_messages",
  spawn_radius: "respawn_radius",
  snow_accumulation_height: "max_snow_accumulation_height",
  command_blocks_enabled: "command_blocks_work",
  allow_fire_ticks_away_from_player: "fire_far",
  fire_spread_radius_around_player: "fire_radius",
  players_nether_portal_creative_delay: "portal_creative",
  players_nether_portal_default_delay: "portal_default",
};
const GROUPS: Record<string, string[]> = {
  players: ["keep_inventory", "natural_health_regeneration", "fall_damage", "fire_damage", "drowning_damage", "freeze_damage", "pvp", "immediate_respawn", "players_sleeping_percentage", "respawn_radius", "limited_crafting", "locator_bar", "ender_pearls_vanish_on_death", "allow_entering_nether_using_portals", "portal_creative", "portal_default", "elytra_movement_check", "disable_elytra_movement_check", "player_movement_check", "disable_player_movement_check"],
  world: ["advance_time", "advance_weather", "random_tick_speed", "fire_tick", "fire_far", "fire_radius", "tnt_explodes", "spread_vines", "water_source_conversion", "lava_source_conversion", "max_snow_accumulation_height", "projectiles_can_break_blocks", "spawn_chunk_radius", "spectators_generate_chunks"],
  mobs: ["mob_griefing", "spawn_mobs", "spawn_monsters", "spawn_phantoms", "spawn_patrols", "spawn_wandering_traders", "spawn_wardens", "spawner_blocks_work", "raids", "disable_raids", "universal_anger", "forgive_dead_players", "max_entity_cramming"],
  drops: ["block_drops", "mob_drops", "entity_drops", "block_explosion_drop_decay", "mob_explosion_drop_decay", "tnt_explosion_drop_decay"],
  chat: ["show_death_messages", "show_advancement_messages", "send_command_feedback", "command_block_output", "log_admin_commands", "command_blocks_work", "reduced_debug_info", "global_sound_events", "max_command_sequence_length", "max_command_forks", "max_block_modifications", "command_modification_block_limit"],
};
export const GROUP_ORDER = ["players", "world", "mobs", "drops", "chat", "mods", "other"] as const;
const groupOf = new Map(Object.entries(GROUPS).flatMap(([g, l]) => l.map((r) => [r, g] as const)));

export interface FriendlyRule extends Gamerule {
  title: string;
  hint: string;
  group: string;
}

export function friendly(r: Gamerule): FriendlyRule {
  const bare = r.name.replace(/^minecraft:/, "");
  const snake = bare.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
  const id = OLD[snake] ?? snake;
  // Mods name their rules `mod:rule` or `mod.rule`.
  const foreign = /[:.]/.test(bare);
  const key = `worlds.rule.${id}`;
  return {
    ...r,
    title: !foreign && hasKey(key) ? t(key) : pretty(snake.replace(/^.*[.]/, "")),
    hint: !foreign && hasKey(`worlds.ruleHint.${id}`) ? t(`worlds.ruleHint.${id}`) : foreign ? t("worlds.ruleFrom", { mod: pretty(bare.split(/[:.]/)[0]!) }) : "",
    group: foreign ? "mods" : (groupOf.get(id) ?? "other"),
  };
}
