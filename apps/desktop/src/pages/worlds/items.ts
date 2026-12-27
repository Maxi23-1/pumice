// Items as they are stored in worlds, of any version of the game.
import type { NbtNode } from "../../api/types";

export const child = (n: NbtNode | undefined, name: string) => n?.children?.find((c) => c.name === name);
export const number = (n: NbtNode | undefined) => (n ? Number(n.preview.replace(/[bsldf]$/i, "")) : undefined);

export interface Item {
  path: string;
  slot: number | string;
  id: string;
  count: number;
  /** Name of the count tag, which changed in 1.20.5. Missing when the item leaves it out because it is 1. */
  countTag?: NbtNode;
  modern: boolean;
  title?: string;
  enchantments: { id: string; level: number }[];
  /** What changes its picture: dye, potion, patterns. As the core wants it in the address. */
  look: Record<string, string>;
  /** What is inside a shulker box or a bundle. */
  holds: Item[];
}

/** Item names are text components: JSON until 1.21.4, NBT since then. */
function plainText(n: NbtNode | undefined): string | undefined {
  if (!n) return undefined;
  if (n.kind === "compound") return child(n, "text")?.preview || undefined;
  if (n.kind !== "string") return undefined;
  const flat = (v: unknown): string => (typeof v === "string" ? v : Array.isArray(v) ? v.map(flat).join("") : v && typeof v === "object" ? `${(v as { text?: string }).text ?? ""}${flat((v as { extra?: unknown }).extra ?? "")}` : "");
  try {
    return flat(JSON.parse(n.preview)) || undefined;
  } catch {
    return n.preview.replace(/§./g, "") || undefined;
  }
}

// Until 1.20.4 patterns had short codes, and colours were numbers.
const PATTERNS: Record<string, string> = Object.fromEntries(
  "bs:stripe_bottom ts:stripe_top ls:stripe_left rs:stripe_right cs:stripe_center ms:stripe_middle drs:stripe_downright dls:stripe_downleft ss:small_stripes cr:cross sc:straight_cross ld:diagonal_left rud:diagonal_right lud:diagonal_up_left rd:diagonal_up_right vh:half_vertical vhr:half_vertical_right hh:half_horizontal hhb:half_horizontal_bottom bl:square_bottom_left br:square_bottom_right tl:square_top_left tr:square_top_right bt:triangle_bottom tt:triangle_top bts:triangles_bottom tts:triangles_top mc:circle mr:rhombus bo:border cbo:curly_border bri:bricks gra:gradient gru:gradient_up cre:creeper sku:skull flo:flower moj:mojang glb:globe pig:piglin"
    .split(" ")
    .map((p) => p.split(":")),
);
const COLOURS = "white orange magenta light_blue yellow lime pink gray light_gray cyan purple blue brown green red black".split(" ");
const colourOf = (n: NbtNode | undefined) => (n?.kind === "string" ? n.preview : COLOURS[number(n) ?? 0]) ?? "white";

/** Things with one id for many looks before 1.13. For tools the same number is the wear. */
const VARIED = /^(\d+|minecraft:(stone|dirt|planks|sapling|log2?|leaves2?|sand|(red_)?sandstone|sponge|tallgrass|double_plant|red_flower|wool|carpet|stained_.*|concrete.*|bed|banner|dye|.*slab2?|monster_egg|stonebrick|cobblestone_wall|quartz_block|prismarine|anvil|coal|golden_apple|(cooked_)?fish|skull|spawn_egg|potion))$/;

function lookOf(n: NbtNode, id: string): Record<string, string> {
  const [tag, comps] = [child(n, "tag"), child(n, "components")];
  const out: Record<string, string> = {};
  const put = (k: string, v: string | undefined) => v && (out[k] = v);
  const damage = number(child(n, "Damage"));
  if (damage && VARIED.test(id)) put("damage", String(damage));
  const dyed = child(comps, "minecraft:dyed_color");
  const colour = number(child(dyed, "rgb") ?? (dyed?.kind === "int" ? dyed : undefined) ?? child(child(tag, "display"), "color"));
  if (colour !== undefined && Number.isFinite(colour)) put("color", (colour & 0xffffff).toString(16));
  const potion = child(comps, "minecraft:potion_contents");
  put("potion", potion?.kind === "string" ? potion.preview : (child(potion, "potion") ?? child(tag, "Potion"))?.preview);
  put("trim", child(child(comps, "minecraft:trim") ?? child(tag, "Trim"), "material")?.preview);
  const block = child(tag, "BlockEntityTag");
  const patterns = (child(comps, "minecraft:banner_patterns")?.children ?? []).map((p) => `${child(p, "pattern")?.preview}.${colourOf(child(p, "color"))}`);
  const old = (child(block, "Patterns")?.children ?? []).map((p) => `${PATTERNS[child(p, "Pattern")?.preview ?? ""] ?? "base"}.${colourOf(child(p, "Color"))}`);
  put("patterns", [...patterns, ...old].join(","));
  const base = child(comps, "minecraft:base_color") ?? child(block, "Base");
  if (base) put("base", colourOf(base));
  return out;
}

export function toItem(n: NbtNode, slot?: string): Item | undefined {
  const raw = child(n, "id")?.preview;
  if (!raw || raw === "minecraft:air") return undefined;
  let id = /^\d+s$/.test(raw) ? raw.slice(0, -1) : raw;
  const [tag, comps] = [child(n, "tag"), child(n, "components")];
  // In 1.11 and 1.12 all spawn eggs are one item that says which mob it holds.
  const mob = child(child(tag, "EntityTag"), "id")?.preview;
  if (mob && /^(383|minecraft:spawn_egg)$/.test(id)) id = `${mob}_spawn_egg`;
  const list = child(tag, "Enchantments") ?? child(tag, "ench") ?? child(tag, "StoredEnchantments");
  const map = child(comps, "minecraft:enchantments") ?? child(comps, "minecraft:stored_enchantments");
  const levels = child(map, "levels") ?? map;
  const countTag = child(n, "count") ?? child(n, "Count");
  const inside = child(comps, "minecraft:container")?.children?.map((c) => {
    const i = child(c, "item");
    return i && toItem(i, String(number(child(c, "slot")) ?? 0));
  });
  const bundled = (child(comps, "minecraft:bundle_contents") ?? child(tag, "Items"))?.children?.map((c, i) => toItem(c, String(i)));
  const old = child(child(tag, "BlockEntityTag"), "Items")?.children?.map((c) => toItem(c));
  return {
    path: n.path,
    slot: slot ?? number(child(n, "Slot")) ?? 0,
    id,
    count: number(countTag) ?? 1,
    countTag,
    modern: !child(n, "Count"),
    title: plainText(child(comps, "minecraft:custom_name") ?? child(child(tag, "display"), "Name")),
    enchantments: [
      ...(list?.children ?? []).map((e) => ({ id: child(e, "id")?.preview ?? "", level: number(child(e, "lvl")) ?? 1 })),
      ...(levels?.children ?? []).filter((e) => e.kind === "int").map((e) => ({ id: e.name!, level: number(e) ?? 1 })),
    ].filter((e) => e.id),
    look: lookOf(n, raw.replace(/s$/, (c) => (/^\d+s$/.test(raw) ? "" : c))),
    holds: (inside ?? old ?? bundled ?? []).filter((i): i is Item => !!i).map((i) => (typeof i.slot === "string" ? { ...i, slot: Number(i.slot) } : i)),
  };
}

/** Items that shimmer without being enchanted. */
const SHINY = /^minecraft:(enchanted_golden_apple|nether_star|experience_bottle|enchanted_book|written_book|end_crystal|debug_stick)$/;
export const shines = (i: Item) => i.enchantments.length > 0 || SHINY.test(i.id);

/** Number of slots of a block by its id, for those that are not like a chest. */
export const SLOTS: Record<string, number> = { hopper: 5, dispenser: 9, dropper: 9, crafter: 9, furnace: 3, blast_furnace: 3, smoker: 3, brewing_stand: 5, chiseled_bookshelf: 6, campfire: 4, soul_campfire: 4 };
