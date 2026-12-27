// "Find the guilty mod for me": a guided search that halves the suspects with every start.
import { createSignal, For, Match, Show, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { BisectState, Symptom } from "../../../api/types";
import { num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { gameOf } from "../../../lib/state";
import { play } from "../../../shell/actions";
import { Button, confirm, Empty, ErrorNote, Icon, type IconName, Progress, Skeleton, toast, toastError } from "../../../ui/kit";
import { reload } from "../ops";
import { type InstData, isMod, useInst } from "../data";
import { EntryIcon } from "../parts";
import { applyFix } from "./Crash";

export function Bisect() {
  const d = useInst();
  const state = useQuery("bisect.state", () => ({ instance: d.id }), {
    on: (e) => (e.type === "game" && e.state.instance === d.id) || (e.type === "contentChanged" && e.instance === d.id),
  });
  const stop = async () => {
    const s = state();
    if (s?.phase === "testing" && !(await confirm({ title: t("instance.stopSearch"), body: t("instance.stopSearchBody"), confirm: t("instance.stopSearch") }))) return;
    try {
      const r = await call("bisect.stop", { instance: d.id });
      if (r.missing.length) toast({ tone: "warn", title: t("instance.searchMissing", { count: r.missing.length }), body: r.missing.join(", ") });
      await reload(d);
      await state.refetch();
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <div class="ins-bisect">
      <div class="ins-subhead">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={() => navigate(d.at("logs"))} />
        <div class="grow">
          <h2>{t("instance.findForMe")}</h2>
        </div>
        <Show when={state()?.phase === "testing"}>
          <Button tone="danger" icon="circle-stop" onClick={stop}>
            {t("instance.stopSearch")}
          </Button>
        </Show>
      </div>
      <Show when={!state.error()} fallback={<ErrorNote error={state.error()} retry={state.refetch} />}>
        <Show when={state()} fallback={<Skeleton h="260px" r="18px" />}>
          {(s) => (
            <Switch>
              <Match when={s().phase === "idle"}>
                <Intro d={d} onStart={state.set} />
              </Match>
              <Match when={s().phase === "testing"}>
                <Testing d={d} s={s()} onState={state.set} />
              </Match>
              <Match when={s().phase === "done" && s().result}>
                <Result d={d} s={s()} onClose={stop} />
              </Match>
            </Switch>
          )}
        </Show>
      </Show>
    </div>
  );
}

const SYMPTOMS: [Symptom, IconName][] = [
  ["crash", "bug"],
  ["visual", "eye"],
  ["performance", "gauge"],
];

function Intro(props: { d: InstData; onStart: (s: BisectState) => void }) {
  const [symptom, setSymptom] = createSignal<Symptom>("crash");
  const mods = () => props.d.content()?.filter((i) => isMod(i) && i.entry.enabled).length ?? 0;
  const rounds = () => Math.max(1, Math.ceil(Math.log2(Math.max(2, mods()))) + 1);
  return (
    <Show when={mods() > 1} fallback={<Empty icon="scan-search" title={t("instance.fewMods")}>{t("instance.fewModsBody")}</Empty>}>
      <div class="card ins-verdict">
        <h3>{t("instance.searchTitle")}</h3>
        <ol class="ins-steps">
          <li>{t("instance.searchStep1", { count: mods() })}</li>
          <li>{t("instance.searchStep2")}</li>
          <li>{t("instance.searchStep3", { count: rounds() })}</li>
        </ol>
        <p class="soft">{t("instance.searchSafe")}</p>
        <b>{t("instance.whatsWrong")}</b>
        <div class="ins-symptoms" role="radiogroup" aria-label={t("instance.whatsWrong")}>
          <For each={SYMPTOMS}>
            {([id, icon]) => (
              <button type="button" role="radio" aria-checked={symptom() === id} onClick={() => setSymptom(id)}>
                <Icon name={icon} />
                <b>{t(`instance.sym_${id}`)}</b>
                <span class="muted">{t(`instance.sym_${id}Hint`)}</span>
              </button>
            )}
          </For>
        </div>
        <div>
          <Button
            tone="primary"
            size="l"
            icon="scan-search"
            disabled={!!gameOf(props.d.id)}
            onClick={async () => props.onStart(await call("bisect.start", { instance: props.d.id, symptom: symptom() }))}
          >
            {t("instance.startSearch")}
          </Button>
        </div>
      </div>
    </Show>
  );
}

function Testing(props: { d: InstData; s: BisectState; onState: (s: BisectState) => void }) {
  const [list, setList] = createSignal(false);
  const running = () => !!gameOf(props.d.id);
  const answer = async (bad: boolean) => {
    props.onState(await call("bisect.answer", { instance: props.d.id, bad }));
    await reload(props.d);
  };
  return (
    <div class="card ins-verdict">
      <span class="muted">{t("instance.testNumber", { n: props.s.stepsDone + 1, total: Math.max(props.s.stepsExpected, props.s.stepsDone + 1) })}</span>
      <Progress value={props.s.stepsDone / Math.max(1, props.s.stepsExpected)} label={t("instance.findForMe")} />
      <h3>{t("instance.suspectsLeft", { count: props.s.suspectsLeft })}</h3>
      <p>{tx(props.s.instruction)}</p>
      <div class="row wrap">
        <Show
          when={!running()}
          fallback={
            <span class="row gap-s soft">
              <span class="dot" data-tone="ok" data-live="" />
              {t(props.s.canClose ? "instance.canClose" : "instance.gameOpen")}
            </span>
          }
        >
          <Button tone="primary" size="l" icon="play" onClick={() => play(props.d.id)}>
            {t("instance.startTest")}
          </Button>
        </Show>
        <Show when={!running()}>
          <span class="soft">{t("instance.stillThere")}</span>
          <Button icon="circle-x" onClick={() => answer(true)}>
            {t("instance.stillBad")}
          </Button>
          <Button icon="circle-check" onClick={() => answer(false)}>
            {t("instance.nowGood")}
          </Button>
        </Show>
      </div>
      <Show when={props.s.automatic}>
        <p class="muted">{t("instance.automatic")}</p>
      </Show>
      <div>
        <button type="button" class="ins-link" aria-expanded={list()} onClick={() => setList(!list())}>
          {t(list() ? "instance.hide" : "instance.whichOn", { on: num(props.s.enabled.length), off: num(props.s.disabled.length) })}
        </button>
      </div>
      <Show when={list()}>
        <div class="ins-onoff">
          <For
            each={
              [
                ["common.enabled", props.s.enabled],
                ["common.disabled", props.s.disabled],
              ] as const
            }
          >
            {([label, mods]) => (
              <div>
                <b>
                  {t(label)} <span class="muted num">{num(mods.length)}</span>
                </b>
                <For each={mods}>{(m) => <span class="truncate">{m.name}</span>}</For>
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

function Result(props: { d: InstData; s: BisectState; onClose: () => void }) {
  const r = () => props.s.result!;
  const [done, setDone] = createSignal<ReadonlySet<string>>(new Set());
  return (
    <>
      <div class="card ins-verdict">
        <h3>{t(r().modsToBlame ? "instance.foundIt" : "instance.notMods")}</h3>
        <For each={r().culprits}>
          {(g) => (
            <div class="ins-suspects">
              <For each={g.mods}>
                {(m) => (
                  <div class="row gap-s">
                    <EntryIcon url={props.d.item(m.path)?.iconUrl} name={m.name} size={44} />
                    <b>{m.name}</b>
                  </div>
                )}
              </For>
            </div>
          )}
        </For>
        <p>{tx(r().explanation)}</p>
      </div>
      <Show when={r().fixes.length}>
        <section class="ins-section">
          <header>
            <h2>{t("instance.whatToDo")}</h2>
          </header>
          <div class="list">
            <For each={r().fixes}>
              {(f) => (
                <div class="ins-fix">
                  <Icon name={done().has(f.id) ? "circle-check" : "wrench"} />
                  <span class="grow">
                    <b>{tx(f.label)}</b>
                    <span class="muted">{tx(f.detail)}</span>
                  </span>
                  <Show when={f.action.type !== "manual" && !done().has(f.id)}>
                    <Button tone="soft" onClick={async () => (await applyFix(props.d, f)) && setDone((s) => new Set(s).add(f.id))}>
                      {t("instance.doIt")}
                    </Button>
                  </Show>
                </div>
              )}
            </For>
          </div>
        </section>
      </Show>
      <div class="row" style={{ "margin-top": "18px" }}>
        <Button icon="check" onClick={props.onClose}>
          {t("instance.closeSearch")}
        </Button>
      </div>
    </>
  );
}
