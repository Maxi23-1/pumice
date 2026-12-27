// Painting on pictures of any size. Everything here works on plain pixels, without a canvas.

export type RGBA = [number, number, number, number];
export interface Bitmap {
  w: number;
  h: number;
  data: Uint8ClampedArray<ArrayBuffer>;
}
/** The part that may be painted: of an animation, one of its pictures. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const blank = (w: number, h: number): Bitmap => ({ w, h, data: new Uint8ClampedArray(w * h * 4) });
export const copyOf = (b: Bitmap): Bitmap => ({ ...b, data: b.data.slice() });
export const inside = (r: Rect, x: number, y: number) => x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h;
export const getAt = (b: Bitmap, x: number, y: number): RGBA => {
  const i = (y * b.w + x) * 4;
  return [b.data[i]!, b.data[i + 1]!, b.data[i + 2]!, b.data[i + 3]!];
};
export const setAt = (b: Bitmap, x: number, y: number, c: RGBA) => b.data.set(c, (y * b.w + x) * 4);
const same = (a: RGBA, b: RGBA) => (!a[3] && !b[3]) || a.every((v, i) => v === b[i]);

/** The pixels between two points, both included. */
export function line([x0, y0]: [number, number], [x1, y1]: [number, number]): [number, number][] {
  const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0));
  return Array.from({ length: n + 1 }, (_, i) => [Math.round(x0 + ((x1 - x0) * i) / (n || 1)), Math.round(y0 + ((y1 - y0) * i) / (n || 1))]);
}

/** Fill the connected area of one colour, or every pixel of that colour. */
export function fill(b: Bitmap, r: Rect, x: number, y: number, c: RGBA, everywhere = false) {
  const from = getAt(b, x, y);
  if (same(from, c)) return;
  if (everywhere) {
    for (let j = r.y; j < r.y + r.h; j++) for (let i = r.x; i < r.x + r.w; i++) if (same(getAt(b, i, j), from)) setAt(b, i, j, c);
    return;
  }
  const todo = [[x, y]];
  while (todo.length) {
    const [i, j] = todo.pop() as [number, number];
    if (!inside(r, i, j) || !same(getAt(b, i, j), from)) continue;
    setAt(b, i, j, c);
    todo.push([i + 1, j], [i - 1, j], [i, j + 1], [i, j - 1]);
  }
}

export function cut(b: Bitmap, r: Rect): Bitmap {
  const out = blank(r.w, r.h);
  for (let y = 0; y < r.h; y++) for (let x = 0; x < r.w; x++) if (inside({ x: 0, y: 0, w: b.w, h: b.h }, r.x + x, r.y + y)) setAt(out, x, y, getAt(b, r.x + x, r.y + y));
  return out;
}
export function clear(b: Bitmap, r: Rect) {
  for (let y = r.y; y < r.y + r.h; y++) for (let x = r.x; x < r.x + r.w; x++) setAt(b, x, y, [0, 0, 0, 0]);
}
/** Lay a piece on top. Empty pixels of the piece let through what is below. */
export function paste(b: Bitmap, piece: Bitmap, x: number, y: number, limit: Rect) {
  for (let j = 0; j < piece.h; j++)
    for (let i = 0; i < piece.w; i++) {
      const c = getAt(piece, i, j);
      if (c[3] && inside(limit, x + i, y + j)) setAt(b, x + i, y + j, c);
    }
}
export function flip(b: Bitmap, r: Rect, upsideDown = false) {
  const piece = cut(b, r);
  for (let y = 0; y < r.h; y++) for (let x = 0; x < r.w; x++) setAt(b, r.x + x, r.y + y, upsideDown ? getAt(piece, x, r.h - 1 - y) : getAt(piece, r.w - 1 - x, y));
}
/** A quarter turn to the right. Only squares can turn in place. */
export function turn(b: Bitmap, r: Rect) {
  if (r.w !== r.h) return;
  const piece = cut(b, r);
  for (let y = 0; y < r.h; y++) for (let x = 0; x < r.w; x++) setAt(b, r.x + x, r.y + y, getAt(piece, y, r.h - 1 - x));
}

/** The same picture with more or fewer pixels, without blur. */
export function scale(b: Bitmap, w: number): Bitmap {
  const h = Math.max(1, Math.round((b.h * w) / b.w));
  const out = blank(w, h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) setAt(out, x, y, getAt(b, Math.min(b.w - 1, Math.floor(((x + 0.5) * b.w) / w)), Math.min(b.h - 1, Math.floor(((y + 0.5) * b.h) / h))));
  return out;
}

// ---- colours ----

export const toHex = (c: ArrayLike<number>) => `#${[0, 1, 2].map((i) => Math.round(c[i]!).toString(16).padStart(2, "0")).join("")}`;
export const fromHex = (s: string): RGBA => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16)).concat(255) as RGBA;

/** Hue in degrees, saturation and value from 0 to 1. */
export function toHsv(c: ArrayLike<number>): [number, number, number] {
  const [r, g, b] = [c[0]! / 255, c[1]! / 255, c[2]! / 255];
  const v = Math.max(r, g, b);
  const d = v - Math.min(r, g, b);
  const h = !d ? 0 : v === r ? ((g - b) / d + 6) % 6 : v === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, v ? d / v : 0, v];
}
export function fromHsv(h: number, s: number, v: number): RGBA {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round(255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1))));
  };
  return [f(5), f(3), f(1), 255];
}

export interface Shift {
  /** Degrees around the colour circle. */
  hue: number;
  /** From -100 (grey) to 100. */
  strength: number;
  /** From -100 (black) to 100 (white). */
  light: number;
}
export const NO_SHIFT: Shift = { hue: 0, strength: 0, light: 0 };

/** Change all colours together. */
export function shift(b: Bitmap, r: Rect, s: Shift): Bitmap {
  const out = copyOf(b);
  for (let y = r.y; y < r.y + r.h; y++)
    for (let x = r.x; x < r.x + r.w; x++) {
      const c = getAt(b, x, y);
      if (!c[3]) continue;
      const [h, sat, v] = toHsv(c);
      const k = s.strength / 100;
      const next = fromHsv((h + s.hue + 360) % 360, k < 0 ? sat * (1 + k) : sat + (1 - sat) * k * sat, v);
      const l = s.light / 100;
      const m = (n: number) => (l < 0 ? n * (1 + l) : n + (255 - n) * l);
      setAt(out, x, y, [m(next[0]), m(next[1]), m(next[2]), c[3]]);
    }
  return out;
}

/** The colours a picture uses most, at most `n`, from dark to light. */
export function mainColours(b: Bitmap, r: Rect, n = 16): string[] {
  const count = new Map<string, number>();
  const step = Math.max(1, Math.floor(Math.sqrt((r.w * r.h) / 20000)));
  for (let y = r.y; y < r.y + r.h; y += step)
    for (let x = r.x; x < r.x + r.w; x += step) {
      const c = getAt(b, x, y);
      if (c[3] > 128) {
        const k = toHex(c);
        count.set(k, (count.get(k) ?? 0) + 1);
      }
    }
  const bright = (h: string) => fromHex(h).reduce((s, v, i) => s + v * [0.3, 0.59, 0.11, 0][i]!, 0);
  return [...count]
    .sort((a, b) => b[1] - a[1])
    .slice(0, n)
    .map(([k]) => k)
    .sort((a, b) => bright(a) - bright(b));
}

// ---- pictures ----

export const imageData = (b: Bitmap) => new ImageData(b.data, b.w, b.h);

export async function fetchBitmap(url: string): Promise<Bitmap> {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  const c = Object.assign(document.createElement("canvas"), { width: img.naturalWidth, height: img.naturalHeight });
  const ctx = c.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(img, 0, 0);
  const d = ctx.getImageData(0, 0, c.width, c.height);
  return { w: d.width, h: d.height, data: d.data as Uint8ClampedArray<ArrayBuffer> };
}

/** The picture as a PNG file in base64. */
export async function toPng(b: Bitmap): Promise<string> {
  const c = Object.assign(document.createElement("canvas"), { width: b.w, height: b.h });
  c.getContext("2d")!.putImageData(imageData(b), 0, 0);
  return c.toDataURL("image/png").split(",")[1]!;
}
