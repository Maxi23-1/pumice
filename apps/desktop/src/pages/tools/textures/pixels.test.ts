import { describe, expect, it } from "vitest";
import { blank, clear, copyOf, cut, fill, flip, fromHex, fromHsv, getAt, line, mainColours, NO_SHIFT, paste, type RGBA, scale, setAt, shift, toHex, toHsv, turn } from "./pixels";

const RED: RGBA = [255, 0, 0, 255];
const BLUE: RGBA = [0, 0, 255, 255];
const all = (b: { w: number; h: number }) => ({ x: 0, y: 0, w: b.w, h: b.h });

describe("pixels", () => {
  it("fills an area without leaving the picture of the animation", () => {
    const b = blank(4, 8);
    for (let x = 0; x < 4; x++) setAt(b, x, 2, BLUE);
    fill(b, { x: 0, y: 0, w: 4, h: 4 }, 0, 0, RED);
    expect(getAt(b, 3, 1)).toEqual(RED);
    expect(getAt(b, 0, 2)).toEqual(BLUE);
    expect(getAt(b, 0, 3)[3]).toBe(0);
    fill(b, { x: 0, y: 0, w: 4, h: 4 }, 0, 3, RED, true);
    expect(getAt(b, 2, 3)).toEqual(RED);
    expect(getAt(b, 0, 4)[3]).toBe(0);
  });
  it("moves pieces", () => {
    const b = blank(4, 4);
    setAt(b, 0, 0, RED);
    const piece = cut(b, { x: 0, y: 0, w: 2, h: 2 });
    clear(b, { x: 0, y: 0, w: 2, h: 2 });
    setAt(b, 3, 3, BLUE);
    paste(b, piece, 2, 2, all(b));
    expect(getAt(b, 2, 2)).toEqual(RED);
    expect(getAt(b, 3, 3)).toEqual(BLUE);
    paste(b, piece, -5, 9, all(b));
  });
  it("mirrors and turns", () => {
    const b = blank(3, 3);
    setAt(b, 0, 0, RED);
    flip(b, all(b));
    expect(getAt(b, 2, 0)).toEqual(RED);
    turn(b, all(b));
    expect(getAt(b, 2, 2)).toEqual(RED);
    flip(b, all(b), true);
    expect(getAt(b, 2, 0)).toEqual(RED);
  });
  it("changes size without blur, and back", () => {
    const b = blank(2, 4);
    setAt(b, 1, 3, RED);
    const big = scale(b, 8);
    expect([big.w, big.h]).toEqual([8, 16]);
    expect(getAt(big, 7, 12)).toEqual(RED);
    expect(getAt(big, 3, 15)[3]).toBe(0);
    expect(scale(big, 2).data).toEqual(b.data);
  });
  it("shifts colours and keeps greys grey", () => {
    const b = blank(2, 1);
    setAt(b, 0, 0, RED);
    setAt(b, 1, 0, [90, 90, 90, 200]);
    expect(shift(b, all(b), NO_SHIFT).data).toEqual(b.data);
    const s = shift(b, all(b), { hue: 240, strength: 0, light: 0 });
    expect(getAt(s, 0, 0)).toEqual(BLUE);
    expect(getAt(s, 1, 0)).toEqual([90, 90, 90, 200]);
    expect(getAt(shift(b, all(b), { hue: 0, strength: -100, light: 0 }), 0, 0)).toEqual([255, 255, 255, 255]);
    expect(getAt(shift(b, all(b), { hue: 0, strength: 0, light: -100 }), 0, 0)).toEqual([0, 0, 0, 255]);
    expect(copyOf(b).data).not.toBe(b.data);
  });
  it("draws lines and lists colours", () => {
    expect(line([0, 0], [3, 1])).toEqual([[0, 0], [1, 0], [2, 1], [3, 1]]);
    const b = blank(2, 1);
    setAt(b, 0, 0, [255, 255, 255, 255]);
    setAt(b, 1, 0, BLUE);
    expect(mainColours(b, all(b))).toEqual(["#0000ff", "#ffffff"]);
    for (const c of ["#12ab9f", "#ffffff", "#010203"]) expect(toHex(fromHsv(...toHsv(fromHex(c))))).toBe(c);
  });
});
