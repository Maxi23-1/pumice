// Tiny chart kit in plain SVG. Colours come from the theme tokens.
import { createMemo, createSignal, createUniqueId, For, type JSX, Show } from "solid-js";
import { useWidth } from "./kit";

const path = (pts: [number, number][]) => pts.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`).join("");

export function Spark(props: { values: number[]; height?: number; color?: string }) {
  const id = createUniqueId();
  const h = () => props.height ?? 40;
  const pts = createMemo<[number, number][]>(() => {
    const v = props.values;
    if (v.length < 2) return [];
    const max = Math.max(...v);
    const min = Math.min(...v);
    const span = max - min || max || 1;
    return v.map((y, i) => [(i / (v.length - 1)) * 200, h() - 3 - ((y - min) / span) * (h() - 8)]);
  });
  return (
    <svg viewBox={`0 0 200 ${h()}`} preserveAspectRatio="none" width="100%" height={h()} style={{ color: props.color ?? "var(--p-accent-text)" }} aria-hidden="true">
      <linearGradient id={id} x2="0" y2="1">
        <stop stop-color="currentColor" stop-opacity=".3" />
        <stop offset="1" stop-color="currentColor" stop-opacity="0" />
      </linearGradient>
      <Show when={pts().length}>
        <path d={`${path(pts())}L200 ${h()}L0 ${h()}z`} fill={`url(#${id})`} />
        <path d={path(pts())} fill="none" stroke="currentColor" stroke-width="2" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
      </Show>
    </svg>
  );
}

export interface Series {
  name: string;
  color?: string;
  points: { x: number; y: number }[];
}

/** Line chart with a hover readout. */
export function LineChart(props: {
  series: Series[];
  height?: number;
  formatX: (x: number) => string;
  formatY: (y: number) => string;
  /** Vertical markers, such as "mods changed". */
  marks?: { x: number; label: string }[];
  zero?: boolean;
  label: string;
}) {
  const [ref, w] = useWidth();
  const [hover, setHover] = createSignal<number>();
  const H = () => props.height ?? 220;
  const pad = { l: 56, r: 12, t: 12, b: 26 };
  const all = createMemo(() => props.series.flatMap((s) => s.points));
  const box = createMemo(() => {
    const xs = all().map((p) => p.x);
    const ys = all().map((p) => p.y);
    const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
    let [y0, y1] = [props.zero === false ? Math.min(...ys) : 0, Math.max(...ys)];
    const step = nice((y1 - y0 || y1 || 1) / 4);
    y0 = Math.floor(y0 / step) * step;
    y1 = Math.ceil(y1 / step) * step || step;
    return { x0, x1: x1 === x0 ? x0 + 1 : x1, y0, y1, step };
  });
  const X = (x: number) => pad.l + ((x - box().x0) / (box().x1 - box().x0)) * (w() - pad.l - pad.r);
  const Y = (y: number) => pad.t + (1 - (y - box().y0) / (box().y1 - box().y0)) * (H() - pad.t - pad.b);
  const ticks = createMemo(() => {
    const out: number[] = [];
    for (let y = box().y0; y <= box().y1 + box().step / 2; y += box().step) out.push(y);
    return out;
  });
  const color = (i: number, s: Series) => s.color ?? ["var(--p-accent-text)", "var(--p-info)", "var(--p-ok)", "var(--p-danger)"][i % 4]!;
  const near = createMemo(() => {
    const x = hover();
    if (x === undefined || !all().length) return undefined;
    const target = all().reduce((a, b) => (Math.abs(b.x - x) < Math.abs(a.x - x) ? b : a)).x;
    return { x: target, rows: props.series.map((s, i) => ({ s, i, p: s.points.find((p) => p.x === target) })).filter((r) => r.p) };
  });
  const move = (e: PointerEvent) => {
    const r = (e.currentTarget as Element).getBoundingClientRect();
    const f = (e.clientX - r.left - pad.l) / (w() - pad.l - pad.r);
    setHover(box().x0 + f * (box().x1 - box().x0));
  };
  return (
    <div ref={ref} style={{ position: "relative", height: `${H()}px` }}>
      <Show when={w() > 0 && all().length}>
        <svg width={w()} height={H()} role="img" aria-label={props.label} onPointerMove={move} onPointerLeave={() => setHover()}>
          <g font-size="11" fill="var(--p-ink-3)">
            <For each={ticks()}>
              {(y) => (
                <>
                  <line x1={pad.l} x2={w() - pad.r} y1={Y(y)} y2={Y(y)} stroke="var(--p-line)" />
                  <text x={pad.l - 8} y={Y(y) + 4} text-anchor="end">
                    {props.formatY(y)}
                  </text>
                </>
              )}
            </For>
            <text x={pad.l} y={H() - 7}>
              {props.formatX(box().x0)}
            </text>
            <text x={w() - pad.r} y={H() - 7} text-anchor="end">
              {props.formatX(box().x1)}
            </text>
          </g>
          <For each={props.marks ?? []}>
            {(m) => (
              <line x1={X(m.x)} x2={X(m.x)} y1={pad.t} y2={H() - pad.b} stroke="var(--p-warn)" stroke-dasharray="4 4">
                <title>{m.label}</title>
              </line>
            )}
          </For>
          <For each={props.series}>
            {(s, i) => (
              <>
                <path d={path(s.points.map((p) => [X(p.x), Y(p.y)]))} fill="none" stroke={color(i(), s)} stroke-width="2.2" stroke-linejoin="round" />
                <Show when={s.points.length <= 40}>
                  <For each={s.points}>{(p) => <circle cx={X(p.x)} cy={Y(p.y)} r="3" fill={color(i(), s)} />}</For>
                </Show>
              </>
            )}
          </For>
          <Show when={near()}>{(n) => <line x1={X(n().x)} x2={X(n().x)} y1={pad.t} y2={H() - pad.b} stroke="var(--p-ink-3)" />}</Show>
        </svg>
        <Show when={near()}>
          {(n) => (
            <div
              class="tooltip"
              style={{ position: "absolute", top: "10px", left: X(n().x) > w() / 2 ? undefined : `${X(n().x) + 10}px`, right: X(n().x) > w() / 2 ? `${w() - X(n().x) + 10}px` : undefined }}
            >
              <div>{props.formatX(n().x)}</div>
              <For each={n().rows}>
                {(r) => (
                  <div class="num">
                    <Show when={props.series.length > 1}>{r.s.name}: </Show>
                    <b>{props.formatY(r.p!.y)}</b>
                  </div>
                )}
              </For>
            </div>
          )}
        </Show>
      </Show>
    </div>
  );
}

function nice(v: number): number {
  const p = 10 ** Math.floor(Math.log10(v));
  const n = v / p;
  return (n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10) * p;
}

/** Horizontal bars, for rankings. */
export function Bars(props: { items: { label: JSX.Element; value: number; text: string; onClick?: () => void }[]; max?: number }) {
  const max = () => props.max ?? Math.max(1, ...props.items.map((i) => i.value));
  return (
    <div class="col" style={{ gap: "10px" }}>
      <For each={props.items}>
        {(i) => (
          <button type="button" class="col" style={{ gap: "5px", width: "100%" }} onClick={i.onClick} tabindex={i.onClick ? 0 : -1}>
            <div class="row between gap-s">
              <span class="truncate">{i.label}</span>
              <span class="muted num">{i.text}</span>
            </div>
            <div class="progress">
              <i style={{ transform: `scaleX(${i.value / max()})` }} />
            </div>
          </button>
        )}
      </For>
    </div>
  );
}

/** Calendar heat map: one column per week, Monday first. */
export function Heatmap(props: { days: { day: string; value: number }[]; format: (d: string, v: number) => string }) {
  const max = createMemo(() => Math.max(1, ...props.days.map((d) => d.value)));
  const offset = createMemo(() => (props.days[0] ? (new Date(`${props.days[0].day}T12:00:00`).getDay() + 6) % 7 : 0));
  const level = (v: number) => (v <= 0 ? 0 : 0.25 + 0.75 * Math.sqrt(v / max()));
  return (
    <div style={{ display: "grid", "grid-template-rows": "repeat(7, 13px)", "grid-auto-flow": "column", "grid-auto-columns": "13px", gap: "3px", overflow: "auto hidden", "padding-bottom": "6px" }}>
      <For each={Array.from({ length: offset() })}>{() => <span />}</For>
      <For each={props.days}>
        {(d) => (
          <span
            title={props.format(d.day, d.value)}
            style={{ "border-radius": "3px", background: d.value > 0 ? `color-mix(in srgb, var(--p-accent) ${Math.round(level(d.value) * 100)}%, var(--p-raise))` : "var(--p-raise)" }}
          />
        )}
      </For>
    </div>
  );
}
