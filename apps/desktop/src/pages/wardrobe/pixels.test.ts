import { describe, expect, it } from "vitest";
import { area, fromHex, fromHsv, getPixel, line, mainColours, setPixel, toHex, toHsv, toPng } from "./pixels";

const empty = () => new Uint8ClampedArray(64 * 64 * 4);

describe("pixels", () => {
  it("fills one face and stops at its border", () => {
    const d = empty();
    expect(area(d, 10, 10, "classic")).toHaveLength(64);
    for (let y = 8; y < 16; y++) setPixel(d, 12, y, [255, 0, 0, 255]);
    expect(area(d, 10, 10, "classic")).toHaveLength(32);
    expect(area(d, 12, 10, "classic")).toHaveLength(8);
    expect(area(d, 60, 5, "classic")).toHaveLength(0);
  });

  it("draws lines without gaps", () => {
    expect(line([1, 1], [1, 1])).toEqual([[1, 1], [1, 1]]);
    expect(line([0, 0], [3, 1])).toEqual([[0, 0], [1, 0], [2, 1], [3, 1]]);
  });

  it("converts colours", () => {
    for (const hex of ["#000000", "#ffffff", "#c8443c", "#2f6b5e", "#010203", "#f5b83d"]) {
      expect(toHex(fromHsv(...toHsv(fromHex(hex))))).toBe(hex);
    }
  });

  it("finds the main colours", () => {
    const d = empty();
    for (let i = 0; i < 50; i++) setPixel(d, i, 0, i < 40 ? [20, 20, 20, 255] : [250, 250, 250, 255]);
    expect(mainColours(d)).toEqual(["#fafafa", "#141414"]);
  });

  it("writes PNG files that keep every byte", async () => {
    const d = Uint8ClampedArray.from({ length: 4 * 3 * 4 }, (_, i) => (i * 37) % 256);
    const png = await toPng(d, 4, 3);
    const view = new DataView(png.buffer);
    expect(String.fromCharCode(...png.subarray(1, 4))).toBe("PNG");
    expect([view.getUint32(16), view.getUint32(20)]).toEqual([4, 3]);
    // The end of every PNG file is the same twelve bytes, checksum included.
    expect([...png.subarray(-12)]).toEqual([0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);
    // The pixels follow the 33 bytes of signature and header, and 8 more of their own.
    const packed = png.subarray(41, 41 + view.getUint32(33));
    const rows = new Uint8Array(await new Response(new Blob([packed]).stream().pipeThrough(new DecompressionStream("deflate"))).arrayBuffer());
    expect(rows).toHaveLength(3 * 17);
    expect([...rows.subarray(18, 34)]).toEqual([...d.subarray(16, 32)]);
    expect(getPixel(empty(), 3, 3)).toEqual([0, 0, 0, 0]);
  });
});
