import { describe, expect, it } from "vitest";
import type { Screenshot } from "../../api/types";
import { arrange, between, HEAD, neighbour } from "./layout";

const shot = (day: string, width = 1920, height = 1080): Screenshot => ({
  instance: "a", file: `${day}.png`, takenAt: new Date(`${day}T12:00:00`).getTime(), size: 1, width, height, favorite: false, tags: [], url: "", world: null, server: null,
});
/** A repeatable mix of shapes and days. */
const many = (n: number) =>
  Array.from({ length: n }, (_, i) => {
    const [w, h] = [[1920, 1080], [1280, 1024], [720, 1280], [2560, 1080], [0, 0]][(i * 7) % 5]!;
    const d = new Date(2026, 11, 27 - Math.floor(i / (1 + (i % 9))));
    return { ...shot("2026-01-01", w, h), takenAt: d.getTime(), file: `${i}.png` };
  }).sort((a, b) => b.takenAt - a.takenAt);

describe("justified grid", () => {
  it("places every picture once, in order and inside the width", () => {
    for (const width of [560, 1000, 1700])
      for (const byTime of [true, false]) {
        const list = many(700);
        const sections = arrange(list, width, 190, byTime);
        const rows = sections.flatMap((s) => s.rows);
        expect(rows.flatMap((r) => r.cells.map((c) => c.index))).toEqual(list.map((_, i) => i));
        for (const r of rows) {
          const last = r.cells[r.cells.length - 1]!;
          expect(last.x + last.w).toBeLessThan(width + 0.5);
          expect(r.height).toBeGreaterThan(90);
          expect(r.height).toBeLessThan(190 * 1.51);
          r.cells.slice(1).forEach((c, i) => expect(c.x).toBeGreaterThanOrEqual(r.cells[i]!.x + r.cells[i]!.w));
        }
        // Nothing overlaps from top to bottom either.
        for (const s of sections) {
          s.rows.slice(1).forEach((r, i) => expect(r.top).toBeGreaterThan(s.rows[i]!.top + s.rows[i]!.height));
          expect(s.height).toBeGreaterThanOrEqual(s.rows.at(-1)!.top + s.rows.at(-1)!.height);
        }
        sections.slice(1).forEach((s, i) => expect(s.top).toBeCloseTo(sections[i]!.top + sections[i]!.height));
      }
  });

  it("starts a section for each month and names each day once", () => {
    const list = ["2026-12-20", "2026-12-20", "2026-12-03", "2026-11-30", "2025-12-20"].map((d) => shot(d));
    const s = arrange(list, 1600, 200, true);
    expect(s.map((x) => x.count)).toEqual([3, 1, 1]);
    expect(s[0]!.rows[0]!.top).toBeGreaterThan(HEAD);
    expect(s[0]!.rows.flatMap((r) => r.days)).toHaveLength(2);
    // Two quiet days share one row.
    expect(s[0]!.rows).toHaveLength(1);
    expect(arrange(list, 1600, 200, false)[0]!.rows[0]!.days).toEqual([]);
    expect(arrange([], 1600, 200, true)).toEqual([]);
  });

  it("finds what is visible and what is next to it", () => {
    const rows = [0, 100, 200, 300].map((top) => ({ top, height: 90 }));
    expect(between(rows, 95, 210).map((r) => r.top)).toEqual([100, 200]);
    expect(between(rows, 1000, 1200)).toEqual([]);
    const s = arrange(Array.from({ length: 12 }, () => shot("2026-12-20")), 1000, 180, true);
    const below = neighbour(s, 0, true);
    expect(below).toBe(s[0]!.rows[1]!.cells[0]!.index);
    expect(neighbour(s, below, false)).toBe(0);
    expect(neighbour(s, 0, false)).toBe(0);
  });

  it("is quick with ten thousand pictures", () => {
    const list = many(10_000);
    const t = performance.now();
    arrange(list, 1200, 190, true);
    expect(performance.now() - t).toBeLessThan(150);
  });
});
