// Why a server stopped: what happened, who did it and what to do, in that order. Everything
// technical is folded away below.
import { createEffect, createMemo, createSignal, For, Match, on, Show, Switch } from "solid-js";
import { call, callRaw } from "../../../api/client";
import type { CrashAnalysis, Diagnosis, Fix, ServerView, TaskInfo } from "../../../api/types";
import { copyText, openExternal } from "../../../lib/files";
import { t, tx } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { Badge, Button, confirm, Icon, Skeleton, toast, toastError } from "../../../ui/kit";
import { openDialog } from "../../worlds/shared";
import { EulaDialog } from "./notes";
import { asError, done, serverPath, startServer, stopServer } from "./shared";

const sure = (c: number) => (c >= 0.8 ? "high" : c >= 0.5 ? "medium" : "low");

export function Crash(props: { server: ServerView; onClose?: () => void }) {
  const s = () => props.server;
  const [a, setA] = createSignal<CrashAnalysis>();
  const [failed, setFailed] = createSignal(false);
  const [solved, setSolved] = createSignal<ReadonlySet<string>>(new Set());
  const [full, setFull] = createSignal(false);
  const crashed = () => s().status.phase === "crashed";
  const load = async () => {
    setA();
    setFailed(false);
    setSolved(new Set<string>());
    // Without it, what the state of the server says is still shown.
    await call("hosting.crash", { server: s().id }).then(setA, () => setFailed(true));
  };
  createEffect(on(createMemo(() => `${s().id} ${s().status.startedAt} ${s().status.phase}`), () => void load()));
  const main = () => a()?.diagnoses[0];
  const others = () => a()?.diagnoses.slice(1) ?? [];
  const waiting = () => crashed() && s().status.restartAt;
  const good = () => solved().size > 0;
  const calm = () => main()?.ruleId === "no-crash";
  const apply = async (f: Fix) => {
    const act = f.action;
    if (act.type === "link") return void (await openExternal(act.url));
    if (act.type !== "call") return;
    if (act.method === "hosting.content.search") return navigate(`${serverPath(s().id, "content")}?view=find&q=${encodeURIComponent((act.params as { query: string }).query)}`);
    if (act.method === "hosting.acceptEula") return void openDialog((close) => <EulaDialog server={s()} close={close} onDone={() => setSolved((x) => new Set(x).add(f.id))} />);
    if (!f.safe && !(await confirm({ title: tx(f.label), body: tx(f.detail), confirm: tx(f.label), tone: "danger" }))) return;
    try {
      const r = (await callRaw(act.method, act.params)) as Partial<TaskInfo> | undefined;
      if (r?.id && r.kind && r.state) await done(r as TaskInfo);
      setSolved((x) => new Set(x).add(f.id));
    } catch (e) {
      toastError(asError(e));
    }
  };
  const first = (d: Diagnosis) => d.fixes.find((f) => f.auto && f.safe && f.action.type === "call")?.id;
  const Row = (p: { f: Fix; main?: boolean }) => (
    <div class="hst-fix">
      <Icon name={solved().has(p.f.id) ? "circle-check" : p.f.action.type === "manual" ? "lightbulb" : "wrench"} />
      <span class="grow">
        <b>{tx(p.f.label)}</b>
        <span class="muted">{tx(p.f.detail)}</span>
      </span>
      <Switch>
        <Match when={solved().has(p.f.id)}>
          <span class="muted">{t("common.done")}</span>
        </Match>
        <Match when={p.f.action.type !== "manual"}>
          <Button tone={p.main ? "primary" : p.f.safe ? "soft" : "danger"} onClick={() => apply(p.f)}>
            {t("hosting.doIt")}
          </Button>
        </Match>
      </Switch>
    </div>
  );
  const Suspects = (p: { d: Diagnosis }) => (
    <Show when={p.d.suspects.length}>
      <p class="hst-suspects">
        <span class="muted">{t("hosting.suspects")}</span>
        <For each={p.d.suspects.slice(0, 4)}>{(x) => <Badge icon="puzzle">{x.name}</Badge>}</For>
      </p>
    </Show>
  );
  return (
    <div class="hst-stack" data-part="hosting-failure">
      <section class="hst-failure" data-tone={good() || calm() ? "ok" : waiting() || !crashed() ? "warn" : "danger"} role="alert">
        <Icon name={good() || calm() ? "circle-check" : waiting() ? "rotate-cw" : "life-buoy"} size={28} />
        <div class="grow">
          <h2>{good() ? t("hosting.fixedTitle") : main() ? tx(main()!.title) : tx(s().status.failure?.reason)}</h2>
          <p>{good() ? t("hosting.fixedBody") : main() ? tx(main()!.explanation) : tx(s().status.failure?.advice)}</p>
          <Show when={!good() && main()}>{(d) => <Suspects d={d()} />}</Show>
          <Show when={waiting() && !good()}>
            <p>{t("hosting.restartsSoon")}</p>
          </Show>
          <div class="row wrap gap-s">
            <Show when={crashed() && !waiting()}>
              <Button tone={good() ? "primary" : "neutral"} icon="power" onClick={() => startServer(s())}>
                {t("hosting.startAgain")}
              </Button>
            </Show>
            <Show when={waiting()}>
              <Button icon="pause" onClick={async () => void (await stopServer(s()))}>
                {t("hosting.dontRestart")}
              </Button>
            </Show>
            <Show when={props.onClose}>
              <Button onClick={() => props.onClose!()}>{t("common.close")}</Button>
            </Show>
          </div>
        </div>
      </section>
      <Show when={a()} fallback={<Show when={!failed()}><Skeleton h="120px" r="var(--p-radius-l)" /></Show>}>
        <Show when={main()!.fixes.length}>
          <section class="hst-group">
            <h2>{t("hosting.whatToDo")}</h2>
            <div class="list">
              <For each={main()!.fixes}>{(f) => <Row f={f} main={f.id === first(main()!)} />}</For>
            </div>
          </section>
        </Show>
        <Show when={others().length}>
          <details class="hst-fold">
            <summary>{t("hosting.alsoPossible", { count: others().length })}</summary>
            <For each={others()}>
              {(d) => (
                <div class="hst-other">
                  <b>{tx(d.title)}</b>
                  <Badge>{t(`hosting.sure_${sure(d.confidence)}`)}</Badge>
                  <p class="soft">{tx(d.explanation)}</p>
                  <Suspects d={d} />
                  <div class="list">
                    <For each={d.fixes}>{(f) => <Row f={f} />}</For>
                  </div>
                </div>
              )}
            </For>
          </details>
        </Show>
        <Show when={!calm()}>
          <div class="row wrap gap-s">
            <Button size="s" tone="ghost" iconEnd={full() ? "chevron-up" : "chevron-down"} aria-expanded={full()} onClick={() => void setFull(!full())}>
              {t("hosting.forHelpers")}
            </Button>
            <Button
              size="s"
              tone="ghost"
              icon="shield-check"
              onClick={async () => {
                await copyText(a()!.report);
                toast({ tone: "ok", title: t("hosting.reportCopied"), body: t("hosting.copiedSafe") });
              }}
            >
              {t("hosting.copyReport")}
            </Button>
            <Show when={s().status.failure?.report}>
              <Button size="s" tone="ghost" icon="folder-open" onClick={() => call("hosting.openFolder", { server: s().id })}>
                {t("hosting.crashReport")}
              </Button>
            </Show>
          </div>
          <Show when={full()}>
            <pre class="hst-report mono selectable">{a()!.report}</pre>
          </Show>
        </Show>
      </Show>
    </div>
  );
}
