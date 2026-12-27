// Who clashes with whom, as a small picture. Only worth it when there is more than one pair.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { Finding } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { useInst } from "../data";
import { EntryIcon, Section } from "../parts";
import { layout, type Node, W } from "./layout";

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
