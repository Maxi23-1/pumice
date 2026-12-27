// Words and small pieces that several parts of the page share.
import { createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { Comparison, ContentDiff, Regression, StatsTrends, Trend, TrendMetric } from "../../api/types";
import { bytes, duration, num, percent, t } from "../../lib/i18n";
import { instanceById } from "../../lib/state";
import { InstanceIcon } from "../../ui/art";
import { Block } from "../../ui/art";
import { Button, Icon, type IconName } from "../../ui/kit";
import { median, type Run } from "./data";

/** `89 s` or `2 min 5 s`: a start is judged in seconds. */
export const seconds = (ms: number) => {
  const s = Math.round(ms / 1000);
  if (s < 100) return t("common.seconds", { n: s });
  const m = t("common.minutes", { n: Math.floor(s / 60) });
  return s % 60 ? `${m} ${t("common.seconds", { n: s % 60 })}` : m;
};
export const hours = (secs: number) => (secs >= 3600 ? t("insights.hours", { count: Math.round(secs / 3600) }) : duration(secs));

/** The first step of the axis that is not finer than wanted. */
const step = (unit: number, sizes: number[]) => (v: number) => unit * (sizes.find((s) => s * unit >= v) ?? sizes[sizes.length - 1]!);
export const METRICS: { id: TrendMetric; icon: IconName; format: (v: number) => string; step: (v: number) => number }[] = [
  { id: "startup", icon: "rocket", format: seconds, step: step(1000, [1, 2, 5, 10, 15, 30, 60, 120, 300, 600]) },
  { id: "fps", icon: "gauge", format: (v) => t("insights.fps", { n: Math.round(v) }), step: step(1, [5, 10, 20, 50, 100, 200, 500, 1000]) },
  { id: "memory", icon: "memory-stick", format: bytes, step: step(2 ** 20, [64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384]) },
];
export const metric = (id: string) => METRICS.find((m) => m.id === id)!;

/** What a change of a metric means, for example "Starts 55% slower", or "55% slower" below a heading. */
export const effect = (id: TrendMetric, changePct: number, short = false) => t(`insights.${short ? "short" : "effect"}_${id}_${changePct > 0 ? "up" : "down"}`, { pct: percent(Math.abs(changePct) / 100) });
/** Chance that a difference is only luck, in words. */
export const certainty = (p: number | null | undefined) => t(`insights.sure_${p === null || p === undefined ? "low" : p < 0.01 ? "high" : p < 0.05 ? "medium" : "low"}`);

/** The value of late: the middle of the last sessions. */
export const lately = (x: Trend) => median(x.points.slice(-5).map((p) => p.value));

export interface Change {
  at: number;
  content: ContentDiff;
  effects: { metric: TrendMetric; r: Regression; worse: boolean }[];
}
/** Several metrics can get worse because of the same change of mods. Tell that once. */
export function changesOf(s: StatsTrends): Change[] {
  const by = new Map<string, Change>();
  for (const x of s.trends) {
    if (!x.regression) continue;
    const key = JSON.stringify(x.regression.content);
    const c = by.get(key) ?? { at: x.regression.at, content: x.regression.content, effects: [] };
    c.at = Math.min(c.at, x.regression.at);
    c.effects.push({ metric: x.metric, r: x.regression, worse: x.verdict === "worse" });
    by.set(key, c);
  }
  return [...by.values()].filter((c) => c.effects.some((e) => e.worse)).sort((a, b) => b.at - a.at);
}

/** Trends of every instance that was played often enough, one after the other. */
export function useTrends() {
  const [all, setAll] = createSignal<Record<string, StatsTrends>>({});
  const [ready, setReady] = createSignal(false);
  const load = async (runs: Run[]) => {
    const n = new Map<string, number>();
    for (const r of runs) n.set(r.instance, (n.get(r.instance) ?? 0) + 1);
    for (const [id, count] of n) {
      if (count < 3 || !instanceById(id)) continue;
      const x = await call("stats.trends", { instance: id, limit: 200 }).catch(() => undefined);
      if (x) setAll((a) => ({ ...a, [id]: x }));
    }
    setReady(true);
  };
  return { all, ready, load };
}

export function Who(props: { id: string; size?: number }) {
  return (
    <Show when={instanceById(props.id)} fallback={<Block name="stone" seed={props.id} size={props.size ?? 30} />}>
      {(i) => <InstanceIcon instance={i()} size={props.size ?? 30} />}
    </Show>
  );
}

/** Mods that were added, updated and removed. */
export function Changes(props: { content: ContentDiff }) {
  const [all, setAll] = createSignal(false);
  const list = () => [
    ...props.content.added.map((name) => ({ name, icon: "plus" as const, kind: "added" })),
    ...props.content.removed.map((name) => ({ name, icon: "minus" as const, kind: "removed" })),
    ...props.content.updated.map((name) => ({ name, icon: "refresh-cw" as const, kind: "updated" })),
  ];
  return (
    <Show when={list().length} fallback={<p class="muted">{t("insights.sameMods")}</p>}>
      <ul class="in-changes">
        <For each={all() ? list() : list().slice(0, 6)}>
          {(x) => (
            <li>
              <Icon name={x.icon} size={16} />
              <span class="grow">{x.name}</span>
              <span class="muted">{t(`insights.${x.kind}`)}</span>
            </li>
          )}
        </For>
      </ul>
      <Show when={list().length > 6 && !all()}>
        <Button size="s" tone="ghost" onClick={() => void setAll(true)}>
          {t("insights.moreChanges", { n: num(list().length - 6) })}
        </Button>
      </Show>
    </Show>
  );
}

/** Values of two sides with an honest verdict for each. */
export function CompareTable(props: { c: Comparison; a: string; b: string }) {
  const format = (unit: string, v: number | null | undefined, id: string) =>
    v === null || v === undefined ? "–" : id === "startup" ? seconds(v) : unit === "ms" ? t("insights.ms", { n: Math.round(v) }) : unit === "fps" ? t("insights.fps", { n: Math.round(v) }) : bytes(v);
  const rows = () => props.c.rows.filter((r) => (r.a ?? r.b) !== null && (r.a ?? r.b) !== undefined);
  return (
    <div class="in-compare" role="table">
      <div role="row" class="in-head">
        <span role="columnheader" />
        <span role="columnheader">{props.a}</span>
        <span role="columnheader">{props.b}</span>
        <span role="columnheader" />
      </div>
      <For each={rows()}>
        {(r) => (
          <div role="row">
            <span role="rowheader">{t(`insights.metric_${r.metric}`)}</span>
            <span role="cell" class="num" data-better={r.verdict === "aBetter" ? "" : undefined}>
              {format(r.unit, r.a, r.metric)}
            </span>
            <span role="cell" class="num" data-better={r.verdict === "bBetter" ? "" : undefined}>
              {format(r.unit, r.b, r.metric)}
            </span>
            <span role="cell" class="verdict" data-tone={r.verdict}>
              <Icon name={r.verdict === "notEnoughData" ? "circle-help" : r.verdict === "same" ? "minus" : "circle-check"} size={16} />
              {t(`insights.verdict_${r.verdict}`)}
            </span>
          </div>
        )}
      </For>
    </div>
  );
}
