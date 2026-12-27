// Where the mods stand in the picture of who clashes with whom.
import type { Finding } from "../../../api/types";
import { TONES } from "./tones";

export const W = 640;
const ROW = 58;

export interface Node {
  path: string;
  name: string;
  x: number;
  y: number;
}

/** Every pair of mods with a finding between them, the busiest mods in the middle. */
export function layout(findings: Finding[]) {
  const pairs = findings.flatMap((f) => (f.mods.length === 2 ? [{ a: f.mods[0]!, b: f.mods[1]!, tone: TONES[f.certainty] }] : []));
  const ties = new Map<string, number>();
  for (const p of pairs) for (const m of [p.a, p.b]) ties.set(m.path, (ties.get(m.path) ?? 0) + 1);
  // Two columns: a mod goes to the side where the fewest of its partners are.
  const side = new Map<string, 0 | 1>();
  const order = [...ties].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([path]) => path);
  for (const path of order) {
    const partners = pairs.flatMap((p) => (p.a.path === path ? [p.b.path] : p.b.path === path ? [p.a.path] : []));
    const right = partners.filter((x) => side.get(x) === 1).length;
    const left = partners.filter((x) => side.get(x) === 0).length;
    side.set(path, right > left ? 0 : left > right ? 1 : [...side.values()].filter((s) => s === 0).length <= side.size / 2 ? 0 : 1);
  }
  const names = new Map(pairs.flatMap((p) => [p.a, p.b]).map((m) => [m.path, m.name]));
  const columns = [0, 1].map((s) => order.filter((p) => side.get(p) === s));
  const rows = Math.max(...columns.map((c) => c.length), 1);
  const nodes = new Map<string, Node>();
  columns.forEach((list, s) => list.forEach((path, i) => nodes.set(path, { path, name: names.get(path)!, x: s ? W - 200 : 200, y: ((i + 0.5) * rows * ROW) / list.length })));
  const lines = pairs.map((p) => ({ from: nodes.get(p.a.path)!, to: nodes.get(p.b.path)!, tone: p.tone }));
  return { nodes: [...nodes.values()], lines, height: rows * ROW };
}
