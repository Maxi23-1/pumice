// The player model: which box each part of the body is, and where its faces lie in the 64x64 skin.
//
// Units are skin pixels. The player looks towards +z, +x is their left hand, the feet stand on y = 0.
import type { SkinVariant } from "../../api/types";

export type { SkinVariant };
export type Vec3 = [number, number, number];
export type FaceName = "top" | "bottom" | "right" | "front" | "left" | "back";
export type PartName = "head" | "body" | "rightArm" | "leftArm" | "rightLeg" | "leftLeg";
/** 0 is the skin itself, 1 the outer parts drawn over it: hat, jacket, sleeves, trousers. */
export type Layer = 0 | 1;

export interface Box {
  /** Corner of the unfolded box in the texture. */
  uv: [number, number];
  /** Width, height and depth, as drawn in the texture. */
  size: Vec3;
  /** Lowest corner, relative to the joint. */
  min: Vec3;
  /** How much bigger than drawn, on every side. */
  grow: number;
  /** Index of the joint that moves it. */
  joint: number;
  /** Drawn as if seen in a mirror, like the right wing. */
  flip?: boolean;
}

export const PARTS: PartName[] = ["head", "body", "rightArm", "leftArm", "rightLeg", "leftLeg"];
export const FACES: FaceName[] = ["top", "bottom", "right", "front", "left", "back"];

/** Where each joint sits: the six parts, then the cape and the two wings. */
export const JOINTS: Vec3[] = [
  [0, 24, 0],
  [0, 24, 0],
  [-5, 22, 0],
  [5, 22, 0],
  [-2, 12, 0],
  [2, 12, 0],
  [0, 24, -2.4],
  [5, 24, -2.4],
  [-5, 24, -2.4],
];

const CORNERS: [[number, number], [number, number]][] = [
  [[0, 0], [32, 0]],
  [[16, 16], [16, 32]],
  [[40, 16], [40, 32]],
  [[32, 48], [48, 48]],
  [[0, 16], [0, 32]],
  [[16, 48], [0, 48]],
];
// All a little different, so that no two outer faces share a plane and flicker.
const GROW = [0.5, 0.28, 0.25, 0.25, 0.24, 0.22];

/** Boxes of the skin: six parts, then their six outer layers. */
export function skinBoxes(variant: SkinVariant): Box[] {
  const arm = variant === "slim" ? 3 : 4;
  const shape: { size: Vec3; min: Vec3 }[] = [
    { size: [8, 8, 8], min: [-4, 0, -4] },
    { size: [8, 12, 4], min: [-4, -12, -2] },
    { size: [arm, 12, 4], min: [1 - arm, -10, -2] },
    { size: [arm, 12, 4], min: [-1, -10, -2] },
    { size: [4, 12, 4], min: [-2, -12, -2] },
    { size: [4, 12, 4], min: [-2, -12, -2] },
  ];
  return ([0, 1] as Layer[]).flatMap((layer) => shape.map((s, i) => ({ ...s, uv: CORNERS[i]![layer], grow: layer * GROW[i]!, joint: i })));
}

/** The cape and the wings use the 64x32 cape texture. */
export const CAPE_BOX: Box = { uv: [0, 0], size: [10, 16, 1], min: [-5, -16, 0], grow: 0, joint: 6 };
export const WING_BOXES: Box[] = [
  { uv: [22, 0], size: [10, 20, 2], min: [-10, -20, -2], grow: 0.4, joint: 7 },
  { uv: [22, 0], size: [10, 20, 2], min: [-10, -20, -2], grow: 0.4, joint: 8, flip: true },
];

/** x, y, width and height of a face in the texture. */
export function faceRect({ uv: [u, v], size: [w, h, d] }: Pick<Box, "uv" | "size">, f: FaceName): [number, number, number, number] {
  const flat = f === "top" || f === "bottom";
  const x = { top: d, bottom: d + w, right: 0, front: d, left: d + w, back: 2 * d + w }[f];
  return [u + x, flat ? v : v + d, f === "right" || f === "left" ? d : w, flat ? d : h];
}

/** Top left corner of a face in space, and where the texture's right and down lead from there. */
export function faceFrame(b: Box, f: FaceName): { at: Vec3; right: Vec3; down: Vec3 } {
  const [x, y, z] = b.min.map((v) => v - b.grow) as Vec3;
  const [w, h, d] = b.size.map((v) => v + 2 * b.grow) as Vec3;
  const down: Vec3 = [0, -h, 0];
  const deep: Vec3 = [0, 0, d];
  const wide: Vec3 = [w, 0, 0];
  const [at, right, below]: Vec3[] = {
    front: [[x, y + h, z + d], wide, down],
    back: [[x + w, y + h, z], [-w, 0, 0], down],
    right: [[x, y + h, z], deep, down],
    left: [[x + w, y + h, z + d], [0, 0, -d], down],
    top: [[x, y + h, z], wide, deep],
    bottom: [[x, y, z], wide, deep],
  }[f] as Vec3[];
  return { at: at!, right: right!, down: below! };
}

// ---- pixels ----------------------------------------------------------------------------------

/** What one pixel of the skin is. `i` and `j` count from the top left corner of the face. */
export interface Texel {
  part: number;
  layer: Layer;
  face: FaceName;
  i: number;
  j: number;
}

/** A table of all 4096 pixels. Pixels that no face shows are undefined. */
export function texelTable(variant: SkinVariant): (Texel | undefined)[] {
  const out: (Texel | undefined)[] = Array(4096).fill(undefined);
  skinBoxes(variant).forEach((b, n) => {
    for (const face of FACES) {
      const [x, y, w, h] = faceRect(b, face);
      for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) out[(y + j) * 64 + x + i] = { part: n % 6, layer: n < 6 ? 0 : 1, face, i, j };
    }
  });
  return out;
}

const OTHER_PART = [0, 1, 3, 2, 5, 4];
const OTHER_FACE: Record<FaceName, FaceName> = { top: "top", bottom: "bottom", front: "front", back: "back", left: "right", right: "left" };

/** The pixel on the other half of the body, as [x, y]. */
export function mirrored(t: Texel, variant: SkinVariant): [number, number] {
  const box = skinBoxes(variant)[OTHER_PART[t.part]! + 6 * t.layer]!;
  const [x, y, w] = faceRect(box, OTHER_FACE[t.face]);
  return [x + w - 1 - t.i, y + t.j];
}

// ---- finding what is under the pointer ---------------------------------------------------------

export interface Hit {
  /** Pixel of the skin. */
  x: number;
  y: number;
  part: number;
  layer: Layer;
  face: FaceName;
  distance: number;
}

/** Where a ray given in the space of the joint enters a box, or undefined. */
export function hitBox(b: Box, from: Vec3, dir: Vec3): { distance: number; face: FaceName; x: number; y: number } | undefined {
  let near = -Infinity;
  let far = Infinity;
  let axis = 0;
  for (let a = 0; a < 3; a++) {
    const lo = b.min[a]! - b.grow;
    const hi = b.min[a]! + b.size[a]! + b.grow;
    if (Math.abs(dir[a]!) < 1e-9) {
      if (from[a]! < lo || from[a]! > hi) return undefined;
      continue;
    }
    const t0 = (lo - from[a]!) / dir[a]!;
    const t1 = (hi - from[a]!) / dir[a]!;
    if (Math.min(t0, t1) > near) {
      near = Math.min(t0, t1);
      axis = a;
    }
    far = Math.min(far, Math.max(t0, t1));
  }
  if (near > far || near < 0) return undefined;
  const face = ([["right", "left"], ["bottom", "top"], ["back", "front"]] as const)[axis]![dir[axis]! < 0 ? 1 : 0]!;
  const { at, right, down } = faceFrame(b, face);
  const p = at.map((v, a) => from[a]! + dir[a]! * near - v) as Vec3;
  // Projected on the two edges of the face: 0 to 1 from its top left corner.
  const along = (e: Vec3) => (p[0] * e[0] + p[1] * e[1] + p[2] * e[2]) / (e[0] ** 2 + e[1] ** 2 + e[2] ** 2);
  const [x, y, w, h] = faceRect(b, face);
  const cell = (f: number, n: number) => Math.min(n - 1, Math.max(0, Math.floor(f * n)));
  return { distance: near, face, x: x + cell(along(right), w), y: y + cell(along(down), h) };
}
