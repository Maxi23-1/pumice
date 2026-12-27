// A half painted block with a brush, in pixels.
import { For } from "solid-js";
import { BLOCKS } from "../../../ui/art";

const rnd = (n: number) => {
  const x = Math.sin(n * 91.7 + 47.3) * 43758.5453;
  return x - Math.floor(x);
};
const BRUSH = ["......dd", ".....dwd", "....dwd.", "...dwd..", "..mmd...", ".mhm....", "chc.....", "cc......"];

export function PaintArt() {
  const cells = Array.from({ length: 144 }, (_, i) => {
    const [x, y] = [i % 12, Math.floor(i / 12)];
    // The colour ends where the brush is.
    const done = x + y * 0.8 + rnd(i) * 1.6 < 11;
    const r = rnd(i + 200);
    return { x, y, fill: BLOCKS[done ? (y < 4 && x < 7 ? "petal" : "geode") : "stone"]?.top[r < 0.55 ? 0 : r < 0.82 ? 1 : 2] ?? "var(--p-raise)" };
  });
  const tone: Record<string, string> = { d: BLOCKS.ember!.top[2]!, w: BLOCKS.ember!.top[0]!, m: "var(--p-ink-3)", h: "var(--p-ink-2)", c: BLOCKS.petal!.top[0]! };
  return (
    <svg class="tx-art" viewBox="0 0 250 200" aria-hidden="true" shape-rendering="crispEdges">
      <rect x="33" y="28" width="144" height="144" fill="rgb(0 0 0 / 0.25)" />
      <For each={cells}>{(c) => <rect x={26 + c.x * 12} y={20 + c.y * 12} width="12.2" height="12.2" fill={c.fill} />}</For>
      <path d="M26 20h144v6H26z M26 20h6v144h-6z" fill="rgb(255 255 255 / 0.18)" />
      <g transform="translate(128 54)">
        <For each={BRUSH.flatMap((row, y) => [...row].map((k, x) => ({ k, x, y }))).filter((c) => c.k !== ".")}>{(c) => <rect x={c.x * 13} y={c.y * 13} width="13.2" height="13.2" fill={tone[c.k]} />}</For>
      </g>
    </svg>
  );
}
