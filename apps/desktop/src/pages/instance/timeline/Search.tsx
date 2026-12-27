// "It worked on Tuesday": find the change that broke the game, one try at a time.
import { createEffect, createMemo, createSignal, For, Match, on, Show, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { HistoryCulprit, NoticeAction, TimelineBisectState, TimelineEntry } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { useEvent, useQuery } from "../../../lib/query";
import { navigate, query } from "../../../lib/router";
import { gameOf, taskFor } from "../../../lib/state";
import { play } from "../../../shell/actions";
import { Button, Callout, confirm, Empty, ErrorNote, Icon, type IconName, Progress, Select, Skeleton, toastError } from "../../../ui/kit";
import { SubHead } from "../content/SubHead";
import { useInst } from "../data";
import { EntryIcon } from "../parts";
import { restore, running } from "./actions";
import { Keys } from "./Diff";
import { isAbout, moment, optionName, say, setupRows, titleOf } from "./model";

/** Tells the core that holding out proves nothing, because the problem is not a crash. */
const BY_EYE = 86_400;

export function Search() {
  const d = useInst();
  const state = useQuery("timeline.bisectState", () => ({ instance: d.id }), { on: (e) => isAbout(e, "timeline.bisect", d.id) });
  const list = useQuery("timeline.list", () => ({ instance: d.id }), { on: (e) => isAbout(e, "timeline", d.id) });
  const byId = createMemo(() => new Map(list()?.entries.map((e) => [e.id, e])));
  const stop = async () => {
    if (state()?.phase !== "done" && !(await confirm({ title: t("timeline.stopTitle"), body: t("timeline.stopBody"), confirm: t("timeline.stop") }))) return;
    await call("timeline.bisectStop", { instance: d.id });
    await state.refetch();
    navigate(d.at("timeline"));
  };
  const busy = () => ["steps", "changes", "lines"].includes(state()?.phase ?? "");
  return (
    <div class="tl-search">
      <SubHead title={t("timeline.searchTitle")} back={() => navigate(d.at("timeline"))}>
        <Show when={busy()}>
          <Button tone="danger" icon="circle-stop" disabled={!!(state()?.scratch && gameOf(state()!.scratch!))} onClick={stop}>
            {t("timeline.stop")}
          </Button>
        </Show>
      </SubHead>
      <Show when={!state.error() && !list.error()} fallback={<ErrorNote error={state.error() ?? list.error()} retry={() => (void list.refetch(), state.refetch())} />}>
        <Show when={state() && list()} fallback={<Skeleton h="280px" r="18px" />}>
          <Switch>
            <Match when={state()!.phase === "idle"}>
              <Intro entries={list()!.entries} head={list()!.head} byId={byId()} onStart={state.set} />
            </Match>
            <Match when={busy()}>
              <Testing s={state()!} byId={byId()} onState={state.set} />
            </Match>
            <Match when={state()!.result}>{(r) => <Result r={r()} tries={state()!.stepsDone} byId={byId()} onClose={stop} />}</Match>
          </Switch>
        </Show>
      </Show>
    </div>
  );
}

function Intro(props: { entries: TimelineEntry[]; head?: string | null; byId: Map<string, TimelineEntry>; onStart: (s: TimelineBisectState) => void }) {
  const d = useInst();
  // Only what led to the present can be searched step by step.
  const line = createMemo(() => {
    const out: TimelineEntry[] = [];
    for (let e = props.head ? props.byId.get(props.head) : undefined; e && !out.includes(e); e = e.parent ? props.byId.get(e.parent) : undefined) out.push(e);
    return out;
  });
  const worked = (e: TimelineEntry) => e.outcomes.some((o) => o.result === "worked");
  // The present may be the newest point itself, and that one is the broken one.
  const choices = () => line().slice(1);
  const best = () => choices().find((e) => worked(e) && !e.outcomes.some((o) => o.result === "crashed")) ?? choices().at(-1);
  const asked = query().get("good") ?? "";
  const [good, setGood] = createSignal<string | undefined>(asked);
  const chosen = () => props.byId.get(good() ?? "") ?? best();
  const [eye, setEye] = createSignal(false);
  const [world, setWorld] = createSignal("");
  const worlds = useQuery("worlds.list", () => ({ instance: d.id }));
  const tries = () => {
    const i = line().findIndex((e) => e.id === chosen()?.id);
    return Math.max(1, Math.ceil(Math.log2(Math.max(2, i + 1))) + 2);
  };
  const start = async (alone: boolean) => {
    const s = await call("timeline.bisect", { instance: d.id, good: chosen()!.id, world: world() || null, surviveSecs: eye() ? BY_EYE : 30 });
    props.onStart(s);
    if (alone && !s.result) await call("timeline.bisectRun", { instance: d.id });
  };
  const KINDS: [boolean, IconName, string][] = [
    [false, "bug", "crash"],
    [true, "eye", "other"],
  ];
  return (
    <Show when={choices().length} fallback={<Empty icon="scan-search" title={t("timeline.tooShort")}>{t("timeline.tooShortBody")}</Empty>}>
      <div class="card tl-step">
        <h3>{t("timeline.searchLead")}</h3>
        <p>{t("timeline.searchBody")}</p>
        <div class="tl-ask">
          <b>{t("timeline.whenWorked")}</b>
          <Select
            label={t("timeline.whenWorked")}
            value={chosen()?.id}
            onChange={setGood}
            searchable={choices().length > 8}
            options={(choices().some((e) => e.id === chosen()?.id) ? choices() : [chosen()!, ...choices()]).map((e) => ({
              value: e.id,
              label: `${moment(e.at)} · ${titleOf(e, props.byId)}`,
              hint: worked(e) ? t("timeline.markWorked") : undefined,
              icon: worked(e) ? ("circle-check" as const) : ("circle" as const),
            }))}
          />
          <Show when={chosen()}>{(e) => <span class="hint">{t(worked(e()) ? "timeline.provenGood" : "timeline.notProven")}</span>}</Show>
        </div>
        <div class="tl-ask">
          <b>{t("timeline.whatIsWrong")}</b>
          <div class="ins-symptoms" role="radiogroup" aria-label={t("timeline.whatIsWrong")}>
            <For each={KINDS}>
              {([v, icon, id]) => (
                <button type="button" role="radio" aria-checked={eye() === v} onClick={() => setEye(v)}>
                  <Icon name={icon} />
                  <b>{t(`timeline.wrong_${id}`)}</b>
                  <span class="muted">{t(`timeline.wrong_${id}Hint`)}</span>
                </button>
              )}
            </For>
          </div>
        </div>
        <Show when={worlds()?.length}>
          <div class="tl-ask">
            <b>{t("timeline.needWorld")}</b>
            <Select label={t("timeline.needWorld")} value={world()} onChange={setWorld} options={[{ value: "", label: t("timeline.noWorld") }, ...worlds()!.map((w) => ({ value: w.folder, label: w.name, icon: "globe" as const }))]} />
          </div>
        </Show>
        <p class="muted">{t("timeline.searchSafe", { count: tries() })}</p>
        <div class="row wrap">
          <Button tone="primary" size="l" icon="scan-search" disabled={!chosen() || running(d)} onClick={() => start(false)}>
            {t("timeline.startSearch")}
          </Button>
          <Show when={!eye()}>
            <Button size="l" icon="wand-sparkles" disabled={!chosen() || running(d)} onClick={() => start(true)}>
              {t("timeline.searchAlone")}
            </Button>
          </Show>
        </div>
        <Show when={!eye()}>
          <span class="hint">{t("timeline.searchAloneHint")}</span>
        </Show>
      </div>
    </Show>
  );
}

function Testing(props: { s: TimelineBisectState; byId: Map<string, TimelineEntry>; onState: (s: TimelineBisectState) => void }) {
  const d = useInst();
  const s = () => props.s;
  const copy = () => s().scratch ?? "";
  const game = () => gameOf(copy());
  const alone = () => taskFor(d.id, "timeline.bisect");
  const eye = () => Number((s().instruction.args as { secs?: number } | undefined)?.secs ?? 0) >= BY_EYE;
  const left = () => Math.max(1, s().stepsExpected - s().stepsDone);
  const [tried, setTried] = createSignal(false);
  const [unsure, setUnsure] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  createEffect(
    on([() => s().stepsDone, () => s().phase], () => {
      setTried(false);
      setUnsure(false);
    }),
  );
  useEvent((e) => {
    if (e.type === "game" && e.state.instance === copy() && ["exited", "crashed"].includes(e.state.phase)) setTried(true);
  });
  const answer = async (bad: boolean) => {
    if (busy()) return;
    setBusy(true);
    try {
      props.onState(await call("timeline.bisectAnswer", { instance: d.id, bad }));
    } catch (e) {
      toastError(e);
    } finally {
      setBusy(false);
    }
  };
  const testing = () => (s().testing ? props.byId.get(s().testing!) : undefined);
  return (
    <div class="card tl-step">
      <div class="row between">
        <b class="tl-try">{t("timeline.tryNumber", { n: s().stepsDone + 1 })}</b>
        <span class="muted">{t("timeline.triesLeft", { count: left() })}</span>
      </div>
      <Progress value={s().stepsDone / Math.max(1, s().stepsExpected)} label={t("timeline.searchTitle")} />
      <Switch>
        <Match when={s().phase === "steps"}>
          <h3>{t("timeline.testPoint", { when: testing() ? moment(testing()!.at) : "" })}</h3>
          <Show when={testing()}>{(e) => <p class="soft">{titleOf(e(), props.byId)}</p>}</Show>
        </Match>
        <Match when={s().phase === "changes" || s().phase === "lines"}>
          <h3>{t(s().phase === "lines" ? "timeline.testLines" : "timeline.testChanges")}</h3>
          <Show when={s().applied.length} fallback={<p class="soft">{t("timeline.testNone")}</p>}>
            <p class="soft">{t("timeline.testApplied")}</p>
            <ul class="tl-applied">
              <For each={s().applied.slice(0, 12)}>{(x) => <li>{changeName(x)}</li>}</For>
              <Show when={s().applied.length > 12}>
                <li class="muted">{t("timeline.andMore", { count: s().applied.length - 12 })}</li>
              </Show>
            </ul>
          </Show>
        </Match>
      </Switch>
      <Show
        when={!alone()}
        fallback={
          <Callout tone="accent" icon="wand-sparkles" title={t("timeline.aloneTitle")} actions={<Button size="s" onClick={() => call("tasks.cancel", { id: alone()!.id })}>{t("timeline.pause")}</Button>}>
            {tx(alone()!.stage) || t("timeline.aloneBody")}
          </Callout>
        }
      >
        <Show
          when={!game()}
          fallback={
            <div class="tl-running">
              <span class="dot" data-tone="ok" data-live="" />
              <span>{t(eye() ? "timeline.playingEye" : "timeline.playing")}</span>
            </div>
          }
        >
          <div class="tl-buttons" aria-busy={busy()}>
            <Button tone={tried() ? "neutral" : "primary"} size="l" icon="play" onClick={() => play(copy())}>
              {t(tried() ? "timeline.playAgain" : "timeline.playTest")}
            </Button>
            <button type="button" class="tl-answer" data-tone="ok" onClick={() => void answer(false)}>
              <Icon name="circle-check" size={26} />
              <b>{t("timeline.itWorks")}</b>
            </button>
            <button type="button" class="tl-answer" data-tone="danger" onClick={() => void answer(true)}>
              <Icon name="circle-x" size={26} />
              <b>{t("timeline.itIsBroken")}</b>
            </button>
            <button type="button" class="tl-answer" onClick={() => setUnsure(true)}>
              <Icon name="circle-help" size={26} />
              <b>{t("timeline.cannotTell")}</b>
            </button>
          </div>
        </Show>
        <Show when={unsure()} fallback={<p class="muted">{t(eye() ? "timeline.howToEye" : "timeline.howTo")}</p>}>
          <Callout icon="lightbulb" title={t("timeline.unsureTitle")}>
            {t("timeline.unsureBody")}
          </Callout>
        </Show>
      </Show>
    </div>
  );
}

const changeName = (x: HistoryCulprit["changes"][number]) => {
  if (!x.paths.length && x.keys?.length) return setupRows(x.keys).map((k) => `${k.key}: ${k.before} → ${k.after}`).join(", ");
  if (x.label.key.includes(".file") || x.label.key.endsWith(".place")) return x.paths[0]!.slice(x.paths[0]!.lastIndexOf("/") + 1);
  return say(x.label);
};

function Result(props: { r: HistoryCulprit; tries: number; byId: Map<string, TimelineEntry>; onClose: () => void }) {
  const d = useInst();
  const bad = () => props.byId.get(props.r.bad);
  const good = () => props.byId.get(props.r.good);
  const [fixed, setFixed] = createSignal(false);
  const fix = async (f: NoticeAction) => {
    const p = f.params as { snapshot: string; only: string[] };
    if (await restore(d, p.snapshot, { only: p.only, title: t(p.only.length ? "timeline.fixedOne" : "timeline.fixedAll") })) setFixed(true);
  };
  const only = (f: NoticeAction) => (f.params as { only: string[] }).only.length > 0;
  return (
    <div class="card tl-step tl-verdict">
      <span class="tl-found">
        <Icon name={fixed() ? "circle-check" : "target"} size={30} />
      </span>
      <h3>{t(fixed() ? "timeline.fixedTitle" : props.r.changes.length ? "timeline.foundTitle" : "timeline.foundStep", { count: props.r.changes.length })}</h3>
      <For each={props.r.changes}>
        {(c) => {
          const mod = () => c.paths.map((p) => d.item(p.replace(/\.disabled$/, ""))).find(Boolean);
          const isFile = () => c.label.key.includes(".file");
          return (
            <div class="tl-culprit">
              <EntryIcon url={mod()?.iconUrl} name={changeName(c)} size={48} />
              <div class="grow">
                <b>{changeName(c)}</b>
                <Show when={c.keys?.length && c.paths.length}>
                  <Keys list={c.keys!.map((k) => (c.paths[0] === "options.txt" ? { ...k, key: optionName(k.key) } : k))} raw />
                </Show>
                <Show when={isFile() && !c.keys?.length}>
                  <span class="muted">{t("timeline.fileChanged")}</span>
                </Show>
              </div>
            </div>
          );
        }}
      </For>
      <p class="soft">
        <Show when={props.r.changes.length > 1}>{t("timeline.onlyTogether")} </Show>
        {t(props.r.changes.length ? "timeline.whenItBroke" : "timeline.noSingle", { good: good() ? moment(good()!.at) : "", bad: bad() ? moment(bad()!.at) : moment(props.r.at) })} {t("timeline.foundIn", { count: props.tries })}
      </p>
      <Show when={!fixed()}>
        <div class="row wrap">
          <For each={props.r.fixes}>
            {(f, i) => (
              <Button size="l" tone={i() === 0 ? "primary" : "neutral"} icon={only(f) ? "undo-2" : "history"} disabled={running(d)} onClick={() => fix(f)}>
                {tx(f.label)}
              </Button>
            )}
          </For>
        </div>
      </Show>
      <div class="row">
        <Button tone={fixed() ? "primary" : "ghost"} icon="check" onClick={props.onClose}>
          {t("timeline.closeSearch")}
        </Button>
        <Show when={!fixed() && bad()}>
          <Button tone="ghost" onClick={() => navigate(`${d.at("timeline")}?p=${props.r.bad}`)}>
            {t("timeline.seePoint")}
          </Button>
        </Show>
      </div>
    </div>
  );
}
