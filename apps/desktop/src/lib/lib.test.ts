import { describe, expect, it } from "vitest";
import { score } from "../shell/score";
import { contrast, hexToLch, lchToHex } from "../theme/color";
import { ACCENTS, buildPalette, COLOR_TOKENS, DEFAULT_SEED } from "../theme/palette";
import { format } from "./i18n";

describe("text", () => {
  it("fills placeholders and plurals", () => {
    expect(format("Hi {name}", { name: "Alex" })).toBe("Hi Alex");
    expect(format("{count, one: # mod, other: # mods}", { count: 1 })).toBe("1 mod");
    expect(format("{count, =0: no mods, one: # mod, other: # mods, really}", { count: 0 })).toBe("no mods");
    expect(format("{count, one: # mod, other: # mods, really}", { count: 1500 })).toBe("1,500 mods, really");
    expect(format("{count, one: # mod in {name}, other: # mods in {name}}!", { count: 2, name: "A #1" })).toBe("2 mods in A #1!");
    expect(format("Keep {unknown}", { name: "x" })).toBe("Keep {unknown}");
  });
});

describe("palette", () => {
  it("round-trips colours", () => {
    for (const a of ACCENTS) expect(lchToHex(hexToLch(a.hex))).toBe(a.hex);
  });

  it("keeps text readable for every accent, mode and contrast", () => {
    const seeds = [...ACCENTS.map((a) => a.hex), "#ffffff", "#000000", "#ffff00", "#0000ff"];
    for (const accent of seeds)
      for (const mode of ["dark", "light"] as const)
        for (const c of [0, 0.5, 1]) {
          const p = buildPalette({ ...DEFAULT_SEED, accent, contrast: c }, mode);
          expect(Object.keys(p).sort()).toEqual([...COLOR_TOKENS].sort());
          const at = `${accent} ${mode} ${c}`;
          expect(contrast(p["--p-ink"], p["--p-card"]), at).toBeGreaterThan(9);
          expect(contrast(p["--p-ink-2"], p["--p-card"]), at).toBeGreaterThan(5);
          expect(contrast(p["--p-ink-3"], p["--p-sheet"]), at).toBeGreaterThan(4.4);
          expect(contrast(p["--p-accent-text"], p["--p-card"]), at).toBeGreaterThan(4.4);
          expect(contrast(p["--p-accent-ink"], p["--p-accent"]), at).toBeGreaterThan(2.9);
          expect(contrast(p["--p-danger"], p["--p-card"]), at).toBeGreaterThan(4.4);
        }
  });
});

describe("palette search", () => {
  it("prefers whole words over scattered letters", () => {
    expect(score("sky", "Play Skyblock")).toBeGreaterThan(score("sky", "Steve's kitchen yard"));
    expect(score("pls", "Play Skyblock")).toBeGreaterThan(0);
    expect(score("zzz", "Play Skyblock")).toBe(0);
  });
});
