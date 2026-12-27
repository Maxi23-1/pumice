// A year as a landscape: every column of blocks is one week, as high as the time played in it.
// Weeks without play time are sea. Drawn small and scaled up, so that it stays pixelated.
import { hexToRgb, mix } from "../../theme/color";
import { BLOCKS } from "../../ui/art";

/** Edge of a block in pixels of the small picture. */
export const UNIT = 6;
export interface Terrain {
  width: number;
  height: number;
  /** Where the sea begins, measured from the top. */
  sea: number;
  /** Most blocks above the sea. */
  peak: number;
  night: boolean;
}
export const SKY = { day: ["#8ecbec", "#d9eff8"], night: ["#141a38", "#33406f"] } as const;

/** First column of the picture that belongs to the year. */
export const offsetOf = (t: Terrain, weeks: number) => Math.floor((t.width / UNIT - weeks) / 2);
export const heightsOf = (weeks: number[], peak: number) => {
  const max = Math.max(1, ...weeks);
  return weeks.map((w) => (w > 0 ? Math.max(1, Math.round((w / max) * peak)) : 0));
};

export function paintYear(ctx: CanvasRenderingContext2D, weeks: number[], t: Terrain) {
  const { width: W, height: H, sea, night } = t;
  // The same picture for the same year, without a random generator to seed.
  const noise = (x: number, y: number) => {
    let h = Math.imul(x, 374761393) ^ Math.imul(y, 668265263);
    h = Math.imul(h ^ (h >>> 13), 1274126177);
    return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
  };
  const img = ctx.createImageData(W, H);
  const cache = new Map<string, [number, number, number]>();
  const put = (x: number, y: number, hex: string) => {
    if (x < 0 || y < 0 || x >= W || y >= H) return;
    let c = cache.get(hex);
    if (!c) cache.set(hex, (c = hexToRgb(hex) as [number, number, number]));
    const i = (y * W + x) * 4;
    img.data[i] = c[0];
    img.data[i + 1] = c[1];
    img.data[i + 2] = c[2];
    img.data[i + 3] = 255;
  };
  const edges = new Map<string, string>();
  const edge = (hex: string) => edges.get(hex) ?? (edges.set(hex, mix(hex, "#000000", 0.13)), edges.get(hex)!);
  const dim = (hex: string, by = 0.42) => (night ? mix(hex, "#0d1230", by) : hex);
  const pick = (list: readonly string[], x: number, y: number) => list[Math.floor(noise(x, y) * list.length)]!;

  const sky = Array.from({ length: 9 }, (_, i) => mix(SKY[night ? "night" : "day"][0], SKY[night ? "night" : "day"][1], i / 8));
  const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  for (let y = 0; y < sea; y++)
    for (let x = 0; x < W; x++) {
      const d = bayer[(y % 4) * 4 + (x % 4)]! / 16 - 0.5;
      put(x, y, sky[Math.min(8, Math.max(0, Math.round((y / sea) ** 1.6 * 8 + d)))]!);
    }
  if (night)
    for (let i = 0; i < W / 4; i++) {
      const [x, y] = [Math.floor(noise(i, 1) * W), Math.floor(noise(i, 2) * sea * 0.6)];
      // None behind the text in the upper left corner.
      if (x > W * 0.66 || y > sea * 0.5) put(x, y, i % 3 ? "#8d97c4" : "#e8ecff");
    }
  // Sun or moon, at the right edge, away from the text.
  const [sx, sy] = [W - 40, Math.round(sea * 0.2)];
  for (let y = 0; y < 12; y++) for (let x = 0; x < 12; x++) put(sx + x, sy + y, night ? (noise(x >> 1, y >> 1) > 0.75 ? "#b9c0d8" : "#dfe4f2") : "#fff3c4");
  if (!night)
    for (const [cx, cy, w] of [[W * 0.56, 0.16, 30], [W * 0.74, 0.34, 22], [W * 0.63, 0.5, 26]] as const)
      for (let y = 0; y < 3; y++) for (let x = 0; x < w - (y === 0 ? 10 : 0); x++) put(Math.round(cx) + x + (y === 0 ? 5 : 0), Math.round(sea * cy) + y, "#f6fbfe");

  const grass = BLOCKS.meadow!;
  const dirt = grass.side.map((c) => dim(c));
  const green = grass.top.map((c) => dim(c, 0.36));
  const stone = BLOCKS.stone!.side.map((c) => dim(mix(c, "#5a5d62", 0.45), 0.5));
  const deep = ["#3b3d44", "#35373e", "#41434b"].map((c) => dim(c, 0.35));
  const sand = BLOCKS.dune!.side.map((c) => dim(mix(c, "#6e6a5a", 0.25), 0.5));
  const water = [dim("#3f8fcb", 0.5), dim("#3a86c0", 0.5)];

  // Underground, the same everywhere: sand below the sea, then stone that gets darker.
  const floor = sea + UNIT * 2;
  for (let y = floor; y < H; y++)
    for (let x = 0; x < W; x++) {
      const k = (y - floor) / UNIT + noise(x >> 1, 7) * 1.6;
      put(x, y, pick(k < 1.6 ? sand : k < 4 ? stone : deep, x >> 1, y >> 1));
    }
  for (let y = sea; y < floor; y++) for (let x = 0; x < W; x++) put(x, y, y === sea ? (noise(x >> 2, 3) > 0.55 ? dim("#9fd3ef", 0.5) : dim("#5aa7dc", 0.5)) : water[(x + y) % 7 ? 0 : 1]!);

  const from = offsetOf(t, weeks.length);
  const heights = heightsOf(weeks, t.peak);
  heights.forEach((n, i) => {
    if (!n) return;
    const top = sea - n * UNIT;
    for (let px = 0; px < UNIT; px++) {
      const x = (from + i) * UNIT + px;
      const lip = 2 + (noise(x, 11) > 0.6 ? 1 : 0);
      // Pixels are two wide, as in the block drawings. The left edge is a little darker, so that weeks stand apart.
      for (let y = top; y < floor; y++) {
        const depth = y - top;
        const c = depth < lip ? pick(green, x, y) : depth < UNIT * 3 ? pick(dirt, x >> 1, y >> 1) : pick(stone, x >> 1, y >> 1);
        put(x, y, px === 0 && depth >= lip && depth > 0 ? edge(c) : c);
      }
      if (noise(x, 5) > 0.86) put(x, top - 1, dim(noise(x, 6) > 0.5 ? "#f4d35e" : "#e8788a", 0.2));
    }
  });
  // A flag on the busiest week.
  const best = weeks.indexOf(Math.max(...weeks));
  if (weeks[best]! > 0) {
    const x = (from + best) * UNIT + 2;
    const top = sea - heights[best]! * UNIT;
    for (let y = 1; y <= 11; y++) put(x, top - y, dim("#7a5a35", 0.2));
    for (let y = 0; y < 5; y++) for (let k = 1; k < 7 - (y === 2 ? 1 : 0); k++) put(x + k, top - 11 + y, "#f5b83d");
  }
  ctx.putImageData(img, 0, 0);
}
