// What happened, who did it and what to do, in that order. Everything technical is further down.
import { createMemo, createSignal, For, Match, onMount, Show, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { CrashAnalysis, Diagnosis, Fix, KeyFacts } from "../../../api/types";
import { copyText, openExternal } from "../../../lib/files";
import { t, tx } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { play } from "../../../shell/actions";
import { Badge, Button, confirm, ErrorNote, Icon, Skeleton, toast, toastError } from "../../../ui/kit";
import { run } from "../api";
import { type InstData, useInst } from "../data";
import * as ops from "../ops";
import { EntryIcon } from "../parts";

/** Put a fix into practice. Resolves to true when something changed. */
export async function applyFix(d: InstData, f: Fix): Promise<boolean> {
  const a = f.action;
  if (f.id === "bisect" || (a.type === "call" && a.method === "bisect.start")) {
    navigate(d.at("logs/search"));
    return false;
  }
  if (f.id === "update-mods") {
    navigate(d.at("content/updates"));
    return false;
  }
  if (a.type === "link") {
    await openExternal(a.url);
    return false;
  }
  if (a.type !== "call") return false;
  if (!f.safe && !(await confirm({ title: tx(f.label), body: tx(f.detail), confirm: tx(f.label), tone: "danger" }))) return false;
  try {
    const p = a.params as { paths?: string[]; enabled?: boolean };
    // Through the same door as the Content tab, so that other mods and worlds are looked after.
    const entries = (p.paths ?? []).map((x) => d.item(x)?.entry).filter((e) => !!e);
    if (a.method === "content.toggle" && entries.length && entries.length === p.paths!.length) {
      await ops.toggle(d, entries, p.enabled ?? false);
      if (entries.some((e) => (d.item(e.path)?.entry.enabled ?? !p.enabled) !== (p.enabled ?? false))) return false;
    } else if (a.method === "content.remove" && entries.length) {
      if (!(await ops.remove(d, entries))) return false;
    } else await run(a.method, a.params);
    return true;
  } catch (e) {
    toastError(e);
    return false;
  }
}

const sure = (c: number) => (c >= 0.8 ? "high" : c >= 0.5 ? "medium" : "low");

export function CrashView(props: { session?: string; file?: string; onClose: () => void }) {
  const d = useInst();
  const [a, setA] = createSignal<CrashAnalysis>();
  const [error, setError] = createSignal<unknown>();
  const [done, setDone] = createSignal<ReadonlySet<string>>(new Set());
  const [full, setFull] = createSignal(false);
  const load = async () => {
    setError();
    try {
      setA(await call("crash.analyze", { instance: d.id, ...(props.file ? { file: props.file } : { session: props.session }) }));
    } catch (e) {
      // Without a record of that run, the newest report is still the right one.
      if (props.file) return void setError(e);
      await call("crash.analyze", { instance: d.id }).then(setA, setError);
    }
  };
  onMount(() => {
    void load();
    d.dismissCrash();
  });
  const main = () => a()?.diagnoses[0];
  const others = () => a()?.diagnoses.slice(1) ?? [];
  const fixes = createMemo(() => [...(main()?.fixes ?? [])].sort((x, y) => Number(y.auto && y.safe) - Number(x.auto && x.safe)));
  const canSearch = () => (d.content()?.filter((i) => i.entry.kind === "mod" && i.entry.enabled).length ?? 0) > 1;
  const listed = () => fixes().filter((f) => f.id !== "bisect");
  const apply = async (f: Fix) => {
    if (await applyFix(d, f)) setDone((s) => new Set(s).add(f.id));
  };
  return (
    <div class="ins-crash-view">
      <div class="ins-subhead">
        <Button tone="ghost" icon="arrow-left" tip={t("instance.backToLog")} onClick={props.onClose} />
        <div class="grow">
          <h2>{t("instance.whatHappened")}</h2>
        </div>
      </div>
      <Show when={error()}>
        <ErrorNote error={error()} retry={load} />
      </Show>
      <Show when={a()} fallback={<Show when={!error()}><Skeleton h="180px" r="18px" /></Show>}>
        <Show when={main()}>
          {(m) => (
            <>
              <section class="card ins-verdict">
                <div class="row gap-s">
                  <Badge tone={sure(m().confidence) === "high" ? "accent" : undefined} icon="scan-search">
                    {t(`instance.sure_${sure(m().confidence)}`)}
                  </Badge>
                </div>
                <h3>{tx(m().title)}</h3>
                <p>{tx(m().explanation)}</p>
                <Suspects d={d} m={m()} />
              </section>
              <Show when={done().size}>
                <div class="callout" data-tone="ok">
                  <Icon name="circle-check" />
                  <b class="grow">{t("instance.fixDone")}</b>
                  <Button tone="primary" icon="play" onClick={() => play(d.id)}>
                    {t("instance.tryAgain")}
                  </Button>
                </div>
              </Show>
              <section class="ins-section">
                <header>
                  <h2>{t("instance.whatToDo")}</h2>
                </header>
                <div class="list">
                  <For each={listed()}>{(f, i) => <FixRow f={f} first={i() === 0 && f.auto && f.safe} done={done().has(f.id)} onApply={() => apply(f)} />}</For>
                  <Show when={canSearch()}>
                    <div class="ins-fix">
                      <Icon name="scan-search" />
                      <span class="grow">
                        <b>{t("instance.findForMe")}</b>
                        <span class="muted">{t("instance.findForMeBody")}</span>
                      </span>
                      <Button onClick={() => navigate(d.at("logs/search"))}>{t("instance.startSearch")}</Button>
                    </div>
                  </Show>
                </div>
              </section>
            </>
          )}
        </Show>
        <Show when={others().length}>
          <section class="ins-section">
            <header>
              <h2>{t("instance.alsoPossible")}</h2>
            </header>
            <div class="list">
              <For each={others()}>{(o) => <Other d={d} o={o} onApply={apply} done={done()} skip={new Set(fixes().map((f) => f.id))} />}</For>
            </div>
          </section>
        </Show>
        <section class="ins-section">
          <header>
            <h2>{t("instance.forHelpers")}</h2>
            <span class="grow" />
            <Button size="s" tone="ghost" iconEnd={full() ? "chevron-up" : "chevron-down"} aria-expanded={full()} onClick={() => void setFull(!full())}>
              {t(full() ? "instance.hide" : "instance.showReport")}
            </Button>
            <Button
              size="s"
              icon="shield-check"
              tip={t("instance.copySafeTip")}
              onClick={async () => {
                await copyText(a()!.report);
                toast({ tone: "ok", title: t("instance.reportCopied"), body: t("instance.logCopiedSafe") });
              }}
            >
              {t("instance.copyReport")}
            </Button>
          </header>
          <Facts f={a()!.facts} />
          <Show when={full()}>
            <pre class="ins-report-text selectable mono">{a()!.report}</pre>
          </Show>
        </section>
      </Show>
    </div>
  );
}

function Suspects(props: { d: InstData; m: Diagnosis }) {
  return (
    <Show when={props.m.suspects.length}>
      <div class="ins-suspects">
        <For each={props.m.suspects.slice(0, 4)}>
          {(s) => (
            <div class="row gap-s">
              <EntryIcon url={s.file ? props.d.item(s.file)?.iconUrl : undefined} name={s.name} size={34} />
              <span>
                <b>{s.name}</b>
                {/* The reason names classes; helpers find them in the report. */}
                <span class="muted">{t(s.why.key === "crash.why.named" || s.why.key === "crash.why.reported" ? "instance.whyNamed" : "instance.whyRunning")}</span>
              </span>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}

function FixRow(props: { f: Fix; first: boolean; done: boolean; onApply: () => Promise<void> }) {
  const kind = () => (props.f.id === "update-mods" ? "go" : props.f.action.type);
  return (
    <div class="ins-fix">
      <Icon name={props.done ? "circle-check" : kind() === "link" ? "external-link" : kind() === "manual" ? "lightbulb" : "wrench"} style={props.done ? { color: "var(--p-ok)" } : undefined} />
      <span class="grow">
        <b>{tx(props.f.label)}</b>
        <span class="muted">{tx(props.f.detail)}</span>
      </span>
      <Switch>
        <Match when={props.done}>
          <span class="muted">{t("common.done")}</span>
        </Match>
        <Match when={kind() === "call"}>
          <Button tone={props.first ? "primary" : props.f.safe ? "soft" : "danger"} onClick={props.onApply}>
            {t("instance.doIt")}
          </Button>
        </Match>
        <Match when={kind() === "go"}>
          <Button onClick={props.onApply}>{t("instance.seeUpdates")}</Button>
        </Match>
        <Match when={kind() === "link"}>
          <Button iconEnd="external-link" onClick={props.onApply}>
            {t("common.open")}
          </Button>
        </Match>
      </Switch>
    </div>
  );
}

function Other(props: { d: InstData; o: Diagnosis; onApply: (f: Fix) => Promise<void>; done: ReadonlySet<string>; skip: Set<string> }) {
  const [open, setOpen] = createSignal(false);
  const fixes = () => props.o.fixes.filter((f) => !props.skip.has(f.id));
  return (
    <div>
      <button type="button" class="ins-report" aria-expanded={open()} onClick={() => setOpen(!open())}>
        <Icon name="circle-help" />
        <span class="grow">
          <b>{tx(props.o.title)}</b>
          <span class="muted">{t(`instance.sure_${sure(props.o.confidence)}`)}</span>
        </span>
        <Icon name={open() ? "chevron-up" : "chevron-down"} class="muted" />
      </button>
      <Show when={open()}>
        <div class="ins-other">
          <p class="soft">{tx(props.o.explanation)}</p>
          <Suspects d={props.d} m={props.o} />
        </div>
        <For each={fixes()}>{(f) => <FixRow f={f} first={false} done={props.done.has(f.id)} onApply={() => props.onApply(f)} />}</For>
      </Show>
    </div>
  );
}

function Facts(props: { f: KeyFacts }) {
  const rows = () =>
    (
      [
        ["c_minecraft", props.f.mcVersion],
        ["c_loader", props.f.loader],
        ["c_java", props.f.java],
        ["c_memory", props.f.maxMemoryMb ? `${props.f.maxMemoryMb} MB` : props.f.memory],
        ["c_gpu", props.f.gpu],
        ["c_os", props.f.os],
        ["c_mods", props.f.modCount?.toString()],
        ["c_exit", props.f.exitCode?.toString()],
      ] as [string, string | null | undefined][]
    ).filter(([, v]) => v);
  return (
    <dl class="ins-facts ins-facts-wide">
      <For each={rows()}>
        {([k, v]) => (
          <div>
            <dt>{t(`instance.${k}`)}</dt>
            <dd class="truncate" title={v!}>{v}</dd>
          </div>
        )}
      </For>
    </dl>
  );
}
