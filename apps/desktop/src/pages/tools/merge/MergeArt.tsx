// Three packs falling into one, drawn with pixels like everything else that decorates the app.
import { For } from "solid-js";
import { BLOCKS } from "../../../ui/art";

const rnd = (n: number) => {
  const x = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
};

/** An 8 by 8 texture in the colours of a block. `mix` picks another palette per cell. */
function Tile(props: { x: number; y: number; s: number; palettes: string[]; seed: number; tilt?: number; class?: string }) {
  const cells = () =>
    Array.from({ length: 64 }, (_, i) => {
      const cx = i % 8;
      const cy = Math.floor(i / 8);
      const quarter = props.palettes.length > 1 ? (cx + cy < 6 ? 0 : cx > cy ? 1 : 2) : 0;
      const p = BLOCKS[props.palettes[quarter % props.palettes.length]!]!;
      const r = rnd(props.seed * 64 + i);
      return { x: cx, y: cy, fill: p.top[r < 0.55 ? 0 : r < 0.82 ? 1 : 2]! };
    });
  const u = () => props.s / 8;
  return (
    <g class={props.class} transform={`translate(${props.x} ${props.y}) rotate(${props.tilt ?? 0} ${props.s / 2} ${props.s / 2})`}>
      <rect x="3" y="5" width={props.s} height={props.s} fill="rgb(0 0 0 / 0.28)" />
      <For each={cells()}>{(c) => <rect x={c.x * u()} y={c.y * u()} width={u() + 0.2} height={u() + 0.2} fill={c.fill} />}</For>
      <path d={`M0 0H${props.s}V${u()}H0z M0 0V${props.s}H${u()}V0z`} fill="rgb(255 255 255 / 0.18)" />
    </g>
  );
}

export function MergeArt() {
  return (
    <svg class="mg-art" viewBox="0 0 330 210" aria-hidden="true" shape-rendering="crispEdges">
      <Tile x={18} y={22} s={64} palettes={["petal"]} seed={1} />
      <Tile x={6} y={106} s={64} palettes={["gem"]} seed={2} />
      <Tile x={78} y={74} s={64} palettes={["ember"]} seed={3} />
      <g fill="var(--p-ink-3)">
        <For each={[0, 1, 2, 3]}>{(i) => <rect x={158 + i * 9} y={102} width="6" height="6" opacity={0.35 + i * 0.2} />}</For>
        <path d="M194 90h6v6h6v6h6v6h-6v6h-6v6h-6z" />
      </g>
      <Tile x={216} y={52} s={104} palettes={["petal", "gem", "ember"]} seed={4} />
    </svg>
  );
}
