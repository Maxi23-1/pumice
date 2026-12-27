// How well the instances run: first all of them at a glance, then one in detail with its reasons.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { Comparison, StatsTrends, Trend } from "../../api/types";
import { date, t } from "../../lib/i18n";
import { setQuery } from "../../lib/router";
import { Button, Callout, Dialog, Empty, ErrorNote, Icon, type IconName, Skeleton } from "../../ui/kit";
import { TrendChart } from "./charts";
import type { Run } from "./data";
import { certainty, type Change, Changes, changesOf, CompareTable, effect, lately, METRICS, type useTrends, Who } from "./parts";

const look = (x: Trend): { icon: IconName; tone?: string } =>
  x.verdict === "worse" ? { icon: "trending-down", tone: "danger" } : x.verdict === "better" ? { icon: "trending-up", tone: "ok" } : { icon: x.verdict === "stable" ? "minus" : "circle-help" };
const verdict = (x: Trend, short = false) =>
  x.verdict === "worse" || x.verdict === "better" ? effect(x.metric, (x.verdict === "worse" && x.regression?.changePct) || (x.changePct ?? 0), short) : t(`insights.trend_${x.verdict}`);

export function Performance(props: { runs: Run[]; trends: ReturnType<typeof useTrends>; nameOf: (id: string) => string; instance?: string; onSession: (session: string) => void }) {
  /** Most played first. */
  const ids = createMemo(() => {
    const n = new Map<string, number>();
    for (const r of props.runs) n.set(r.instance, (n.get(r.instance) ?? 0) + r.activeSecs);
    return [...n].sort((a, b) => b[1] - a[1]).map(([id]) => id).filter((id) => props.trends.all()[id]?.trends.some((x) => x.points.length));
  });
  const one = () => (props.instance ? props.trends.all()[props.instance] : undefined);
  return (
    <Show when={props.instance} fallback={<All />}>
      <Show when={one()} keyed fallback={props.trends.ready() ? <Empty icon="chart-line" title={t("insights.noTrends")}>{t("insights.noTrendsBody")}</Empty> : <Skeleton h="240px" r="18px" />}>
        {(x) => <One id={props.instance!} x={x} name={props.nameOf(props.instance!)} onSession={props.onSession} />}
      </Show>
    </Show>
  );

  function All() {
    return (
      <>
        <p class="in-say">{t("insights.perfIntro")}</p>
        <Show when={ids().length} fallback={props.trends.ready() ? <Empty icon="chart-line" title={t("insights.noTrends")}>{t("insights.noTrendsBody")}</Empty> : <Skeleton h="240px" r="18px" />}>
          <div class="card in-perf">
            <div class="in-head" aria-hidden="true">
              <span />
              <For each={METRICS}>{(m) => <span>{t(`insights.metric_${m.id}`)}</span>}</For>
              <span />
            </div>
            <For each={ids()}>
              {(id) => (
                <button type="button" onClick={() => setQuery({ instance: id })}>
                  <span class="who">
                    <Who id={id} size={34} />
                    <b class="truncate">{props.nameOf(id)}</b>
                  </span>
                  <For each={METRICS}>
                    {(m) => {
                      const x = () => props.trends.all()[id]?.trends.find((y) => y.metric === m.id);
                      return (
                        <span class="val">
                          <Show when={x()?.points.length ? x() : undefined} fallback={<span class="muted">–</span>}>
                            {(y) => (
                              <>
                                <b class="num">
                                  <span class="sr-only">{t(`insights.metric_${m.id}`)} </span>
                                  {m.format(lately(y()))}
                                </b>
                                <span class="in-verdict" data-tone={look(y()).tone}>
                                  <Icon name={look(y()).icon} size={15} />
                                  <span class="truncate">{verdict(y(), true)}</span>
                                </span>
                              </>
                            )}
                          </Show>
                        </span>
                      );
                    }}
                  </For>
                  <Icon name="chevron-right" />
                </button>
              )}
            </For>
          </div>
        </Show>
      </>
    );
  }
}

function One(props: { id: string; x: StatsTrends; name: string; onSession: (session: string) => void }) {
  const changes = createMemo(() => changesOf(props.x));
  const [comparing, setComparing] = createSignal<Change>();
  const trend = (id: string) => props.x.trends.find((x) => x.metric === id);
  return (
    <>
      <header class="in-one">
        <Button tone="ghost" icon="arrow-left" tip={t("insights.allInstances")} onClick={() => setQuery({ instance: null })} />
        <Who id={props.id} size={40} />
        <h2 class="truncate">{props.name}</h2>
      </header>
      <For each={changes()}>
        {(c) => (
          <section class="card in-cause">
            <div>
              <h3>{t("insights.causeTitle", { day: date(c.at) })}</h3>
              <ul>
                <For each={c.effects}>
                  {(e) => (
                    <li>
                      <Icon name="trending-down" size={18} />
                      <span>
                        <b>{effect(e.metric, e.r.changePct)}</b>
                        <span class="muted">
                          {t("insights.fromToValue", { from: METRICS.find((m) => m.id === e.metric)!.format(e.r.before), to: METRICS.find((m) => m.id === e.metric)!.format(e.r.after) })}. {certainty(e.r.p)}
                        </span>
                      </span>
                    </li>
                  )}
                </For>
              </ul>
              <Button icon="columns-2" onClick={() => void setComparing(c)}>
                {t("insights.beforeAfter")}
              </Button>
            </div>
            <div>
              <h4>{t("insights.changedThen")}</h4>
              <Changes content={c.content} />
              <p class="hint">{t("insights.noProof")}</p>
            </div>
          </section>
        )}
      </For>
      <For each={METRICS}>
        {(m) => (
          <Show when={trend(m.id)}>
            {(x) => (
              <section class="card in-metric">
                <header>
                  <Icon name={m.icon} size={19} />
                  <h3>{t(`insights.metric_${m.id}`)}</h3>
                  <span class="in-verdict" data-tone={look(x()).tone}>
                    <Icon name={look(x()).icon} size={16} />
                    {verdict(x())}
                  </span>
                  <Show when={x().points.length}>
                    <b class="num">{t("insights.lately", { value: m.format(lately(x())) })}</b>
                  </Show>
                </header>
                <Show when={x().points.length > 1} fallback={<p class="muted">{t(`insights.noData_${m.id}`)}</p>}>
                  <TrendChart
                    dots={x().points}
                    format={m.format}
                    step={m.step}
                    from={x().verdict === "worse" ? x().regression?.session : undefined}
                    worse
                    label={t("insights.trendLabel", { metric: t(`insights.metric_${m.id}`), name: props.name })}
                    onPick={props.onSession}
                  />
                </Show>
              </section>
            )}
          </Show>
        )}
      </For>
      <p class="hint">{t("insights.dotHint")}</p>
      <Show when={comparing()} keyed>
        {(c) => {
          // The mods of the last session before the step and of the first one after it.
          const e = c.effects.find((y) => y.worse)!;
          const points = trend(e.metric)!.points;
          const i = points.findIndex((p) => p.session === e.r.session);
          return (
            <CompareDialog
              title={t("insights.beforeAfter")}
              instance={props.id}
              a={{ label: t("insights.before"), contentHash: points[i - 1]?.contentHash }}
              b={{ label: t("insights.after"), contentHash: points[i]?.contentHash }}
              onClose={() => setComparing()}
            />
          );
        }}
      </Show>
    </>
  );
}

export interface Side {
  label: string;
  session?: string;
  contentHash?: string;
}
export function CompareDialog(props: { title: string; instance: string; a: Side; b: Side; onClose: () => void }) {
  const single = () => !!props.a.session && !!props.b.session;
  /** Two sessions say little. All sessions with the same mods say more. */
  const [wide, setWide] = createSignal(!single());
  const [data, setData] = createSignal<Comparison>();
  const [error, setError] = createSignal<unknown>();
  const load = async (all: boolean) => {
    setError();
    const side = (s: Side) => (all && s.contentHash ? { contentHash: s.contentHash } : { session: s.session });
    try {
      setData(await call("perf.compare", { instance: props.instance, a: side(props.a), b: side(props.b) }));
      setWide(all);
    } catch (e) {
      setError(e);
    }
  };
  void load(wide());
  const different = () => !!props.a.contentHash && !!props.b.contentHash && props.a.contentHash !== props.b.contentHash;
  return (
    <Dialog open width={680} title={props.title} onClose={props.onClose} footer={<Button onClick={props.onClose}>{t("common.close")}</Button>}>
      <Show when={error()}>
        <ErrorNote error={error()} retry={() => load(wide())} />
      </Show>
      <Show when={data()} fallback={<Show when={!error()}><Skeleton h="220px" /></Show>}>
        {(c) => (
          <div class="col">
            <CompareTable c={c()} a={props.a.label} b={props.b.label} />
            <Show
              when={wide()}
              fallback={
                <Callout
                  icon="info"
                  title={t("insights.twoOnly")}
                  actions={
                    <Show when={different()}>
                      <Button size="s" onClick={() => load(true)}>
                        {t("insights.useAll")}
                      </Button>
                    </Show>
                  }
                >
                  {t(different() ? "insights.twoOnlyBody" : "insights.twoOnlySame")}
                </Callout>
              }
            >
              <p class="hint">{t("insights.basis", { a: t("insights.sessionCount", { count: c().sessionsA }), b: t("insights.sessionCount", { count: c().sessionsB }) })}</p>
            </Show>
            <Show when={c().content.added.length + c().content.removed.length + c().content.updated.length}>
              <div>
                <h4 class="in-h4">{t("insights.modsBetween")}</h4>
                <Changes content={c().content} />
              </div>
            </Show>
          </div>
        )}
      </Show>
    </Dialog>
  );
}
