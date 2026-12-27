import { describe, expect, it } from "vitest";
import { degrees, optionName, rails } from "./model";

const e = (id: string, parent: string | null, branch = "main") => ({ id, parent, branch });
const color = (b: string) => (b === "main" ? 0 : 1);

describe("rails", () => {
  it("draws one straight line", () => {
    const r = rails([e("c", "b"), e("b", "a"), e("a", null)], "c", color, 0);
    expect(r.width).toBe(1);
    expect(r.rails.map((x) => x.lane)).toEqual([0, 0, 0]);
    expect(r.rails[2]).toEqual({ lane: 0, up: 0, pass: [], join: [] });
  });
  it("puts another branch next to the present one and joins where it started", () => {
    const r = rails([e("d", "b"), e("x", "a", "test"), e("b", "a"), e("a", null)], "d", color, 0);
    expect(r.width).toBe(2);
    expect(r.rails[1]).toEqual({ lane: 1, up: undefined, down: 1, pass: [[0, 0]], join: [] });
    expect(r.rails[2]!.pass).toEqual([[1, 1]]);
    expect(r.rails[3]!.join).toEqual([[1, 1]]);
  });
  it("keeps lane 0 for the present when it is older than another branch", () => {
    const r = rails([e("y", "x", "test"), e("x", "a", "test"), e("a", null)], "a", color, 0);
    expect(r.rails.map((x) => x.lane)).toEqual([1, 1, 0]);
    expect(r.rails[0]!.pass).toEqual([[0, 0]]);
  });
  it("uses a lane again after it ended, and survives gaps", () => {
    const r = rails([e("d", "c"), e("p", "gone", "t1"), e("c", "b"), e("q", "b", "t2"), e("b", null)], "d", color, 0);
    expect(r.rails.map((x) => x.lane)).toEqual([0, 1, 0, 1, 0]);
    expect(r.rails[1]!.down).toBeUndefined();
    expect(r.width).toBe(2);
  });
});

describe("options of the game", () => {
  it("shows the field of view as the game does", () => {
    expect(optionName("fov")).toBe("FOV");
    expect(["0.0", "0.25", "1.0", "-1.0"].map((v) => degrees("fov", v))).toEqual(["70°", "80°", "110°", "30°"]);
    // Old versions of the game wrote degrees, and other options are left alone.
    expect([degrees("fov", "85"), degrees("gamma", "0.5")]).toEqual([undefined, undefined]);
  });
});
