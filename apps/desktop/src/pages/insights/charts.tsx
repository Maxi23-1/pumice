// Charts that only this page needs. One colour carries amounts, and red or green only ever mean
// worse or better, always together with words.
import { createEffect, createMemo, createSignal, For, type JSX, onMount, Show } from "solid-js";
import { date, duration, language, t } from "../../lib/i18n";
import { useWidth } from "../../ui/kit";
import { dayKey, dayTime, median, weekday, weekOf, type Year } from "./data";
import { offsetOf, paintYear, type Terrain, UNIT } from "./terrain";

const names = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(language(), o);
/** A Monday, for names of weekdays. */
const MONDAY = new Date(2024, 0, 1, 12).getTime();
export const weekdayName = (i: number, style: "long" | "short" | "narrow" = "long") => names({ weekday: style }).format(MONDAY + i * 86_400_000);
export const monthName = (i: number, style: "long" | "short" = "long") => names({ month: style }).format(new Date(2024, i, 15));
export const hourName = (h: number) => names({ hour: "numeric" }).format(new Date(2024, 0, 1, h));

/** A small box that follows a mark. */
function Tip(props: { x: number; y: number; width: number; children: JSX.Element }) {
  const right = () => props.x > props.width / 2;
  return (
    <div
      class="tooltip in-tip"
      style={{ top: `${props.y}px`, left: right() ? undefined : `${props.x + 12}px`, right: right() ? `${props.width - props.x + 12}px` : undefined }}
    >
      {props.children}
    </div>
  );
}

// ---- the year as a landscape -----------------------------------------------------------------

const HERO: Omit<Terrain, "night"> = { width: 360, height: 112, sea: 100, peak: 8 };
export function YearLand(props: { year: Year; night: boolean }) {
  const [measure, w] = useWidth();
  const [at, setAt] = createSignal<number>();
  let canvas!: HTMLCanvasElement;
  const spec = () => ({ ...HERO, night: props.night });
  onMount(() => {
    const ctx = canvas.getContext("2d", { alpha: false })!;
    createEffect(() => paintYear(ctx, props.year.weeks, spec()));
  });
  const unit = () => (w() / HERO.width) * UNIT;
  const from = () => offsetOf(spec(), props.year.weeks.length);
  const start = (i: number) => {
    const first = dayTime(`${props.year.year}-01-01`);
    return Math.max(first, first + (i * 7 - weekday(first)) * 86_400_000);
  };
  return (
    <div
      ref={measure}
      class="in-land"
      onPointerMove={(e) => {
        const i = Math.floor((e.clientX - e.currentTarget.getBoundingClientRect().left) / unit()) - from();
        setAt(i >= 0 && i < props.year.weeks.length && i <= (props.year.now ?? 99) ? i : undefined);
      }}
      onPointerLeave={() => setAt()}
    >
      <canvas ref={canvas} width={HERO.width} height={HERO.height} class="pixelated" role="img" aria-label={t("insights.landLabel", { year: String(props.year.year) })} />
      <Show when={at() !== undefined}>
        <i class="in-week" style={{ transform: `translateX(${(from() + at()!) * unit()}px)`, width: `${unit()}px` }} />
        <Tip x={(from() + at()!) * unit() + unit() / 2} y={(w() / HERO.width) * 40} width={w()}>
          <div>{t("insights.weekOf", { day: date(start(at()!)) })}</div>
          <b>{props.year.weeks[at()!]! > 0 ? duration(props.year.weeks[at()!]!) : t("insights.notPlayed")}</b>
        </Tip>
      </Show>
    </div>
  );
}

// ---- calendar --------------------------------------------------------------------------------

const STEPS = [0.1, 0.3, 0.55, 0.8];
/** Every day of a year as a square. Darker or brighter means more time. */
export function Calendar(props: { year: Year; onPick: (day: string) => void }) {
  const [measure, w] = useWidth();
  const [at, setAt] = createSignal<number>();
  const LEFT = 34;
  const TOP = 20;
  const columns = () => props.year.weeks.length;
  const step = () => Math.max(9, Math.min(20, (w() - LEFT) / columns()));
  const today = dayKey(Date.now());
  const days = createMemo(() => {
    const y = props.year;
    const first = dayTime(`${y.year}-01-01`);
    const count = Math.round((dayTime(`${y.year}-12-31`) - first) / 86_400_000) + 1;
    // Half of the best day would leave most days pale, so steps come from the days themselves.
    const sorted = [...y.days.values()].sort((a, b) => a - b);
    const limits = STEPS.map((s) => sorted[Math.floor(s * sorted.length)] ?? 0);
    return Array.from({ length: count }, (_, i) => {
      const key = dayKey(first + i * 86_400_000);
      const secs = y.days.get(key) ?? 0;
      return { key, secs, col: weekOf(key), row: weekday(first + i * 86_400_000), level: secs ? limits.filter((l) => secs >= l).length || 1 : 0, later: key > today };
    });
  });
  const months = createMemo(() => Array.from({ length: 12 }, (_, m) => ({ m, col: weekOf(`${props.year.year}-${String(m + 1).padStart(2, "0")}-01`) })));
  const cell = () => days()[at() ?? -1];
  const move = (d: number) => {
    const list = days();
    const last = list.findLastIndex((x) => !x.later);
    setAt(Math.min(last, Math.max(0, at() === undefined ? last : at()! + d)));
  };
  const find = (e: MouseEvent) => {
    const n = (e.target as Element).getAttribute("data-n");
    return n === null ? undefined : Number(n);
  };
  return (
    <div
      ref={measure}
      class="in-cal"
      role="group"
      tabindex={0}
      aria-label={t("insights.calendar")}
      onPointerOver={(e) => setAt(find(e))}
      onPointerLeave={() => setAt()}
      onBlur={() => setAt()}
      onClick={(e) => {
        const n = find(e);
        if (n !== undefined && days()[n]!.secs) props.onPick(days()[n]!.key);
      }}
      onKeyDown={(e) => {
        const d = { ArrowUp: -1, ArrowDown: 1, ArrowLeft: -7, ArrowRight: 7 }[e.key];
        if (d) move(d);
        else if (e.key === "Enter" && cell()?.secs) props.onPick(cell()!.key);
        else return;
        e.preventDefault();
      }}
    >
      <Show when={w() > 0}>
        <svg width={LEFT + step() * columns()} height={TOP + step() * 7} aria-hidden="true">
          <For each={months()}>
            {(m) => (
              <text x={LEFT + m.col * step() + (m.m && step() * 0.4)} y="11">
                {monthName(m.m, "short")}
              </text>
            )}
          </For>
          <For each={[0, 2, 4, 6]}>
            {(d) => (
              <text x="0" y={TOP + d * step() + step() / 2 + 3}>
                {weekdayName(d, "short")}
              </text>
            )}
          </For>
          <For each={days()}>
            {(d, i) => (
              <rect
                data-n={d.later ? undefined : i()}
                data-level={d.later ? "later" : d.level}
                x={LEFT + d.col * step()}
                y={TOP + d.row * step()}
                width={step() - 3}
                height={step() - 3}
              />
            )}
          </For>
          <Show when={cell()}>
            {(c) => <rect class="ring" x={LEFT + c().col * step() - 1.5} y={TOP + c().row * step() - 1.5} width={step()} height={step()} />}
          </Show>
        </svg>
      </Show>
      <Show when={cell()}>
        {(c) => (
          <Tip x={LEFT + c().col * step() + step() / 2} y={TOP + c().row * step() - 6} width={w()}>
            <div aria-live="polite">
              {date(dayTime(c().key))}
              <br />
              <b>{c().secs ? duration(c().secs) : t("insights.notPlayed")}</b>
            </div>
          </Tip>
        )}
      </Show>
      <div class="in-scale" aria-hidden="true">
        {t("insights.less")}
        <For each={[0, 1, 2, 3, 4]}>{(l) => <i data-level={l} />}</For>
        {t("insights.more")}
      </div>
    </div>
  );
}

// ---- columns ---------------------------------------------------------------------------------

/** Thin columns with a label below some of them. The strongest one is highlighted. */
export function Columns(props: { values: number[]; name: (i: number) => string; tick: (i: number, room: number) => string | undefined; label: string; height?: number }) {
  const max = () => Math.max(1, ...props.values);
  const best = () => props.values.indexOf(max());
  const [at, setAt] = createSignal<number>();
  const [measure, w] = useWidth();
  return (
    <div ref={measure} class="in-columns" role="img" aria-label={props.label} onPointerLeave={() => setAt()}>
      <div style={{ height: `${props.height ?? 92}px` }}>
        <For each={props.values}>
          {(v, i) => (
            <span onPointerEnter={() => setAt(i())}>
              <i data-best={i() === best() ? "" : undefined} style={{ height: `${Math.max(v ? 3 : 1, (v / max()) * 100)}%` }} />
            </span>
          )}
        </For>
      </div>
      <div class="ticks">
        <For each={props.values}>{(_, i) => <span>{props.tick(i(), w() / props.values.length)}</span>}</For>
      </div>
      <Show when={at() !== undefined}>
        <Tip x={((at()! + 0.5) / props.values.length) * w()} y={-4} width={w()}>
          <div>{props.name(at()!)}</div>
          <b>{duration(props.values[at()!]!)}</b>
        </Tip>
      </Show>
    </div>
  );
}

// ---- trend -----------------------------------------------------------------------------------

export interface TrendDot {
  session: string;
  t: number;
  value: number;
}
/**
 * One dot for each session, evenly spaced, with the usual value as a line. After a change that made
 * things worse, the line starts again, so that the step can be seen.
 */
export function TrendChart(props: { dots: TrendDot[]; format: (v: number) => string; step: (v: number) => number; from?: string; worse?: boolean; label: string; onPick: (session: string) => void }) {
  const [measure, w] = useWidth();
  const [at, setAt] = createSignal<number>();
  const H = 168;
  const pad = { l: 62, r: 14, t: 16, b: 24 };
  const cut = () => (props.from ? props.dots.findIndex((d) => d.session === props.from) : -1);
  const box = createMemo(() => {
    const v = props.dots.map((d) => d.value);
    const step = props.step(Math.max(...v) / 4);
    return { max: Math.ceil(Math.max(...v) / step) * step || step, step };
  });
  const X = (i: number) => pad.l + ((i + 0.5) / props.dots.length) * (w() - pad.l - pad.r);
  const Y = (v: number) => pad.t + (1 - v / box().max) * (H - pad.t - pad.b);
  const ticks = () => Array.from({ length: Math.round(box().max / box().step) + 1 }, (_, i) => i * box().step);
  /** The usual value: a middle of the neighbours, or of everything before and after a step. */
  const parts = createMemo(() => {
    const v = props.dots.map((d) => d.value);
    const c = cut();
    if (c > 0) return [{ from: 0, to: c - 1, line: [median(v.slice(0, c))], after: false }, { from: c, to: v.length - 1, line: [median(v.slice(c))], after: true }];
    return [{ from: 0, to: v.length - 1, line: v.map((_, i) => median(v.slice(Math.max(0, i - 3), i + 4))), after: false }];
  });
  const dot = () => props.dots[at() ?? -1];
  const near = (e: PointerEvent & { currentTarget: HTMLElement }) => {
    const x = e.clientX - e.currentTarget.getBoundingClientRect().left;
    setAt(Math.min(props.dots.length - 1, Math.max(0, Math.floor(((x - pad.l) / (w() - pad.l - pad.r)) * props.dots.length))));
  };
  return (
    <div
      ref={measure}
      class="in-trend"
      role="group"
      tabindex={0}
      aria-label={props.label}
      style={{ height: `${H}px` }}
      onPointerMove={near}
      onPointerLeave={() => setAt()}
      onBlur={() => setAt()}
      onClick={() => dot() && props.onPick(dot()!.session)}
      onKeyDown={(e) => {
        const d = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
        if (d) setAt(Math.min(props.dots.length - 1, Math.max(0, (at() ?? props.dots.length) + d)));
        else if (e.key === "Enter" && dot()) props.onPick(dot()!.session);
        else return;
        e.preventDefault();
      }}
    >
      <Show when={w() > 0 && props.dots.length}>
        <svg width={w()} height={H} aria-hidden="true">
          <For each={ticks()}>
            {(y) => (
              <>
                <line class="grid" x1={pad.l} x2={w() - pad.r} y1={Y(y)} y2={Y(y)} />
                <text x={pad.l - 10} y={Y(y) + 4} text-anchor="end">
                  {y ? props.format(y) : "0"}
                </text>
              </>
            )}
          </For>
          <text x={pad.l} y={H - 5}>
            {date(props.dots[0]!.t)}
          </text>
          <Show when={props.dots.length > 1}>
            <text x={w() - pad.r} y={H - 5} text-anchor="end">
              {date(props.dots[props.dots.length - 1]!.t)}
            </text>
          </Show>
          <Show when={cut() > 0}>
            <line class="cut" x1={X(cut() - 0.5)} x2={X(cut() - 0.5)} y1={pad.t - 6} y2={H - pad.b} />
          </Show>
          <For each={props.dots}>{(d, i) => <circle class="dot" data-after={cut() > 0 && i() >= cut() && props.worse ? "" : undefined} cx={X(i())} cy={Y(d.value)} r="3" />}</For>
          <For each={parts()}>
            {(p) => {
              const last = () => p.line[p.line.length - 1]!;
              return (
                <>
                  <path
                    class="line"
                    data-after={p.after && props.worse ? "" : undefined}
                    d={p.line.length > 1 ? p.line.map((v, i) => `${i ? "L" : "M"}${X(p.from + i)} ${Y(v)}`).join("") : `M${X(p.from - 0.4)} ${Y(last())}H${X(p.to + 0.4)}`}
                  />
                  <Show when={p.line.length === 1}>
                    <text class="value" x={p.after ? X(p.to + 0.4) : X(p.from - 0.4)} y={Y(last()) - 8} text-anchor={p.after ? "end" : "start"}>
                      {props.format(last())}
                    </text>
                  </Show>
                </>
              );
            }}
          </For>
          <Show when={dot()}>
            {(d) => (
              <>
                <line class="cross" x1={X(at()!)} x2={X(at()!)} y1={pad.t} y2={H - pad.b} />
                <circle class="dot on" cx={X(at()!)} cy={Y(d().value)} r="5" />
              </>
            )}
          </Show>
        </svg>
        <Show when={dot()}>
          {(d) => (
            <Tip x={X(at()!)} y={6} width={w()}>
              <div>{date(d().t)}</div>
              <b>{props.format(d().value)}</b>
            </Tip>
          )}
        </Show>
      </Show>
    </div>
  );
}

