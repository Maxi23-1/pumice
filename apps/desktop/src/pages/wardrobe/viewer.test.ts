import { describe, expect, it } from "vitest";
import { CAPE_BOX, faceRect, FACES, hitBox, JOINTS, mirrored, PARTS, skinBoxes, texelTable, type Vec3, WING_BOXES } from "./model";
import { boxVertices } from "./viewer";

const at = (part: string, layer = 0) => PARTS.indexOf(part as never) + 6 * layer;
const rect = (variant: "classic" | "slim", box: number, face: string) => faceRect(skinBoxes(variant)[box]!, face as never);

describe("skin layout", () => {
  it("puts faces where the game looks for them", () => {
    expect(rect("classic", at("head"), "front")).toEqual([8, 8, 8, 8]);
    expect(rect("classic", at("head", 1), "front")).toEqual([40, 8, 8, 8]);
    expect(rect("classic", at("head"), "top")).toEqual([8, 0, 8, 8]);
    expect(rect("classic", at("body"), "front")).toEqual([20, 20, 8, 12]);
    expect(rect("classic", at("body", 1), "back")).toEqual([32, 36, 8, 12]);
    expect(rect("classic", at("rightArm"), "front")).toEqual([44, 20, 4, 12]);
    expect(rect("classic", at("rightArm"), "back")).toEqual([52, 20, 4, 12]);
    expect(rect("classic", at("leftArm", 1), "front")).toEqual([52, 52, 4, 12]);
    expect(rect("classic", at("leftLeg"), "front")).toEqual([20, 52, 4, 12]);
    expect(rect("classic", at("rightLeg", 1), "left")).toEqual([8, 36, 4, 12]);
  });

  it("moves the faces of slim arms", () => {
    expect(rect("slim", at("rightArm"), "front")).toEqual([44, 20, 3, 12]);
    expect(rect("slim", at("rightArm"), "left")).toEqual([47, 20, 4, 12]);
    expect(rect("slim", at("rightArm"), "back")).toEqual([51, 20, 3, 12]);
    expect(rect("slim", at("leftArm"), "bottom")).toEqual([39, 48, 3, 4]);
    expect(rect("slim", at("head"), "front")).toEqual([8, 8, 8, 8]);
  });

  it("gives every pixel to at most one face", () => {
    for (const [variant, pixels] of [["classic", 3264], ["slim", 3136]] as const) {
      const area = skinBoxes(variant).flatMap((b) => FACES.map((f) => faceRect(b, f))).reduce((n, [, , w, h]) => n + w * h, 0);
      expect(texelTable(variant).filter(Boolean).length).toBe(area);
      expect(area).toBe(pixels);
    }
  });

  it("puts the cape and the wings in the cape texture", () => {
    expect(faceRect(CAPE_BOX, "front")).toEqual([1, 1, 10, 16]);
    expect(faceRect(WING_BOXES[0]!, "back")).toEqual([36, 2, 10, 20]);
  });

  it("mirrors left and right", () => {
    for (const variant of ["classic", "slim"] as const) {
      const table = texelTable(variant);
      table.forEach((t, i) => {
        if (!t) return;
        const [x, y] = mirrored(t, variant);
        const other = table[y * 64 + x]!;
        expect(other.layer).toBe(t.layer);
        const [bx, by] = mirrored(other, variant);
        expect(by * 64 + bx).toBe(i);
      });
      // The outer side of one arm is the outer side of the other.
      const t = table[20 * 64 + 40]!;
      expect([t.part, t.face, t.i]).toEqual([at("rightArm"), "right", 0]);
      const [x, y] = mirrored(t, variant);
      expect([table[y * 64 + x]!.part, table[y * 64 + x]!.face]).toEqual([at("leftArm"), "left"]);
    }
  });
});

describe("geometry", () => {
  it("fills 32 pixels of height and closes the gaps between parts", () => {
    const span = (axis: 0 | 1) => {
      const all = skinBoxes("classic").slice(0, 6).flatMap((b) => [JOINTS[b.joint]![axis] + b.min[axis], JOINTS[b.joint]![axis] + b.min[axis] + b.size[axis]]);
      return [Math.min(...all), Math.max(...all)];
    };
    expect(span(1)).toEqual([0, 32]);
    expect(span(0)).toEqual([-8, 8]);
  });

  it("faces outwards", () => {
    for (const b of [...skinBoxes("slim"), CAPE_BOX, ...WING_BOXES]) {
      const v = boxVertices(b, 0);
      expect(v.length).toBe(36 * 14);
      const side = b.flip ? -1 : 1;
      const middle = b.min.map((m, a) => (a ? 1 : side) * (m + b.size[a]! / 2));
      for (let t = 0; t < v.length; t += 42) {
        const p = (i: number) => v.slice(t + i * 14, t + i * 14 + 3) as Vec3;
        const normal = v.slice(t + 3, t + 6);
        const [a, c, d] = [p(0), p(1), p(2)];
        const [e, f] = [c.map((x, i) => x - a[i]!), d.map((x, i) => x - a[i]!)];
        const cross = [e[1]! * f[2]! - e[2]! * f[1]!, e[2]! * f[0]! - e[0]! * f[2]!, e[0]! * f[1]! - e[1]! * f[0]!];
        const dot = (x: number[], y: number[]) => x.reduce((n, k, i) => n + k * y[i]!, 0);
        expect(dot(cross, normal), "winding").toBeGreaterThan(0);
        expect(dot(normal, a.map((x, i) => x - middle[i]!)), "normal").toBeGreaterThan(0);
        expect(Math.hypot(...normal)).toBeCloseTo(1);
      }
    }
  });

  it("finds the pixel under a ray", () => {
    const head = skinBoxes("classic")[0]!;
    // Straight at the face, a little above the middle and to the right of the picture.
    const hit = hitBox(head, [0.5, 4.5, 50], [0, 0, -1])!;
    expect(hit).toMatchObject({ face: "front", x: 12, y: 11 });
    expect(hit.distance).toBeCloseTo(46);
    expect(hitBox(head, [-3.5, 50, -3.5], [0, -1, 0])).toMatchObject({ face: "top", x: 8, y: 0 });
    expect(hitBox(head, [3.5, 7.5, -50], [0, 0, 1])).toMatchObject({ face: "back", x: 24, y: 8 });
    expect(hitBox(head, [-50, 0.5, 3.5], [1, 0, 0])).toMatchObject({ face: "right", x: 7, y: 15 });
    expect(hitBox(head, [9, 4, 50], [0, 0, -1])).toBeUndefined();
    // Behind the eye.
    expect(hitBox(head, [0, 4, -50], [0, 0, -1])).toBeUndefined();
  });
});
