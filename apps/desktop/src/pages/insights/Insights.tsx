import { createEffect, createMemo, createSignal, Match, Show, Switch } from "solid-js";
import { t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate, query, setQuery } from "../../lib/router";
import { instanceById, instancesLoaded } from "../../lib/state";
import { useCommands } from "../../shell/CommandPalette";
import { Button, Empty, ErrorNote, Icon, Select, Skeleton, Tabs } from "../../ui/kit";
import { Crashes } from "./Crashes";
import { type Run, useRuns, yearOf, yearsOf } from "./data";
import { DataDialog } from "./DataDialog";
import { Overview } from "./Overview";
import { useTrends } from "./parts";
import { Performance } from "./Performance";
import { RecapDialog } from "./Recap";
import { SessionDialog, Sessions } from "./Sessions";
import "./insights.css";

const TABS = ["overview", "performance", "sessions", "crashes"] as const;
type Tab = (typeof TABS)[number];

export default function Insights() {
  const { runs, error, reload } = useRuns();
  const known = useQuery("stats.overview", () => ({ days: 1 }));
  const trends = useTrends();
  createEffect(() => {
    if (runs() && instancesLoaded()) void trends.load(runs()!);
  });
  /** Deleted instances keep the name they had. */
  const nameOf = (id: string) => instanceById(id)?.name ?? known()?.instances.find((i) => i.id === id)?.name ?? t("insights.gone");

  const q = (k: string) => query().get(k) ?? undefined;
  const tab = (): Tab => (TABS.includes(q("tab") as Tab) ? (q("tab") as Tab) : "overview");
  const years = createMemo(() => yearsOf(runs() ?? []));
  const year = () => (years().includes(Number(q("year"))) ? Number(q("year")) : (years()[0] ?? new Date().getFullYear()));
  const story = createMemo(() => (runs() ? yearOf(runs()!, year()) : undefined));

  const [session, setSession] = createSignal<string>();
  const run = () => runs()?.find((r) => r.session === session());
  const openRun = (r: Run) => void setSession(r.session);
  const [dialog, setDialog] = createSignal<"recap" | "data">();

  useCommands(() => [
    { id: "in:recap", title: t("insights.recap"), words: "wrapped year statistics", group: t("shell.actions"), icon: "sparkles", run: () => void setDialog("recap") },
    { id: "in:data", title: t("insights.yourData"), words: "export delete privacy history", group: t("shell.actions"), icon: "shield-check", run: () => void setDialog("data") },
  ]);

  return (
    <div class="page in">
      <header class="page-head">
        <div class="grow">
          <h1>{t("insights.title")}</h1>
        </div>
        <Show when={runs()?.length}>
          <Show when={tab() === "overview" && years().length > 1}>
            <Select label={t("insights.year")} value={String(year())} options={years().map((y) => ({ value: String(y), label: String(y) }))} onChange={(v) => setQuery({ year: Number(v) === years()[0] ? null : v })} />
          </Show>
          <Button icon="sparkles" onClick={() => void setDialog("recap")}>
            {t("insights.recap")}
          </Button>
          <Button icon="shield-check" tone="ghost" tip={t("insights.yourData")} onClick={() => void setDialog("data")} />
        </Show>
      </header>

      <Show when={error()}>
        <ErrorNote error={error()} retry={reload} />
      </Show>
      <Switch>
        <Match when={!runs() && !error()}>
          <div class="col">
            <Skeleton h="38px" w="420px" />
            <Skeleton h="280px" r="18px" />
            <Skeleton h="220px" r="18px" />
          </div>
        </Match>
        <Match when={runs()?.length === 0}>
          <div class="card">
            <Empty icon="chart-line" title={t("insights.emptyTitle")} actions={<Button onClick={() => navigate("/")}>{t("insights.goPlay")}</Button>}>
              {t("insights.emptyBody")}
            </Empty>
          </div>
        </Match>
        <Match when={runs()}>
          {(r) => (
            <>
              <Tabs
                label={t("insights.title")}
                value={tab()}
                onChange={(v) => setQuery({ tab: v === "overview" ? null : v, instance: null, day: null })}
                tabs={TABS.map((v) => ({ value: v, label: t(`insights.tab_${v}`) }))}
              />
              <div class="in-body">
                <Switch>
                  <Match when={tab() === "overview"}>
                    <Overview runs={r()} year={story()!} trends={trends} nameOf={nameOf} onSession={openRun} />
                  </Match>
                  <Match when={tab() === "performance"}>
                    <Performance runs={r()} trends={trends} nameOf={nameOf} instance={q("instance")} onSession={setSession} />
                  </Match>
                  <Match when={tab() === "sessions"}>
                    <Sessions runs={r()} nameOf={nameOf} instance={q("instance")} day={q("day")} onSession={openRun} />
                  </Match>
                  <Match when={tab() === "crashes"}>
                    <Crashes runs={r()} nameOf={nameOf} instance={q("instance")} />
                  </Match>
                </Switch>
              </div>
              <p class="in-private">
                <Icon name="lock" size={15} />
                {t("insights.staysHere")}
              </p>
            </>
          )}
        </Match>
      </Switch>

      <Show when={run()} keyed>
        {(r) => (
          <SessionDialog
            run={r}
            runs={runs()!}
            name={nameOf(r.instance)}
            onClose={() => {
              setSession();
              void reload();
            }}
          />
        )}
      </Show>
      <Show when={dialog() === "recap" && story()}>{(y) => <RecapDialog year={y()} nameOf={nameOf} onClose={() => setDialog()} />}</Show>
      <Show when={dialog() === "data" && runs()}>{(r) => <DataDialog runs={r()} nameOf={nameOf} onClose={() => setDialog()} onDone={reload} />}</Show>
    </div>
  );
}
