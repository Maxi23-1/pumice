import { describe, expect, it } from "vitest";
import type { NbtNode } from "../../api/types";
import { shines, toItem } from "./items";

/** A tree as the core sends it, from plain values. Numbers become `int`. */
function node(name: string | undefined, v: unknown, path = ""): NbtNode {
  const at = name ? `${path}.${name}` : path;
  if (Array.isArray(v)) return { name, path: at, kind: "list", preview: "", children: v.map((x) => node(undefined, x, at)) } as unknown as NbtNode;
  if (v && typeof v === "object") return { name, path: at, kind: "compound", preview: "", children: Object.entries(v).map(([k, x]) => node(k, x, at)) } as unknown as NbtNode;
  return { name, path: at, kind: typeof v === "number" ? "int" : "string", preview: String(v) } as unknown as NbtNode;
}

describe("items of worlds", () => {
  it("reads new items", () => {
    const i = toItem(node(undefined, { Slot: 3, id: "minecraft:leather_boots", count: 1, components: { "minecraft:dyed_color": 0x3344ff, "minecraft:enchantments": { "minecraft:mending": 1 } } }))!;
    expect(i).toMatchObject({ slot: 3, count: 1, modern: true, look: { color: "3344ff" } });
    expect(shines(i)).toBe(true);
  });
  it("reads what is inside a shulker box, new and old", () => {
    const now = toItem(node(undefined, { id: "minecraft:red_shulker_box", components: { "minecraft:container": [{ slot: 5, item: { id: "minecraft:apple", count: 12 } }] } }))!;
    expect(now.holds).toMatchObject([{ slot: 5, id: "minecraft:apple", count: 12 }]);
    const old = toItem(node(undefined, { id: "minecraft:red_shulker_box", Count: 1, tag: { BlockEntityTag: { Items: [{ Slot: 2, id: "minecraft:stick", Count: 4 }] } } }))!;
    expect(old.holds).toMatchObject([{ slot: 2, id: "minecraft:stick", count: 4 }]);
  });
  it("tells variants of old items from wear", () => {
    expect(toItem(node(undefined, { id: "35s", Count: 1, Damage: 14 }))).toMatchObject({ id: "35", look: { damage: "14" } });
    expect(toItem(node(undefined, { id: "minecraft:diamond_sword", Count: 1, Damage: 14 }))!.look).toEqual({});
    expect(toItem(node(undefined, { id: "minecraft:spawn_egg", Count: 1, tag: { EntityTag: { id: "minecraft:pig" } } }))!.id).toBe("minecraft:pig_spawn_egg");
  });
  it("passes patterns of banners on", () => {
    const old = toItem(node(undefined, { id: "minecraft:shield", Count: 1, tag: { BlockEntityTag: { Base: 14, Patterns: [{ Pattern: "cre", Color: 15 }] } } }))!;
    expect(old.look).toEqual({ patterns: "creeper.black", base: "red" });
    const now = toItem(node(undefined, { id: "minecraft:white_banner", components: { "minecraft:banner_patterns": [{ pattern: "minecraft:cross", color: "lime" }] } }))!;
    expect(now.look).toEqual({ patterns: "minecraft:cross.lime" });
  });
  it("leaves empty slots out", () => {
    expect(toItem(node(undefined, { id: "minecraft:air" }))).toBeUndefined();
  });
});
