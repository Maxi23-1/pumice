// Every session, and what one session was like.
import { createMemo, createResource, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { StartupReport } from "../../api/types";
import { bytes, date, dateTime, duration, num, percent, t } from "../../lib/i18n";
import { navigate, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { Badge, Button, confirm, Dialog, Empty, Icon, type IconName, Select, toast, VirtualList } from "../../ui/kit";
import { language } from "../../lib/i18n";
import { causeOf } from "./causes";
import { dayKey, dayTime, hoursOf, type Run } from "./data";
import { CompareDialog } from "./Performance";
import { seconds, Who } from "./parts";

const clock = (ms: number) => new Intl.DateTimeFormat(language(), { timeStyle: "short" }).format(ms);
const placesOf = (r: Run) => [...new Set(r.visits.map((v) => v.name))];

export function Sessions(props: { runs: Run[]; nameOf: (id: string) => string; instance?: string; day?: string; onSession: (r: Run) => void }) {
  const ids = createMemo(() => [...new Set(props.runs.map((r) => r.instance))].map((id) => ({ value: id, label: props.nameOf(id) })).sort((a, b) => a.label.localeCompare(b.label)));
  const list = createMemo(() =>
    props.runs.filter((r) => (!props.instance || r.instance === props.instance) && (!props.day || dayKey(r.startedAt) === props.day || [...hoursOf(r)].some((h) => dayKey(h.at) === props.day))),
  );
  return (
    <>
      <div class="in-filters">
        <Select size="s" label={t("insights.instance")} value={props.instance ?? ""} onChange={(v) => setQuery({ instance: v || null })} options={[{ value: "", label: t("insights.allInstances"), icon: "boxes" }, ...ids()]} />
        <Show when={props.day}>
          {(d) => (
            <button type="button" class="chip" aria-pressed="true" onClick={() => setQuery({ day: null })}>
              {date(dayTime(d()))}
              <Icon name="x" />
            </button>
          )}
        </Show>
        <span class="muted num">{t("insights.sessionCount", { count: list().length })}</span>
      </div>
      <Show when={list().length} fallback={<Empty icon="history" title={t("common.noResults")} actions={<Button onClick={() => setQuery({ instance: null, day: null })}>{t("insights.showEverything")}</Button>} />}>
        <div class="card in-runs">
          <VirtualList items={list()} rowHeight={62}>
            {(r) => (
              <button type="button" class="in-run" onClick={() => props.onSession(r)}>
                <Who id={r.instance} size={36} />
                <span class="grow">
                  <b class="truncate">{props.nameOf(r.instance)}</b>
                  <span class="muted truncate">{[dateTime(r.startedAt), ...placesOf(r)].join(" · ")}</span>
                </span>
                <Show when={r.crashed}>
                  <Badge tone="danger" icon="bug">
                    {t("insights.crashed")}
                  </Badge>
                </Show>
                <span class="fps num muted">{r.fpsAvg ? t("insights.fps", { n: Math.round(r.fpsAvg) }) : ""}</span>
                <span class="time num">{duration(r.activeSecs)}</span>
              </button>
            )}
          </VirtualList>
        </div>
      </Show>
    </>
  );
}

export function SessionDialog(props: { run: Run; runs: Run[]; name: string; onClose: () => void }) {
  const r = () => props.run;
  const [other, setOther] = createSignal<Run>();
  // Not every session was recorded in this detail. Then this part is simply not there.
  const [startup] = createResource<StartupReport | undefined>(() => call("perf.startup", { instance: r().instance, session: r().session }).catch(() => undefined));
  const rest = createMemo(() => props.runs.filter((x) => x.instance === r().instance && x.session !== r().session));
  const previous = () => rest().find((x) => x.startedAt < r().startedAt);
  const known = () => !!instanceById(r().instance);

  const steps = createMemo(() => {
    const out: { at: number; icon: IconName; text: string; secs?: number; bad?: boolean }[] = [];
    out.push({ at: r().startedAt, icon: "play", text: r().startupMs ? t("insights.startedIn", { time: seconds(r().startupMs!) }) : t("insights.started") });
    for (const v of r().visits)
      out.push({ at: v.startedAt, icon: v.kind === "server" ? "server" : "globe", text: v.name, secs: Math.max(0, ((v.endedAt ?? r().endedAt ?? v.startedAt) - v.startedAt) / 1000) });
    if (r().endedAt) out.push({ at: r().endedAt!, icon: r().crashed ? "bug" : "square", text: r().crashed ? causeOf(r().ruleId) : t(r().killed ? "insights.stopped" : "insights.closed"), bad: r().crashed });
    return out;
  });
  const facts = createMemo(() => {
    const x = r();
    const out: [string, string, string?][] = [];
    if (x.fpsAvg) out.push([t("insights.metric_fps"), t("insights.fps", { n: Math.round(x.fpsAvg) }), x.fpsLow ? t("insights.lowFps", { n: Math.round(x.fpsLow) }) : undefined]);
    if (x.rssPeak) out.push([t("insights.memoryMost"), bytes(x.rssPeak), x.heapPeak && x.heapMax ? t("insights.heapUse", { used: percent(x.heapPeak / x.heapMax), max: bytes(x.heapMax) }) : undefined]);
    if (x.gcMaxMs) out.push([t("insights.longestPause"), t("insights.ms", { n: Math.round(x.gcMaxMs) }), t("insights.pauseWhy")]);
    if (x.cpuAvg) out.push([t("insights.cpu"), percent(x.cpuAvg / 100), undefined]);
    out.push([t("insights.version"), `Minecraft ${x.mcVersion}`, [x.loader.replace(/^\w/, (c) => c.toUpperCase()), x.modCount ? t("insights.mods", { count: x.modCount }) : ""].filter(Boolean).join(", ")]);
    return out;
  });

  const remove = async () => {
    const yes = await confirm({ title: t("insights.deleteOne"), body: t("insights.deleteOneBody"), confirm: t("common.delete"), tone: "danger", icon: "trash-2" });
    if (!yes) return;
    await call("stats.delete", { session: r().session });
    toast({ tone: "ok", title: t("insights.deleted", { count: 1 }) });
    props.onClose();
  };

  return (
    <Dialog
      open
      width={680}
      title={props.name}
      onClose={props.onClose}
      footer={
        <>
          <Button tone="ghost" icon="trash-2" onClick={remove}>
            {t("common.delete")}
          </Button>
          <span class="grow" />
          <Show when={known()}>
            <Button icon="file-text" onClick={() => navigate(`/instance/${encodeURIComponent(r().instance)}/logs?run=${encodeURIComponent(r().session)}`)}>
              {t("insights.openLog")}
            </Button>
            <Show when={r().crashed}>
              <Button tone="primary" icon="scan-search" onClick={() => navigate(`/instance/${encodeURIComponent(r().instance)}/logs?crash=${encodeURIComponent(r().session)}`)}>
                {t("insights.whyCrash")}
              </Button>
            </Show>
          </Show>
        </>
      }
    >
      <div class="col in-session">
        <p class="muted">
          {dateTime(r().startedAt)} · {duration(r().activeSecs)}
        </p>
        <ol class="in-steps">
          <For each={steps()}>
            {(s) => (
              <li data-bad={s.bad ? "" : undefined}>
                <span class="num muted">{clock(s.at)}</span>
                <Icon name={s.icon} size={17} />
                <span class="grow truncate">{s.text}</span>
                <span class="num muted">{s.secs === undefined ? "" : duration(s.secs)}</span>
              </li>
            )}
          </For>
        </ol>
        <dl class="in-facts" data-tight="">
          <For each={facts()}>
            {([label, value, note]) => (
              <div>
                <dt>{label}</dt>
                <dd>
                  <b>{value}</b>
                  <span class="muted">{note}</span>
                </dd>
              </div>
            )}
          </For>
        </dl>
        <Show when={startup()}>{(s) => <Startup s={s()} />}</Show>
        <Show when={known() && rest().length}>
          <div class="in-with">
            <span class="grow">{t("insights.compareWith")}</span>
            <Show when={previous()}>
              {(p) => (
                <Button size="s" onClick={() => void setOther(p())}>
                  {t("insights.theOneBefore")}
                </Button>
              )}
            </Show>
            <Select
              size="s"
              label={t("insights.compareWith")}
              placeholder={t("insights.another")}
              value={undefined as string | undefined}
              onChange={(id) => setOther(rest().find((x) => x.session === id))}
              options={rest().slice(0, 200).map((x) => ({ value: x.session, label: dateTime(x.startedAt), hint: duration(x.activeSecs) }))}
            />
          </div>
        </Show>
      </div>
      <Show when={other()} keyed>
        {(o) => {
          const [a, b] = o.startedAt < r().startedAt ? [o, r()] : [r(), o];
          return (
            <CompareDialog
              title={t("insights.twoSessions")}
              instance={r().instance}
              a={{ label: dateTime(a.startedAt), session: a.session, contentHash: a.contentHash }}
              b={{ label: dateTime(b.startedAt), session: b.session, contentHash: b.contentHash }}
              onClose={() => setOther()}
            />
          );
        }}
      </Show>
    </Dialog>
  );
}

/** Where the time of a start went. */
function Startup(props: { s: StartupReport }) {
  const stages = () => props.s.stages.filter((x) => x.ms >= 50);
  const max = () => Math.max(1, ...stages().map((x) => x.ms));
  const mods = () => props.s.mods.slice(0, 5);
  return (
    <div>
      <h4 class="in-h4">{t("insights.startupStages")}</h4>
      <div class="in-stages">
        <For each={stages()}>
          {(x) => (
            <>
              <span>{t(`insights.stage_${x.stage}`)}</span>
              <span class="in-bar">
                <i style={{ transform: `scaleX(${x.ms / max()})` }} />
              </span>
              <span class="num">{x.ms < 950 ? t("insights.ms", { n: x.ms }) : t("common.seconds", { n: num(x.ms / 1000, 1) })}</span>
            </>
          )}
        </For>
      </div>
      <Show when={mods().length}>
        <h4 class="in-h4">{t("insights.slowMods")}</h4>
        <ul class="in-changes">
          <For each={mods()}>
            {(m) => (
              <li>
                <span class="grow">{m.name}</span>
                <span class="muted">{t(`insights.time_${m.confidence}`)}</span>
                <span class="num">{t("common.seconds", { n: num(m.ms / 1000, 1) })}</span>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </div>
  );
}
