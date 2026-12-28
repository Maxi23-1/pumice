import { describe, expect, it } from "vitest";
import type { ContentKind, Instance } from "../../api/types";
import { fits, type Kind, serves } from "./model";

const inst = (game: "java" | "horizon", mcVersion: string, loader?: string) => ({ game, mcVersion, loader: loader ? { kind: loader, version: "1" } : null }) as unknown as Instance;
const thing = (kind: ContentKind, gameVersions: string[], loaders: string[] = []) => ({ kind, gameVersions, loaders });

describe("what fits an instance", () => {
  const java = inst("java", "1.21.1", "fabric");
  const rust = inst("horizon", "26.4.1");
  it("keeps the two editions apart", () => {
    expect(fits(thing("mod", ["26.4.1"], ["fabric"]), rust)).toBe("rust");
    expect(fits(thing("mod", ["26.3"], ["horizon"]), rust)).toBe("yes");
    expect(fits(thing("shaderpack", ["26.4.1"], ["horizon"]), java)).toBe("rustOnly");
    expect(fits(thing("shaderpack", ["26.4.1"], ["iris"]), rust)).toBe("yes");
  });
  it("opens maps in their version and in newer ones", () => {
    expect(fits(thing("world", ["1.12.2"]), java)).toBe("yes");
    expect(fits(thing("world", ["26.1", "1.21"]), java)).toBe("yes");
    expect(fits(thing("world", ["1.21.4"]), java)).toBe("version");
    expect(fits(thing("world", []), java)).toBe("yes");
  });
});

describe("which sources are asked", () => {
  const store = { kinds: ["mod", "modpack", "shaderpack", "world"] as ContentKind[], game: null };
  const own = { kinds: ["mod", "modpack", "shaderpack"] as ContentKind[], game: "horizon" as const };
  const asked = (kind: Kind, i?: Pick<Instance, "game">) => [serves(store, kind, i), serves(own, kind, i)];
  it("asks only those that have something for it", () => {
    expect(asked("mod")).toEqual([true, false]);
    expect(asked("mod", { game: "horizon" })).toEqual([false, true]);
    expect(asked("shaderpack", { game: "horizon" })).toEqual([true, true]);
    expect(asked("modpack")).toEqual([true, true]);
    expect(asked("world", { game: "horizon" })).toEqual([true, false]);
  });
});
