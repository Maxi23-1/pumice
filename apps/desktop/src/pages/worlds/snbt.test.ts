import { describe, expect, it } from "vitest";
import { check, fromPreview, parseSnbt, printSnbt, SnbtError, type Tag, toValue } from "./snbt";

describe("snbt", () => {
  it("reads and writes every kind", () => {
    const text = `{a:9223372036854775807L,b:[1.5f,-2f],c:[B;1b,0],d:{"e f":'x"y',g:[]},h:true,i:-3s,j:1e3,"minecraft:k":[I;1,2],l:diamond_sword,m:0.5}`;
    const tag = parseSnbt(text);
    const again = parseSnbt(printSnbt(tag));
    expect(again).toEqual(tag);
    const t = Object.fromEntries(tag.value as [string, Tag][]);
    expect(t.a).toEqual({ kind: "long", value: "9223372036854775807" });
    expect(t.h).toEqual({ kind: "byte", value: "1" });
    expect(t.j!.kind).toBe("double");
    expect(t.l).toEqual({ kind: "string", value: "diamond_sword" });
    expect(toValue(t.a!)).toEqual({ type: "long", value: "9223372036854775807" });
    expect(toValue(t.c!)).toEqual({ snbt: "[B; 1b, 0b]" });
  });
  it("says where it fails", () => {
    for (const bad of ["{a:}", "{a:1", "[1,", '"x', "{a 1}", "300b", "[I;x]", "1 2", ""]) expect(() => parseSnbt(bad), bad).toThrow(SnbtError);
  });
  it("checks ranges", () => {
    expect(check("byte", "128")).toBe("range");
    expect(check("int", "1.5")).toBe("number");
    expect(check("long", "-9223372036854775808")).toBeUndefined();
    expect(check("float", "")).toBe("number");
  });
  it("reads previews", () => {
    expect(fromPreview("double", "15.0d").value).toBe("15.0");
    expect(fromPreview("string", "ends in…")).toEqual({ value: "ends in…", cut: false });
    expect(fromPreview("string", `${"x".repeat(160)}…`).cut).toBe(true);
  });
});
