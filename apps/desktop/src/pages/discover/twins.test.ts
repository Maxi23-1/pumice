import { expect, test } from "vitest";
import { bare, compare, repository } from "./twins";

type Hit = Parameters<typeof compare>[0];
const on = (provider: string, title: string, author: string, code = "", loaders: string[] = []): Hit => ({
  provider,
  title,
  author,
  slug: title.toLowerCase().replace(/ /g, "-"),
  kind: "mod",
  kinds: ["mod"],
  loaders,
  sourceUrl: code || null,
});

test("titles lose their advertising", () => {
  const cases: [string, string][] = [
    ["Geyser | Minecraft: Bedrock Protocol Support", "geyser"],
    ["PetBlocks [GUI|Programmable|Folia|26.4]", "petblocks"],
    ["[1.8-1.21] ⚔ Guilds", "guilds"],
    ["⭐ EssentialsX ⭐", "essentialsx"],
    ["Just Enough Items (JEI)", "justenoughitems"],
    ["WorldEdit for Bukkit", "worldedit"],
    ["Waypoints for everyone", "waypointsforeveryone"],
    ["(Lib) X", "x"],
    ["[Only tags]", "onlytags"],
    ["Mod-X", "modx"],
    ["Entity Culling Fabric/Forge", "entityculling"],
    ["Rock Paper", "rockpaper"],
  ];
  for (const [long, short] of cases) expect(bare(long), long).toBe(short);
});

test("repositories", () => {
  expect(repository("https://www.github.com/CaffeineMC/Sodium.git")).toBe("github.com/caffeinemc/sodium");
  expect(repository("https://example.org/a/b")).toBeUndefined();
  expect(repository("nonsense")).toBeUndefined();
});

test("never a look-alike", () => {
  const sodium = on("a", "Sodium", "CaffeineMC", "https://github.com/CaffeineMC/sodium");
  expect(compare(sodium, on("b", "Sodium", "jellysquid3", "https://github.com/caffeinemc/sodium/"))).toBe("same");
  expect(compare(sodium, on("b", "Sodium", "somebody", "https://github.com/somebody/sodium"))).toBe("different");
  expect(compare(sodium, on("b", "Sodium", "somebody"))).toBe("unsure");
  expect(compare(sodium, on("b", "Sodium Extra", "CaffeineMC"))).toBe("different");
  expect(compare(on("a", "Just Enough Items", "mezz"), on("b", "Just Enough Items (JEI)", "Mezz"))).toBe("same");
  expect(compare(on("a", "Waystones", "Blay", "", ["fabric"]), on("b", "Waystones (Forge)", "Blay", "", ["forge"]))).toBe("different");
});
