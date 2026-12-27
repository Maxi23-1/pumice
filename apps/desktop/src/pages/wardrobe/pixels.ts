// Skin pictures as pixels: loading, painting and writing PNG files.
import { ApiError, assetUrl, callRaw } from "../../api/client";
import type { WardrobeSkin } from "../../api/types";
import { FACES, faceRect, skinBoxes, type SkinVariant, texelTable } from "./model";

export const SIZE = 64;
export type RGBA = [number, number, number, number];

/** Load a picture of the core so that WebGL and canvases may read it. */
export function loadImage(path: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("The picture could not be loaded"));
    img.src = assetUrl(path);
  });
}

export function toPixels(img: CanvasImageSource): ImageData {
  const ctx = Object.assign(document.createElement("canvas"), { width: SIZE, height: SIZE }).getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(img, 0, 0);
  return ctx.getImageData(0, 0, SIZE, SIZE);
}

export const getPixel = (d: Uint8ClampedArray, x: number, y: number): RGBA => {
  const i = (y * SIZE + x) * 4;
  return [d[i]!, d[i + 1]!, d[i + 2]!, d[i + 3]!];
};
export const setPixel = (d: Uint8ClampedArray, x: number, y: number, c: RGBA) => d.set(c, (y * SIZE + x) * 4);
const same = (a: RGBA, b: RGBA) => a.every((v, i) => v === b[i]) || (!a[3] && !b[3]);

/** The connected area of one colour around a pixel, without leaving its face. */
export function area(d: Uint8ClampedArray, x: number, y: number, variant: SkinVariant): [number, number][] {
  const table = texelTable(variant);
  const home = table[y * SIZE + x];
  if (!home) return [];
  const colour = getPixel(d, x, y);
  const seen = new Set<number>();
  const todo: [number, number][] = [[x, y]];
  const out: [number, number][] = [];
  while (todo.length) {
    const [px, py] = todo.pop()!;
    const at = py * SIZE + px;
    const t = px >= 0 && py >= 0 && px < SIZE ? table[at] : undefined;
    if (!t || seen.has(at) || t.part !== home.part || t.layer !== home.layer || t.face !== home.face || !same(getPixel(d, px, py), colour)) continue;
    seen.add(at);
    out.push([px, py]);
    todo.push([px + 1, py], [px - 1, py], [px, py + 1], [px, py - 1]);
  }
  return out;
}

/** Pixels between two points, so that quick strokes leave no gaps. */
export function line([x0, y0]: [number, number], [x1, y1]: [number, number]): [number, number][] {
  const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1);
  return Array.from({ length: n + 1 }, (_, i) => [Math.round(x0 + ((x1 - x0) * i) / n), Math.round(y0 + ((y1 - y0) * i) / n)]);
}

/** The colours used most, brightest first, for the palette of the editor. */
export function mainColours(d: Uint8ClampedArray, limit = 16): string[] {
  const seen = new Map<number, { n: number; c: RGBA }>();
  for (let i = 0; i < d.length; i += 4) {
    if (d[i + 3]! < 200) continue;
    // Noise makes hundreds of near-equal colours; group them.
    const key = ((d[i]! >> 5) << 10) | ((d[i + 1]! >> 5) << 5) | (d[i + 2]! >> 5);
    const e = seen.get(key);
    if (e) e.n++;
    else seen.set(key, { n: 1, c: [d[i]!, d[i + 1]!, d[i + 2]!, 255] });
  }
  const light = ([r, g, b]: RGBA) => r * 0.3 + g * 0.59 + b * 0.11;
  return [...seen.values()]
    .sort((a, b) => b.n - a.n)
    .slice(0, limit)
    .sort((a, b) => light(b.c) - light(a.c))
    .map((e) => toHex(e.c));
}

export const toHex = (c: readonly number[]) => `#${[c[0]!, c[1]!, c[2]!].map((v) => v.toString(16).padStart(2, "0")).join("")}`;
export const fromHex = (hex: string): RGBA => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).concat(255) as RGBA;

/** Hue 0 to 360, saturation and value 0 to 1. */
export function toHsv([r, g, b]: readonly number[]): [number, number, number] {
  const [max, min] = [Math.max(r!, g!, b!), Math.min(r!, g!, b!)];
  const d = max - min;
  const h = !d ? 0 : max === r ? ((g! - b!) / d + 6) % 6 : max === g ? (b! - r!) / d + 2 : (r! - g!) / d + 4;
  return [h * 60, max ? d / max : 0, max / 255];
}
export function fromHsv(h: number, s: number, v: number): RGBA {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return Math.round(255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1))));
  };
  return [f(5), f(3), f(1), 255];
}

/** A plain figure to start a new skin from. */
export function blankSkin(variant: SkinVariant): ImageData {
  const img = new ImageData(SIZE, SIZE);
  const tone = { head: "#d9a47f", body: "#7f8c99", rightArm: "#7f8c99", leftArm: "#7f8c99", rightLeg: "#4d5866", leftLeg: "#4d5866" };
  skinBoxes(variant)
    .slice(0, 6)
    .forEach((b, n) => {
      const base = fromHex(Object.values(tone)[n]!);
      for (const f of FACES) {
        const [x, y, w, h] = faceRect(b, f);
        const k = { top: 1.08, front: 1, back: 0.96, right: 0.92, left: 0.92, bottom: 0.8 }[f];
        const hand = (n === 2 || n === 3) && f !== "top" ? fromHex(tone.head) : undefined;
        for (let j = 0; j < h; j++)
          for (let i = 0; i < w; i++) {
            const c = hand && (f === "bottom" || j > 7) ? hand : base;
            setPixel(img.data, x + i, y + j, [c[0] * k, c[1] * k, c[2] * k, 255]);
          }
      }
    });
  for (const [x, c] of [[9, "#ffffff"], [10, "#3b4a5c"], [13, "#3b4a5c"], [14, "#ffffff"]] as const) setPixel(img.data, x, 12, fromHex(c));
  return img;
}

// ---- PNG -------------------------------------------------------------------------------------

const CRC = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
  return n >>> 0;
});
const crc = (b: Uint8Array) => ~b.reduce((c, v) => CRC[(c ^ v) & 255]! ^ (c >>> 8), ~0) >>> 0;

function chunk(type: string, body: Uint8Array): Uint8Array {
  const out = new Uint8Array(body.length + 12);
  const view = new DataView(out.buffer);
  view.setUint32(0, body.length);
  out.set(new TextEncoder().encode(type), 4);
  out.set(body, 8);
  view.setUint32(body.length + 8, crc(out.subarray(4, body.length + 8)));
  return out;
}

/** Written by hand because canvases round the colours of half transparent pixels. */
export async function toPng(d: Uint8ClampedArray, width = SIZE, height = SIZE): Promise<Uint8Array<ArrayBuffer>> {
  const rows = new Uint8Array(height * (width * 4 + 1));
  for (let y = 0; y < height; y++) rows.set(d.subarray(y * width * 4, (y + 1) * width * 4), y * (width * 4 + 1) + 1);
  const packed = await new Response(new Blob([rows]).stream().pipeThrough(new CompressionStream("deflate"))).arrayBuffer();
  const head = new Uint8Array(13);
  const view = new DataView(head.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  head.set([8, 6], 8);
  const parts = [Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10), chunk("IHDR", head), chunk("IDAT", new Uint8Array(packed)), chunk("IEND", new Uint8Array())];
  return new Uint8Array(await new Blob(parts as BlobPart[]).arrayBuffer());
}

/**
 * Put painted pixels in the wardrobe. Resolves to undefined when the core only takes files; then
 * the picture has to go through one.
 */
export async function addPixels(d: Uint8ClampedArray, name: string, variant: SkinVariant): Promise<WardrobeSkin | undefined> {
  const png = await toPng(d);
  try {
    return (await callRaw("skins.add", { data: btoa(String.fromCharCode(...png)), name, variant })) as WardrobeSkin;
  } catch (e) {
    if (e instanceof ApiError && e.message.startsWith("Give exactly one of")) return undefined;
    throw e;
  }
}

/** Hand a file to the user through the browser's downloads. */
export function download(data: BlobPart, name: string, type: string) {
  const url = URL.createObjectURL(new Blob([data], { type }));
  Object.assign(document.createElement("a"), { href: url, download: name }).click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
