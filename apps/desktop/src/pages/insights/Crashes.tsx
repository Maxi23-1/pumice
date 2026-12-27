// What crashed, how often and why. The full explanation of one crash is on the page of its instance.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { call } from "../../api/client";
import type { CrashFile } from "../../api/types";
import { dateTime, duration, num, t } from "../../lib/i18n";
import { navigate, setQuery } from "../../lib/router";
import { instanceById, instances } from "../../lib/state";
import { Button, Empty, Icon, Select } from "../../ui/kit";
import { causeOf } from "./causes";
import type { Run } from "./data";
import { Who } from "./parts";

const fileName = (p: string) => p.split(/[\\/]/).pop()!;

interface Item {
  instance: string;
  at: number;
  title: string;
  note: string;
  open?: () => void;
}

export function Crashes(props: { runs: Run[]; nameOf: (id: string) => string; instance?: string }) {
  const [files, setFiles] = createSignal<{ instance: string; f: CrashFile }[]>([]);
  createEffect(
    on(
      () => instances().map((i) => i.id).join(),
      async () => {
        const all = await Promise.all(instances().map((i) => call("crash.list", { instance: i.id }).then((l) => l.map((f) => ({ instance: i.id, f })), () => [])));
        setFiles(all.flat());
      },
    ),
  );
  const own = createMemo(() => props.runs.filter((r) => !props.instance || r.instance === props.instance));
  const crashed = createMemo(() => own().filter((r) => r.crashed));
  const items = createMemo<Item[]>(() => {
    const known = new Set(crashed().flatMap((r) => (r.crashReport ? [`${r.instance}/${fileName(r.crashReport)}`] : [])));
    const at = (id: string, q: string) => (instanceById(id) ? () => navigate(`/instance/${encodeURIComponent(id)}/logs?${q}`) : undefined);
    return [
      ...crashed().map((r) => ({
        instance: r.instance,
        at: r.endedAt ?? r.startedAt,
        title: causeOf(r.ruleId),
        note: r.readyAt ? t("insights.crashAfter", { time: duration(r.activeSecs) }) : t("insights.crashStarting"),
        open: at(r.instance, `crash=${encodeURIComponent(r.session)}`),
      })),
      // Reports from before Pumice kept a history, or of games started elsewhere.
      ...files()
        .filter((x) => (!props.instance || x.instance === props.instance) && !known.has(`${x.instance}/${fileName(x.f.file)}`))
        .map((x) => ({ instance: x.instance, at: x.f.time, title: x.f.title, note: t("insights.reportOnly"), open: at(x.instance, `report=${encodeURIComponent(x.f.file)}`) })),
    ].sort((a, b) => b.at - a.at);
  });
  const causes = createMemo(() => {
    const n = new Map<string, number>();
    for (const r of crashed()) n.set(causeOf(r.ruleId), (n.get(causeOf(r.ruleId)) ?? 0) + 1);
    return [...n].sort((a, b) => b[1] - a[1]);
  });
  const ids = createMemo(() => [...new Set([...props.runs.filter((r) => r.crashed).map((r) => r.instance), ...files().map((f) => f.instance)])]);
  const [all, setAll] = createSignal(false);

  return (
    <Show when={ids().length} fallback={<Empty icon="shield-check" title={t("insights.noCrashes")}>{t("insights.noCrashesBody")}</Empty>}>
      <div class="in-filters">
        <Select
          size="s"
          label={t("insights.instance")}
          value={props.instance ?? ""}
          onChange={(v) => setQuery({ instance: v || null })}
          options={[{ value: "", label: t("insights.allInstances"), icon: "boxes" }, ...ids().map((id) => ({ value: id, label: props.nameOf(id) }))]}
        />
      </div>
      <p class="in-say">
        {crashed().length
          ? t("insights.crashRate", { crashes: t("insights.crashCount", { count: crashed().length }), sessions: t("insights.sessionCount", { count: own().length }), n: num(Math.max(1, Math.round(own().length / crashed().length))) })
          : t("insights.noCrashSessions")}
      </p>
      <div class="in-crashes">
        <Show when={causes().length}>
          <section class="card in-pad">
            <h3 class="in-h4">{t("insights.causes")}</h3>
            <ul class="in-causes">
              <For each={causes()}>
                {([title, n]) => (
                  <li>
                    <span class="in-rank-line">
                      <span>{title}</span>
                      <b class="num">{num(n)}</b>
                    </span>
                    <span class="in-bar">
                      <i style={{ transform: `scaleX(${n / causes()[0]![1]})` }} />
                    </span>
                  </li>
                )}
              </For>
            </ul>
          </section>
        </Show>
        <section class="card in-runs">
          <For each={all() ? items() : items().slice(0, 30)}>
            {(x) => (
              <button type="button" class="in-run" disabled={!x.open} onClick={() => x.open?.()}>
                <Who id={x.instance} size={36} />
                <span class="grow">
                  <b class="truncate">{x.title}</b>
                  <span class="muted truncate">
                    {props.nameOf(x.instance)} · {dateTime(x.at)} · {x.note}
                  </span>
                </span>
                <Show when={x.open}>
                  <Icon name="chevron-right" />
                </Show>
              </button>
            )}
          </For>
          <Show when={items().length > 30 && !all()}>
            <Button tone="ghost" onClick={() => void setAll(true)}>
              {t("insights.showAll", { n: num(items().length) })}
            </Button>
          </Show>
        </section>
      </div>
    </Show>
  );
}
