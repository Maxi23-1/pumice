// The numbers of past runs.
import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import { call } from "../../../api/client";
import type { SessionItem, Trend } from "../../../api/types";
import { bytes, date, dateTime, num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { appSettings } from "../../../lib/state";
import { LineChart, Spark } from "../../../ui/charts";
import { Button, Callout, Empty, ErrorNote, Icon, type IconName, Skeleton, toast } from "../../../ui/kit";
import { useInst } from "../data";
import { newer, Section } from "../parts";
import { fps, median, millis, runEnded, seconds } from "./format";

type Metric = "startup" | "fps" | "low" | "memory" | "pause";
const METRICS: { id: Metric; icon: IconName; of: (s: SessionItem) => number | null | undefined; format: (v: number) => string; trend?: Trend["metric"]; up?: boolean }[] = [
  { id: "startup", icon: "timer", of: (s) => s.startupMs, format: seconds, trend: "startup" },
  { id: "fps", icon: "gauge", of: (s) => s.fpsAvg, format: fps, trend: "fps", up: true },
  { id: "low", icon: "trending-down", of: (s) => s.fpsLow, format: fps, up: true },
  { id: "memory", icon: "memory-stick", of: (s) => ((s.activeSecs ?? 0) >= 120 ? s.rssPeak : null), format: bytes, trend: "memory" },
  { id: "pause", icon: "pause", of: (s) => s.gcP99Ms, format: millis },
];

export function Runs() {
  const d = useInst();
  const on = runEnded(d.id);
  const page = useQuery("stats.sessions", () => ({ instance: d.id, limit: 60 }), { on });
  const trends = useQuery("stats.trends", () => ({ instance: d.id }), { on });
  const [pick, setPick] = createSignal<Metric>("startup");
  const runs = createMemo(() => [...(page()?.items ?? [])].filter((s) => s.endedAt).reverse());
  const metric = () => METRICS.find((m) => m.id === pick())!;
  const points = (m: (typeof METRICS)[number]) =>
    runs().flatMap((s) => {
      const y = m.of(s);
      return y ? [{ x: s.startedAt!, y, hash: s.contentHash }] : [];
    });
  const trend = (m = metric()) => trends()?.trends.find((x) => x.metric === m.trend);
  const marks = createMemo(() => points(metric()).flatMap((p, i, all) => (i && p.hash !== all[i - 1]!.hash ? [{ x: p.x, label: t("lab.modsChanged") }] : [])));
  const oldGame = () => newer(d.inst().mcVersion, "1.21.11") < 0;
  const recording = () => d.inst().overrides?.recordPerformance ?? appSettings()?.game?.recordPerformance ?? false;
  const record = async () => {
    await call("instances.update", { id: d.id, overrides: { ...d.inst().overrides, recordPerformance: true } });
    toast({ tone: "ok", title: t("lab.recordingOn") });
  };
  const missing = (m: Metric): string => t(m === "fps" || m === "low" ? (oldGame() ? "lab.needsNew" : recording() ? "lab.afterPlaying" : "lab.notRecorded") : m === "pause" ? "lab.noPauses" : m === "memory" ? "lab.playLonger" : "lab.afterPlaying");
  return (
    <Show when={!page.error()} fallback={<ErrorNote error={page.error()} retry={page.refetch} />}>
      <Show when={page()} fallback={<Skeleton h="380px" r="18px" />}>
        <Show
          when={runs().length}
          fallback={
            <Empty icon="gauge" title={t("lab.neverPlayed")}>
              {t("lab.neverPlayedBody")}
            </Empty>
          }
        >
          <div class="pf-tiles" role="radiogroup" aria-label={t("lab.howItRuns")}>
            <For each={METRICS}>
              {(m) => {
                const pts = createMemo(() => points(m));
                const now = () => median(pts().slice(-8).map((p) => p.y));
                return (
                  <button type="button" role="radio" class="card pf-tile" aria-checked={pick() === m.id} disabled={!pts().length} onClick={() => setPick(m.id)}>
                    <span class="pf-name">
                      <Icon name={m.icon} size={16} />
                      <span class="truncate">{t(`lab.m_${m.id}`)}</span>
                    </span>
                    <Show when={now() !== undefined} fallback={<span class="pf-missing">{missing(m.id)}</span>}>
                      <b class="num">{m.format(now()!)}</b>
                      <Spark values={pts().map((p) => p.y)} height={30} />
                    </Show>
                  </button>
                );
              }}
            </For>
          </div>
          <Show when={!oldGame() && !recording() && !runs().slice(-5).some((s) => s.fpsAvg)}>
            <Callout icon="gauge" title={t("lab.recordTitle")} actions={<Button size="s" onClick={record}>{t("lab.turnOn")}</Button>}>
              {t("lab.recordBody")}
            </Callout>
          </Show>
          <section class="card pf-chart">
            <header>
              <div class="grow">
                <h2>{t(`lab.m_${pick()}`)}</h2>
                <p class="muted">{t(`lab.about_${pick()}`)}</p>
              </div>
              <TrendWord t={trend()} />
            </header>
            <Show when={points(metric()).length > 1} fallback={<p class="pf-few muted">{t("lab.oneRun")}</p>}>
              <LineChart
                label={t(`lab.m_${pick()}`)}
                height={210}
                zero={pick() !== "memory" && pick() !== "startup"}
                formatX={date}
                formatY={metric().format}
                marks={marks()}
                series={[{ name: t(`lab.m_${pick()}`), points: points(metric()) }]}
              />
              <Show when={marks().length}>
                <p class="pf-key muted">
                  <i /> {t("lab.modsChanged")}
                </p>
              </Show>
            </Show>
            <Show when={trend()?.regression}>
              {(r) => {
                const list = () => [
                  ...r().content.updated,
                  ...r().content.added.map((n) => t("lab.added", { name: n })),
                  ...r().content.removed.map((n) => t("lab.removed", { name: n })),
                ];
                return (
                  <Callout
                    tone="warn"
                    title={t(pick() === "fps" ? "lab.worseFps" : pick() === "memory" ? "lab.worseMemory" : "lab.worseStart", { pct: num(Math.abs(r().changePct)), when: date(r().at) })}
                    actions={
                      <Button size="s" icon="history" onClick={() => navigate(d.at("timeline"))}>
                        {t("lab.seeTimeline")}
                      </Button>
                    }
                  >
                    {list().length ? t("lab.afterChange", { list: list().slice(0, 4).join(", ") + (list().length > 4 ? "…" : "") }) : t("lab.afterUnknown")}
                  </Callout>
                );
              }}
            </Show>
          </section>
          <LastRun />
        </Show>
      </Show>
    </Show>
  );
}

function TrendWord(props: { t?: Trend }) {
  const v = () => props.t?.verdict;
  // The same number as in the note about the change that did it.
  const pct = () => Math.abs((v() === "worse" ? props.t!.regression?.changePct : undefined) ?? props.t!.changePct ?? 0);
  return (
    <Show when={v() && v() !== "notEnoughData"}>
      <span class="badge" data-tone={v() === "better" ? "ok" : v() === "worse" ? "warn" : undefined}>
        <Icon name={v() === "stable" ? "minus" : (props.t!.changePct ?? 0) > 0 ? "trending-up" : "trending-down"} />
        {v() === "stable" ? t("lab.stable") : t(v() === "better" ? "lab.gotBetter" : "lab.gotWorse", { pct: num(pct()) })}
      </span>
    </Show>
  );
}

/** Memory cleaning and frames of the newest run with a recording. */
function LastRun() {
  const d = useInst();
  // Without a run there is nothing to ask for.
  const rec = useQuery("perf.recording", () => !!d.last() && { instance: d.id }, { on: runEnded(d.id) });
  const series = createMemo(() => {
    const f = rec()?.recording?.fps.filter((s) => s.v > 0) ?? [];
    const step = Math.max(1, Math.ceil(f.length / 300));
    // The lowest of each stretch: hiding a stutter would defeat the purpose.
    return Array.from({ length: Math.ceil(f.length / step) }, (_, i) => f.slice(i * step, (i + 1) * step).reduce((a, b) => (b.v < a.v ? b : a))).map((s) => ({ x: s.t, y: s.v }));
  });
  const gc = () => rec()?.gc;
  const Fact = (p: { label: string; children: JSX.Element }) => (
    <div>
      <dt>{p.label}</dt>
      <dd class="num">{p.children}</dd>
    </div>
  );
  return (
    <Show when={gc() || series().length > 2}>
      <Section title={t("lab.lastRun")}>
        <div class="card pf-last">
          <Show when={series().length > 2}>
            <LineChart label={t("lab.m_fps")} height={170} formatX={dateTime} formatY={fps} series={[{ name: t("lab.m_fps"), points: series() }]} />
          </Show>
          <Show when={gc()}>
            {(g) => (
              <>
                <div class="pf-gc" data-ok={["healthy", "notEnoughData"].includes(g().verdict) ? "" : undefined}>
                  <Icon name={g().verdict === "healthy" ? "circle-check" : g().verdict === "notEnoughData" ? "clock" : "triangle-alert"} />
                  <p class="grow">{tx(g().explanation)}</p>
                  <Show when={g().recommendedMb}>
                    <Button tone="soft" onClick={() => navigate(d.at("settings/memory"))}>
                      {t("lab.setMemory", { size: bytes(g().recommendedMb! * 1048576) })}
                    </Button>
                  </Show>
                </div>
                <dl class="ins-facts pf-facts">
                  <Fact label={t("lab.needed")}>{g().afterGcMb ? bytes(g().afterGcMb! * 1048576) : "–"}</Fact>
                  <Fact label={t("lab.allowed")}>{g().heapMaxMb ? bytes(g().heapMaxMb! * 1048576) : "–"}</Fact>
                  <Fact label={t("lab.typicalPause")}>{millis(g().p50Ms)}</Fact>
                  <Fact label={t("lab.longestPause")}>{millis(g().maxMs)}</Fact>
                </dl>
              </>
            )}
          </Show>
        </div>
      </Section>
    </Show>
  );
}
