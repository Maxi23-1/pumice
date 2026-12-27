// Who clashes with whom, as a small picture. Only worth it when there is more than one pair.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { Finding } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useInst } from "../data";
import { EntryIcon, Section } from "../parts";
import { TONES } from "./act";

const W = 640;
const ROW = 58;

interface Node {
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

export function Knots(props: { findings: Finding[] }) {
  const d = useInst();
  const [over, setOver] = createSignal<string>();
  const g = createMemo(() => layout(props.findings));
  const lit = (l: { from: Node; to: Node }) => !over() || l.from.path === over() || l.to.path === over();
  return (
    <Show when={g().lines.length > 1}>
      <Section title={t("check.picture")}>
        <div class="card cmp-knots" style={{ "--rows": `${g().height}px` }} role="img" aria-label={g().lines.map((l) => `${l.from.name} – ${l.to.name}`).join(", ")}>
          <svg viewBox={`0 0 ${W} ${g().height}`} preserveAspectRatio="none" aria-hidden="true">
            <For each={g().lines}>
              {(l) => {
                // Both in the same column: go around on the inside.
                const bend = () => (l.from.x === l.to.x ? (l.from.x < W / 2 ? 120 : -120) : (l.to.x - l.from.x) / 2);
                return (
                  <path
                    data-tone={l.tone}
                    data-dim={lit(l) ? undefined : ""}
                    d={`M${l.from.x} ${l.from.y} C${l.from.x + bend()} ${l.from.y} ${l.from.x === l.to.x ? l.to.x + bend() : l.to.x - bend()} ${l.to.y} ${l.to.x} ${l.to.y}`}
                    vector-effect="non-scaling-stroke"
                  />
                );
              }}
            </For>
          </svg>
          <For each={g().nodes}>
            {(n) => (
              <div class="cmp-node" data-side={n.x < W / 2 ? "start" : "end"} style={{ top: `${n.y}px` }} onPointerEnter={() => setOver(n.path)} onPointerLeave={() => setOver()}>
                <EntryIcon url={d.item(n.path)?.iconUrl} name={n.name} size={30} />
                <span class="truncate">{n.name}</span>
              </div>
            )}
          </For>
        </div>
      </Section>
    </Show>
  );
}
