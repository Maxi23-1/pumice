// Experiments: ideas, and the ones already made.
import { For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ExperimentInfo, LabCreateParams, Suggestion } from "../../../api/types";
import { ago, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { runningGames, taskFor } from "../../../lib/state";
import { Button, confirm, ErrorNote, Icon, type IconName, type MenuEntry, MenuButton, openMenu, Progress, Skeleton, toastError } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import { Section } from "../parts";
import { about, labChanged } from "./format";
import { startFrom } from "./NewTest";

const ICONS: Record<string, IconName> = { gc: "leaf", memory: "memory-stick", "slow-start": "timer", recent: "package-plus" };

/** Say what is going to happen, and only then start the game over and over. */
export async function start(d: InstData, plan: LabCreateParams, secs: number, existing?: string) {
  if (runningGames().length) return toastError(new Error(t("lab.closeGames")));
  const starts = (plan.variants?.length ?? 2) * ((plan.repetitions ?? 5) + 1);
  const yes = await confirm({
    title: t("lab.beforeTitle"),
    body: (
      <ul class="pf-before">
        <li>
          <Icon name="repeat" /> <span>{t("lab.beforeStarts", { count: starts })}</span>
        </li>
        <li>
          <Icon name="clock" /> <span>{t("lab.beforeTime", { time: about(secs) })}</span>
        </li>
        <li>
          <Icon name="coffee" /> <span>{t("lab.beforeLeave")}</span>
        </li>
        <li>
          <Icon name="shield-check" /> <span>{t("lab.beforeSafe")}</span>
        </li>
      </ul>
    ),
    confirm: t("lab.start"),
    icon: "flask-conical",
  });
  if (!yes) return;
  try {
    const id = existing ?? (await call("lab.create", plan)).id;
    navigate(`${d.at("performance/lab")}/${id}`);
    await call("lab.run", { id });
  } catch (e) {
    toastError(e);
  }
}

export async function removeTest(id: string, name: string): Promise<boolean> {
  if (!(await confirm({ title: t("lab.deleteTitle", { name }), body: t("lab.deleteBody"), confirm: t("common.delete"), tone: "danger", icon: "trash-2" }))) return false;
  await call("lab.delete", { id });
  return true;
}

export function Lab() {
  const d = useInst();
  const ideas = useQuery("lab.suggest", () => ({ instance: d.id }), { on: (e) => e.type === "contentChanged" && e.instance === d.id });
  const list = useQuery("lab.experiments", () => ({ instance: d.id }), { on: labChanged(d.id) });
  const edit = (s?: Suggestion) => {
    startFrom(s?.experiment);
    navigate(d.at("performance/lab/new"));
  };
  return (
    <section class="pf-lab" data-part="lab">
      <header>
        <span class="pf-flask">
          <Icon name="flask-conical" size={26} />
        </span>
        <div class="grow">
          <h2>{t("lab.title")}</h2>
          <p class="soft">{t("lab.lead")}</p>
        </div>
        <Button icon="plus" onClick={() => edit()}>
          {t("lab.own")}
        </Button>
      </header>
      <Show when={!ideas.error()} fallback={<ErrorNote error={ideas.error()} retry={ideas.refetch} />}>
        <Show when={ideas()} fallback={<Skeleton h="150px" r="18px" />}>
          <div class="pf-ideas">
            <For
              each={ideas()}
              fallback={
                <div class="pf-noideas soft">
                  <Icon name="lightbulb" />
                  {t("lab.noIdeas")}
                </div>
              }
            >
              {(s) => (
                <article class="card pf-idea">
                  <Icon name={ICONS[s.id] ?? "flask-conical"} size={22} />
                  <h3>{tx(s.title)}</h3>
                  <p class="soft">{tx(s.why)}</p>
                  <div class="row between wrap gap-s">
                    <span class="muted">{t("lab.takes", { time: about(s.estimateSecs) })}</span>
                    <div class="row gap-s">
                      <Button size="s" tone="ghost" icon="sliders-horizontal" tip={t("lab.changeIt")} onClick={() => edit(s)} />
                      <Button size="s" tone="soft" onClick={() => start(d, s.experiment, s.estimateSecs)}>
                        {t("lab.tryIt")}
                      </Button>
                    </div>
                  </div>
                </article>
              )}
            </For>
          </div>
        </Show>
      </Show>
      <Show when={list()?.length}>
        <Section title={t("lab.yours")}>
          <div class="list">
            <For each={list()}>{(e) => <Row e={e} d={d} />}</For>
          </div>
        </Section>
      </Show>
    </section>
  );
}

function Row(props: { e: ExperimentInfo; d: InstData }) {
  const e = () => props.e;
  const task = () => taskFor(e().id, "lab.run");
  const open = () => navigate(`${props.d.at("performance/lab")}/${e().id}`);
  const menu = (): MenuEntry[] => [
    { label: t("common.open"), icon: "arrow-right", onSelect: open },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: !!task(), onSelect: () => removeTest(e().id, e().name) },
  ];
  // The short answer needs the numbers, and only finished ones have an answer.
  const result = useQuery("lab.result", () => !!e().finishedAt && { id: e().id });
  const winner = () => result()?.variants.find((v) => v.id === result()!.winner)?.name;
  return (
    <div class="list-row pf-row" data-hover="" onContextMenu={(ev) => openMenu(ev, menu())}>
      <button type="button" class="pf-open" onClick={open}>
        <Icon name={task() ? "loader-circle" : e().finishedAt ? "circle-check" : "circle"} spin={!!task()} class={e().finishedAt ? "pf-done" : "muted"} />
        <span class="grow">
          <b class="truncate">{e().name}</b>
          <span class="muted truncate">
            {task() ? t("lab.runsOf", { done: e().runsDone, total: e().runsTotal }) : e().finishedAt ? (result() ? (winner() ? t("lab.won", { name: winner()! }) : t("lab.noWinner")) : "…") : e().runsDone ? t("lab.stopped", { done: e().runsDone, total: e().runsTotal }) : t("lab.notStarted")}
          </span>
        </span>
        <Show when={task()} fallback={<span class="muted">{ago(e().createdAt)}</span>}>
          <span class="pf-bar">
            <Progress value={task()!.progress} label={e().name} />
          </span>
        </Show>
      </button>
      <MenuButton size="s" tone="ghost" icon="ellipsis" tip={t("common.more")} items={menu} />
    </div>
  );
}
