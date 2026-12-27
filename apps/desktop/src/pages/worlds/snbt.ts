// The text form of NBT, as used in commands: `{id:"minecraft:stone",Count:3b}`.
import type { NbtValue, TagKind } from "../../api/types";

export interface Tag {
  kind: TagKind;
  /** Text for simple values, items for lists and arrays, entries for compounds. */
  value: string | Tag[] | [string, Tag][];
}

export class SnbtError extends Error {
  constructor(
    public reason: "end" | "value" | "number" | "expected" | "mixed" | "range",
    public at: number,
    public what = "",
  ) {
    super(`${reason} ${what} at ${at}`);
  }
}

const SUFFIX: Record<string, TagKind> = { b: "byte", s: "short", l: "long", f: "float", d: "double", i: "int" };
export const RANGE: Partial<Record<TagKind, [bigint, bigint]>> = {
  byte: [-128n, 127n],
  short: [-32768n, 32767n],
  int: [-2147483648n, 2147483647n],
  long: [-9223372036854775808n, 9223372036854775807n],
};
export const isContainer = (k: TagKind) => k === "compound" || k === "list" || k.endsWith("_array");
export const itemKindOf = (k: TagKind): TagKind | undefined => ({ byte_array: "byte", int_array: "int", long_array: "long" })[k as string] as TagKind | undefined;

export function parseSnbt(text: string): Tag {
  let i = 0;
  const skip = () => {
    while (/\s/.test(text[i] ?? "")) i++;
  };
  const expect = (c: string) => {
    skip();
    if (text[i] !== c) throw new SnbtError(i >= text.length ? "end" : "expected", i, c);
    i++;
  };
  const quoted = (): string => {
    const q = text[i++]!;
    let out = "";
    for (;;) {
      const c = text[i++];
      if (c === undefined) throw new SnbtError("end", i, q);
      if (c === q) return out;
      if (c !== "\\") {
        out += c;
        continue;
      }
      const e = text[i++] ?? "";
      const len = { u: 4, x: 2, U: 8 }[e];
      if (len) {
        const hex = text.slice(i, i + len);
        if (!/^[0-9a-f]+$/i.test(hex) || hex.length !== len) throw new SnbtError("value", i);
        out += String.fromCodePoint(parseInt(hex, 16));
        i += len;
      } else out += ({ n: "\n", t: "\t", r: "\r", b: "\b", f: "\f", s: " " } as Record<string, string>)[e] ?? e;
    }
  };
  const bare = () => {
    const from = i;
    while (/[\w.+-]/.test(text[i] ?? "")) i++;
    return text.slice(from, i);
  };
  const scalar = (word: string, at: number): Tag => {
    if (!word) throw new SnbtError(at >= text.length ? "end" : "value", at);
    if (word === "true" || word === "false") return { kind: "byte", value: word === "true" ? "1" : "0" };
    const m = word.match(/^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)([bslfdi])?$/i);
    if (m) {
      const whole = /^[+-]?\d+$/.test(m[1]!);
      const kind: TagKind = m[2] ? SUFFIX[m[2].toLowerCase()]! : whole ? "int" : "double";
      if (whole || kind === "float" || kind === "double") {
        const problem = check(kind, m[1]!);
        if (problem) throw new SnbtError("range", at, word);
        return { kind, value: m[1]!.replace(/^\+/, "") };
      }
    }
    return { kind: "string", value: word };
  };
  const value = (depth: number): Tag => {
    if (depth > 500) throw new SnbtError("value", i);
    skip();
    const c = text[i];
    if (c === "{") {
      i++;
      const entries: [string, Tag][] = [];
      for (;;) {
        skip();
        if (text[i] === "}") {
          i++;
          return { kind: "compound", value: entries };
        }
        const at = i;
        const name = text[i] === '"' || text[i] === "'" ? quoted() : bare();
        if (!name && text[at] !== '"' && text[at] !== "'") throw new SnbtError(at >= text.length ? "end" : "expected", at, "}");
        expect(":");
        const v = value(depth + 1);
        const old = entries.findIndex((e) => e[0] === name);
        if (old >= 0) entries[old] = [name, v];
        else entries.push([name, v]);
        skip();
        if (text[i] === ",") i++;
        else if (text[i] !== "}") throw new SnbtError(i >= text.length ? "end" : "expected", i, ", }");
      }
    }
    if (c === "[") {
      i++;
      skip();
      const array = text.slice(i).match(/^([BIL])\s*;/);
      if (array) i += array[0].length;
      const items: Tag[] = [];
      for (;;) {
        skip();
        if (text[i] === "]") {
          i++;
          break;
        }
        items.push(value(depth + 1));
        skip();
        if (text[i] === ",") i++;
        else if (text[i] !== "]") throw new SnbtError(i >= text.length ? "end" : "expected", i, ", ]");
      }
      if (array) {
        const kind = ({ B: "byte_array", I: "int_array", L: "long_array" } as const)[array[1] as "B"];
        const item = itemKindOf(kind)!;
        return {
          kind,
          value: items.map((x) => {
            if (typeof x.value !== "string" || check(item, x.value)) throw new SnbtError("mixed", i);
            return { kind: item, value: x.value };
          }),
        };
      }
      return { kind: "list", value: items };
    }
    if (c === '"' || c === "'") return { kind: "string", value: quoted() };
    const at = i;
    return scalar(bare(), at);
  };
  const out = value(0);
  skip();
  if (i < text.length) throw new SnbtError("expected", i, "");
  return out;
}

/** Is `text` a valid value of this kind? Returns the reason when it is not. */
export function check(kind: TagKind, text: string): "number" | "range" | undefined {
  if (kind === "string") return undefined;
  if (kind === "float" || kind === "double") return text.trim() !== "" && (Number.isFinite(Number(text)) || /^(NaN|[+-]?Infinity)$/i.test(text)) ? undefined : "number";
  if (!/^[+-]?\d+$/.test(text)) return "number";
  const [low, high] = RANGE[kind]!;
  const n = BigInt(text.replace(/^\+/, ""));
  return n >= low && n <= high ? undefined : "range";
}

const quote = (s: string) => `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n").replace(/\r/g, "\\r").replace(/\t/g, "\\t")}"`;
export const printName = (s: string) => (/^[A-Za-z0-9_+-]+$/.test(s) ? s : quote(s));
const END: Partial<Record<TagKind, string>> = { byte: "b", short: "s", long: "L", float: "f", double: "d" };
export const printScalar = (kind: TagKind, v: string) => (kind === "string" ? quote(v) : v + (END[kind] ?? ""));

export function printSnbt(tag: Tag, indent = ""): string {
  if (typeof tag.value === "string") return printScalar(tag.kind, tag.value);
  const inner = `${indent}  `;
  if (tag.kind === "compound") {
    const e = tag.value as [string, Tag][];
    return e.length ? `{\n${e.map(([k, v]) => `${inner}${printName(k)}: ${printSnbt(v, inner)}`).join(",\n")}\n${indent}}` : "{}";
  }
  const items = tag.value as Tag[];
  const head = ({ byte_array: "B; ", int_array: "I; ", long_array: "L; " } as Record<string, string>)[tag.kind] ?? "";
  if (!items.some((x) => isContainer(x.kind))) return `[${head}${items.map((x) => printSnbt(x)).join(", ")}]`;
  return `[\n${items.map((x) => inner + printSnbt(x, inner)).join(",\n")}\n${indent}]`;
}

/** What `nbt.apply` takes. Simple values travel as text with their type, so no long loses digits. */
export const toValue = (tag: Tag): NbtValue => (typeof tag.value === "string" ? { type: tag.kind, value: tag.value } : { snbt: printSnbt(tag) });

/** Read the short text the core sends for a simple value. Long strings come cut and need a second look. */
export function fromPreview(kind: TagKind, preview: string): { value: string; cut: boolean } {
  if (kind === "string") return { value: preview, cut: preview.endsWith("…") && [...preview].length > 160 };
  return { value: preview.replace(/[bsldf]$/i, ""), cut: false };
}
