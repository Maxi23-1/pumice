import { createEffect, onMount } from "solid-js";
import { hexToLch, hexToRgb, lchToHex, mix } from "../theme/color";
import { BLOCKS } from "./art";

// A small pixel landscape drawn from a seed. It gives every instance its own scenery without
// shipping a single image, and costs one 320x120 canvas.

const W = 320;
const H = 120;

function rng(seed: string) {
  let h = 1779033703 ^ seed.length;
  for (let i = 0; i < seed.length; i++) h = Math.imul(h ^ seed.charCodeAt(i), 3432918353);
  return () => {
    h = Math.imul(h ^ (h >>> 16), 2246822507);
    h = Math.imul(h ^ (h >>> 13), 3266489909);
    return ((h ^= h >>> 16) >>> 0) / 4294967296;
  };
}

function ridge(rnd: () => number, base: number, height: number, step: number): number[] {
  const waves = [0, 1, 2, 3].map((i) => ({ f: ((i + 1) * (0.6 + rnd())) / 90, p: rnd() * 7, a: height / (i + 1.4) }));
  const out: number[] = [];
  for (let x = 0; x < W; x += step) {
    const y = base + waves.reduce((n, w) => n + Math.sin(x * w.f + w.p) * w.a, 0);
    const q = Math.round(y / step) * step;
    for (let i = 0; i < step; i++) out.push(q);
  }
  return out;
}

export function paintLandscape(ctx: CanvasRenderingContext2D, seed: string, block: string, night: boolean) {
  const rnd = rng(seed);
  const pal = BLOCKS[block] ?? BLOCKS.meadow!;
  const shade = (hex: string, dl: number, dc = 0) => {
    const c = hexToLch(hex);
    return lchToHex({ l: Math.max(0.06, Math.min(0.98, c.l + dl)), c: Math.max(0, c.c + dc), h: c.h });
  };
  const skyTop = night ? shade(mix(pal.bg[1], "#141b3d", 0.72), -0.06) : pal.bg[1];
  const skyLow = night ? mix(pal.bg[1], "#2d2f5e", 0.5) : pal.bg[0];

  // Sky in bands with ordered dithering, so the gradient stays pixelated.
  const img = ctx.createImageData(W, H);
  const A = hexToRgb(skyTop);
  const B = hexToRgb(skyLow);
  const bayer = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const d = (bayer[(y % 4) * 4 + (x % 4)]! / 16 - 0.5) / 9;
      const t = Math.round(Math.min(1, Math.max(0, y / (H * 0.8) + d)) * 9) / 9;
      const i = (y * W + x) * 4;
      for (let k = 0; k < 3; k++) img.data[i + k] = A[k]! + (B[k]! - A[k]!) * t;
      img.data[i + 3] = 255;
    }
  ctx.putImageData(img, 0, 0);

  if (night)
    for (let i = 0; i < 60; i++) {
      ctx.fillStyle = `rgba(255,255,255,${(0.25 + rnd() * 0.6).toFixed(2)})`;
      ctx.fillRect(Math.floor(rnd() * W), Math.floor(rnd() * H * 0.55), 1, 1);
    }
  // Square sun or moon
  const sx = Math.floor(W * (0.62 + rnd() * 0.25));
  const sy = Math.floor(14 + rnd() * 16);
  ctx.fillStyle = night ? "rgba(214,224,255,.16)" : "rgba(255,248,214,.35)";
  ctx.fillRect(sx - 3, sy - 3, 20, 20);
  ctx.fillStyle = night ? "#dfe6ff" : "#fff6d2";
  ctx.fillRect(sx, sy, 14, 14);
  if (night) {
    ctx.fillStyle = "#b9c4ea";
    ctx.fillRect(sx + 3, sy + 3, 3, 3);
    ctx.fillRect(sx + 9, sy + 7, 2, 3);
  }
  // Flat clouds
  ctx.fillStyle = night ? "rgba(190,200,235,.14)" : "rgba(255,255,255,.62)";
  for (let i = 0; i < 6; i++) {
    const cx = Math.floor(rnd() * W);
    const cy = Math.floor(12 + rnd() * 34);
    const w = 20 + Math.floor(rnd() * 10) * 4;
    ctx.fillRect(cx, cy, w, 4);
    ctx.fillRect(cx + 8, cy - 4, w - 20, 4);
  }

  const dim = night ? -0.24 : 0;
  const layer = (base: number, height: number, step: number, haze: number, trees: boolean) => {
    const line = ridge(rnd, base, height, step);
    const top = mix(shade(pal.top[0]!, dim), skyLow, haze);
    const top2 = mix(shade(pal.top[1]!, dim), skyLow, haze);
    const side = mix(shade(pal.side[0]!, dim - 0.03), skyLow, haze);
    const side2 = mix(shade(pal.side[1]!, dim - 0.05), skyLow, haze);
    if (trees) {
      const leaf = mix(shade(pal.top[1]!, dim - 0.1, 0.02), skyLow, haze);
      const leaf2 = mix(shade(pal.top[0]!, dim - 0.04, 0.02), skyLow, haze);
      const trunk = mix(shade(pal.side[1]!, dim - 0.1), skyLow, haze);
      for (let x = 6; x < W - 10; x += 9 + Math.floor(rnd() * 26)) {
        const y = line[x]!;
        const tall = step * (2 + Math.floor(rnd() * 3));
        ctx.fillStyle = trunk;
        ctx.fillRect(x, y - tall, step, tall);
        ctx.fillStyle = leaf;
        ctx.fillRect(x - step, y - tall - step * 2, step * 3, step * 2);
        ctx.fillRect(x, y - tall - step * 3, step, step);
        ctx.fillStyle = leaf2;
        ctx.fillRect(x - step, y - tall - step * 2, step, step);
      }
    }
    for (let x = 0; x < W; x += step) {
      const y = line[x]!;
      ctx.fillStyle = side;
      ctx.fillRect(x, y, step, H - y);
      for (let yy = y + step; yy < H; yy += step)
        if (rnd() < 0.22) {
          ctx.fillStyle = side2;
          ctx.fillRect(x, yy, step, step);
        }
      ctx.fillStyle = rnd() < 0.7 ? top : top2;
      ctx.fillRect(x, y, step, step);
    }
  };
  layer(66, 13, 2, 0.62, false);
  layer(80, 11, 3, 0.34, true);
  layer(98, 8, 4, 0, true);
}

export function Landscape(props: { seed: string; block: string; night?: boolean; class?: string }) {
  let el!: HTMLCanvasElement;
  onMount(() => {
    const ctx = el.getContext("2d", { alpha: false })!;
    createEffect(() => paintLandscape(ctx, props.seed, props.block, props.night ?? false));
  });
  return <canvas ref={el} width={W} height={H} class={`pixelated ${props.class ?? ""}`} aria-hidden="true" />;
}
