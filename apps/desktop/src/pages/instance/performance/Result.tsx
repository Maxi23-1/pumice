// What an experiment found out, and how sure that is.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { Compared, ExperimentInfo, LabResult, MetricInfo, VariantResult } from "../../../api/types";
import { ago, num, percent, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { runTask, taskFor } from "../../../lib/state";
import { Badge, Button, Callout, confirm, ErrorNote, Icon, type MenuEntry, MenuButton, Progress, Skeleton, type Status, toast } from "../../../ui/kit";
import { SubHead } from "../content/SubHead";
import { useInst } from "../data";
import { about, labChanged, value } from "./format";
import { removeTest, start } from "./Lab";

export function Result(props: { id: string; back: string }) {
  const d = useInst();
  const on = labChanged(d.id);
  const list = useQuery("lab.experiments", () => ({ instance: d.id }), { on });
  const result = useQuery("lab.result", () => ({ id: props.id }), { on });
  const e = () => list()?.find((x) => x.id === props.id);
  const task = () => taskFor(props.id, "lab.run");
  const again = (x: ExperimentInfo) => {
    const { id: _i, runs: _r, createdAt: _c, finishedAt: _f, runsDone: _d, runsTotal: _t, estimateSecs: _s, ...plan } = x;
    const measured = x.runs.map((r) => r.metrics.startup ?? 45_000);
    const begin = measured.length ? measured.reduce((a, b) => a + b, 0) / measured.length / 1000 : 45;
    const secs = x.finishedAt ? x.variants.length * ((x.repetitions + 1) * (begin + 16) + x.repetitions * (x.world ? x.warmupSecs + x.durationSecs : 3)) : x.estimateSecs;
    return start(d, plan, secs, x.id);
  };
  const menu = (x: ExperimentInfo): MenuEntry[] => [
    { label: t("lab.again"), icon: "repeat", disabled: !!task(), onSelect: () => again(x) },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: !!task(), onSelect: async () => (await removeTest(x.id, x.name)) && navigate(props.back) },
  ];
  return (
    <div class="pf-result">
      <SubHead title={e()?.name ?? ""} hint={e() ? ago(e()!.finishedAt ?? e()!.createdAt) : undefined} back={() => navigate(props.back)}>
        <Show when={e()}>{(x) => <MenuButton tone="ghost" icon="ellipsis" tip={t("common.more")} items={() => menu(x())} />}</Show>
      </SubHead>
      <Show when={!result.error()} fallback={<ErrorNote error={result.error()} retry={result.refetch} />}>
        <Show when={result() && e()} fallback={<Skeleton h="300px" r="18px" />}>
          <Show when={task()}>{(w) => <Running e={e()!} progress={w().progress} stage={tx(w().stage)} onStop={() => call("tasks.cancel", { id: w().id })} />}</Show>
          <Show when={!task() && !e()!.finishedAt}>
            <Callout
              icon="flask-conical"
              title={e()!.runsDone ? t("lab.stopped", { done: e()!.runsDone, total: e()!.runsTotal }) : t("lab.notStarted")}
              actions={
                <Button size="s" tone="primary" icon="play" onClick={() => again(e()!)}>
                  {t(e()!.runsDone ? "lab.goOn" : "lab.start")}
                </Button>
              }
            >
              {t("lab.timeLeft", { time: about(e()!.estimateSecs) })}
            </Callout>
          </Show>
          <Show when={result()!.metrics.length}>
            <Answer r={result()!} busy={!!task()} />
            <Charts r={result()!} />
          </Show>
        </Show>
      </Show>
    </div>
  );
}

function Running(props: { e: ExperimentInfo; progress?: number | null; stage: string; onStop: () => Promise<unknown> }) {
  return (
    <div class="card pf-running" role="status">
      <div class="row between">
        <h3>{t("lab.measuring")}</h3>
        <Button size="s" icon="circle-stop" onClick={props.onStop}>
          {t("common.stop")}
        </Button>
      </div>
      <Progress value={props.progress} label={props.e.name} />
      <div class="row between gap-s wrap muted">
        <span>{props.stage}</span>
        <span>{t("lab.timeLeft", { time: about(props.e.estimateSecs) })}</span>
      </div>
      <p class="soft">{t("lab.leaveIt")}</p>
    </div>
  );
}

const MAIN = ["fps", "tick", "startup"];

function Answer(props: { r: LabResult; busy: boolean }) {
  const d = useInst();
  const [used, setUsed] = createSignal<string>();
  const e = () => props.r.experiment;
  const winner = () => (props.busy ? undefined : e().variants.find((v) => v.id === props.r.winner));
  const plain = (id: string) => !e().variants.find((v) => v.id === id)?.patches?.length;
  const use = async (id: string, name: string) => {
    const yes = await confirm({ title: t("lab.useTitle", { name }), body: t(e().variants.find((v) => v.id === id)?.patches?.some((p) => p.type === "snapshot") ? "lab.useBodyPoint" : "lab.useBody"), confirm: t("lab.useIt"), icon: "check" });
    if (!yes) return;
    await runTask("lab.apply", { id: e().id, variant: id });
    await d.content.refetch();
    setUsed(id);
    toast({ tone: "ok", title: t("lab.using", { name }), body: t("lab.usingBody"), action: { label: t("lab.seeTimeline"), run: () => navigate(d.at("timeline")) } });
  };
  const title = () => {
    if (props.busy || !e().finishedAt) return t("lab.soFar");
    const w = winner();
    return w ? t("lab.won", { name: w.name }) : t("lab.noWinnerTitle");
  };
  return (
    <div class="card pf-answer">
      <span class="tl-found">
        <Icon name={winner() ? "trophy" : "flask-conical"} size={28} />
      </span>
      <h3>{title()}</h3>
      <ul>
        <For each={props.r.summary}>{(s) => <li>{tx(s)}</li>}</For>
      </ul>
      <Show when={!winner() && e().finishedAt && !props.busy}>
        <p class="soft">{t("lab.noWinnerBody")}</p>
      </Show>
      <Show when={!props.busy && e().runs.length}>
        <div class="row wrap">
          <Show when={winner()}>
            {(w) => (
              <Show when={!plain(w().id!)} fallback={<span class="pf-keep"><Icon name="circle-check" /> {t("lab.keepAsIs")}</span>}>
                <Button tone="primary" size="l" icon="check" disabled={used() === w().id} onClick={() => use(w().id!, w().name)}>
                  {used() === w().id ? t("lab.inUse") : t("lab.useWinner", { name: w().name })}
                </Button>
              </Show>
            )}
          </Show>
          <MenuButton
            tone="ghost"
            size={winner() ? "l" : "m"}
            iconEnd="chevron-down"
            align="start"
            items={() => e().variants.filter((v) => v.id !== winner()?.id && !plain(v.id!)).map((v): MenuEntry => ({ label: v.name, icon: "check", onSelect: () => use(v.id!, v.name) }))}
          >
            {t("lab.useOther")}
          </MenuButton>
        </div>
      </Show>
      <For each={props.r.notes}>
        {(n) => (
          <p class="pf-note muted">
            <Icon name="info" size={15} /> <span>{tx(n)}</span>
          </p>
        )}
      </For>
    </div>
  );
}

const TONE: Record<Compared["certainty"], Status | undefined> = { very_likely: "ok", likely: "ok", equal: undefined, unclear: undefined, not_enough_runs: undefined };

function Charts(props: { r: LabResult }) {
  const [all, setAll] = createSignal(false);
  const first = createMemo(() => {
    const m = props.r.metrics;
    const top = m.find((x) => MAIN.includes(x.metric));
    const telling = m.filter((x) => x === top || props.r.variants.some((v) => v.compared.some((c) => c.metric === x.metric && c.better != null)));
    return telling.slice(0, 4);
  });
  const shown = () => (all() ? props.r.metrics : first());
  return (
    <div class="pf-charts">
      <div class="row between">
        <h3>{t("lab.numbers")}</h3>
        <span class="muted">{t("lab.howToRead")}</span>
      </div>
      <For each={shown()}>{(m) => <Metric m={m} variants={props.r.variants} />}</For>
      <Show when={props.r.metrics.length > first().length}>
        <button type="button" class="ins-link" onClick={() => setAll(!all())}>
          {all() ? t("lab.fewer") : t("lab.allNumbers", { count: props.r.metrics.length })}
        </button>
      </Show>
    </div>
  );
}

/** One line per variant: thin from the worst to the best run, thick for the middle half, a dot for the typical one. */
function Metric(props: { m: MetricInfo; variants: VariantResult[] }) {
  const rows = () => props.variants.flatMap((v) => (v.metrics[props.m.metric] ? [{ v, s: v.metrics[props.m.metric]!, c: v.compared.find((c) => c.metric === props.m.metric) }] : []));
  const span = createMemo(() => {
    const lo = Math.min(...rows().map((r) => r.s.min));
    const hi = Math.max(...rows().map((r) => r.s.max));
    // Never zoom so far in that noise looks like a cliff.
    const pad = Math.max((hi - lo) * 0.08, hi * 0.1 - (hi - lo) / 2, 1e-9);
    return [Math.max(0, lo - pad), hi + pad] as const;
  });
  const at = (x: number) => `${((x - span()[0]) / (span()[1] - span()[0])) * 100}%`;
  const width = (a: number, b: number) => `${((b - a) / (span()[1] - span()[0])) * 100}%`;
  const say = (x: number) => value(props.m.unit, props.m.metric, x);
  const change = (c: Compared) => {
    const pct = (x: number) => percent(Math.abs(x) / 100, Math.abs(x) < 10 ? 1 : 0);
    if (c.better == null) return t(`lab.sure_${c.certainty}`);
    return t(c.changePct > 0 ? "lab.higher" : "lab.lower", { pct: pct(c.changePct) });
  };
  const range = (c: Compared) => t("lab.between", { low: `${c.lowPct > 0 ? "+" : ""}${num(c.lowPct)}`, high: `${c.highPct > 0 ? "+" : ""}${num(c.highPct)}` });
  return (
    <section class="card pf-metric">
      <header>
        <b>{tx(props.m.title)}</b>
        <span class="muted">
          <Icon name={props.m.higherIsBetter ? "arrow-right" : "arrow-left"} size={14} /> {t(props.m.higherIsBetter ? "lab.moreIsBetter" : "lab.lessIsBetter")}
        </span>
      </header>
      <For each={rows()}>
        {(r) => (
          <div class="pf-dots">
            <span class="truncate">{r.v.name}</span>
            <div class="pf-track" role="img" aria-label={t("lab.dotLabel", { name: r.v.name, mid: say(r.s.median), low: say(r.s.min), high: say(r.s.max) })} title={t("lab.dotLabel", { name: r.v.name, mid: say(r.s.median), low: say(r.s.min), high: say(r.s.max) })}>
              <i class="pf-thin" style={{ left: at(r.s.min), width: width(r.s.min, r.s.max) }} />
              <i class="pf-thick" style={{ left: at(r.s.q1), width: width(r.s.q1, r.s.q3) }} />
              <i class="pf-dot" style={{ left: at(r.s.median) }} data-better={r.c?.better == null ? undefined : String(r.c.better)} />
            </div>
            <b class="num">{say(r.s.median)}</b>
            <span class="pf-diff">
              <Show when={r.c} fallback={<span class="muted">{t("lab.baseline")}</span>}>
                {(c) => (
                  <Badge tone={c().better === false ? "danger" : c().better ? TONE[c().certainty] : undefined} tip={`${t(`lab.sure_${c().certainty}`)}. ${range(c())}`}>
                    {change(c())}
                  </Badge>
                )}
              </Show>
            </span>
          </div>
        )}
      </For>
    </section>
  );
}
