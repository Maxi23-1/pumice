// Everything that can be set, in words. Each change is saved at once; a running server takes the
// ones of the game over when it starts again.
import { createEffect, createMemo, createSignal, For, type JSX, Match, on, onCleanup, Show, Switch as Flow } from "solid-js";
import { call } from "../../../api/client";
import type { PropertyView, UpdateServerParams } from "../../../api/types";
import { pickFile } from "../../../lib/files";
import { num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { query, setQuery } from "../../../lib/router";
import { IconPicker } from "../../../ui/icon-picker";
import { Button, Callout, Empty, ErrorNote, Icon, SearchField, Select, Setting, Skeleton, Slider, Switch, TextField, toastError, tooltip } from "../../../ui/kit";
import { MemoryField } from "./memory";
import { MotdField } from "./motd";
import type { TabProps } from "./Server";
import { blockOf, isActive, restartServer, versionName } from "./shared";
import { changeVersion, PortSelect } from "./version";

const CATEGORIES = ["basics", "gameplay", "world", "performance", "network", "resource_pack"] as const;

export default function Settings(props: TabProps) {
  const s = () => props.server;
  const id = props.server.id;
  const view = useQuery("hosting.properties", () => ({ server: id }), { on: (e) => e.type === "hostingChanged" && e.server === id });
  const [text, setText] = createSignal(query().get("q") ?? "");
  const [expert, setExpert] = createSignal(false);
  createEffect(on(text, (v) => setQuery({ q: v }), { defer: true }));
  onCleanup(() => setQuery({ q: null }));

  const words = () => text().trim().toLowerCase();
  const hit = (...x: string[]) => !words() || x.join(" ").toLowerCase().includes(words());
  // Rows are keyed by the name of the setting, so that typing in one is not interrupted by the answer to another.
  const items = createMemo(() => new Map((view()?.items ?? []).map((p) => [p.key, p])));
  const keysOf = (cat: string) =>
    (view()?.items ?? [])
      .filter((p) => p.category === cat && p.key !== "server-port" && (words() ? hit(p.key, tx(p.name), tx(p.about)) : expert() || !p.advanced || p.changed))
      .map((p) => p.key);
  const set = async (key: string, value: string | null) => {
    try {
      view.set(await call("hosting.setProperties", { server: id, values: { [key]: value } }));
    } catch (e) {
      toastError(e);
      // Put back what the server really has.
      await view.refetch();
    }
  };
  const update = async (patch: Omit<UpdateServerParams, "server">) => {
    try {
      await call("hosting.update", { server: id, ...patch });
      await props.refresh();
    } catch (e) {
      toastError(e);
    }
  };
  const own = () =>
    hit(t("hosting.name"), t("hosting.look"), t("hosting.software"), t("hosting.version"), t("hosting.memory"), t("hosting.port"), "port", t("hosting.autoRestart"), t("hosting.keepRunning"), "java jvm", t("hosting.javaTitle"));
  const hidden = () => (view()?.items ?? []).filter((p) => p.advanced && !p.changed).length;
  const any = () => own() || CATEGORIES.some((c) => keysOf(c).length);

  return (
    <div class="hst-stack" data-part="hosting-settings">
      <div class="hst-set-tools">
        <SearchField value={text()} onInput={setText} placeholder={t("hosting.searchSettings")} fieldClass="grow" />
        <label class="row gap-s" onClick={(e) => e.preventDefault()}>
          <Switch label={t("hosting.expert")} checked={expert()} onChange={setExpert} />
          <span onClick={() => setExpert(!expert())}>{t("hosting.expert")}</span>
        </label>
      </div>
      <Show when={view()?.restartNeeded}>
        <Callout
          tone="warn"
          icon="rotate-cw"
          title={t("hosting.restartNeeded")}
          actions={
            <Button size="s" tone="primary" icon="rotate-cw" onClick={() => restartServer(s())}>
              {t("hosting.restart")}
            </Button>
          }
        >
          {t("hosting.restartNeededBody")}
        </Callout>
      </Show>
      <Show when={own()}>
        <Group title={t("hosting.set_own")}>
          <Setting title={t("hosting.name")}>
            <TextField value={s().name} maxLength={80} onCommit={(v) => v.trim() && v.trim() !== s().name && update({ name: v.trim() })} aria-label={t("hosting.name")} fieldClass="hst-wide" />
          </Setting>
          <Setting title={t("hosting.look")} stack>
            <IconPicker value={blockOf(s())} onPick={(b) => update({ icon: `block:${b}` })} />
          </Setting>
          <Setting title={t("hosting.software")} hint={t("hosting.softwareHint")}>
            <b class="truncate">{versionName(s())}</b>
            <Button onClick={() => changeVersion(s())}>{t("hosting.changeDots")}</Button>
          </Setting>
          <Setting title={t("hosting.port")} hint={isActive(s()) ? t("hosting.nextStart") : t("hosting.portHint")}>
            <PortSelect value={s().port} server={s().id} onChange={(port) => port && port !== s().port && update({ port })} />
          </Setting>
          <Setting title={t("hosting.memory")} hint={isActive(s()) ? t("hosting.nextStart") : t("hosting.memoryAbout")} stack>
            <MemoryField value={s().memoryMb} software={s().software} mods={s().content?.filter((c) => c.enabled).length} onCommit={(memoryMb) => update({ memoryMb })} />
          </Setting>
          <Setting title={t("hosting.autoRestart")} hint={t("hosting.autoRestartHint")}>
            <Switch label={t("hosting.autoRestart")} checked={!!s().autoRestart} onChange={(autoRestart) => update({ autoRestart })} />
          </Setting>
          <Setting title={t("hosting.keepRunning")} hint={t("hosting.keepRunningHint")}>
            <Switch label={t("hosting.keepRunning")} checked={!!s().keepRunning} onChange={(keepRunning) => update({ keepRunning })} />
          </Setting>
          <Show when={expert() || (words() && hit("java jvm", t("hosting.javaTitle")))}>
            <Java {...props} update={update} />
          </Show>
        </Group>
      </Show>
      <Show when={view.error()}>{(e) => <ErrorNote error={e()} retry={view.refetch} />}</Show>
      <Show when={view()} fallback={<Show when={!view.error()}><Skeleton h="260px" r="var(--p-radius-l)" /></Show>}>
        <For each={CATEGORIES}>
          {(cat) => {
            const keys = createMemo(() => keysOf(cat), undefined, { equals: (a, b) => a?.join() === b?.join() });
            return (
              <Show when={keys().length}>
                <Group title={t(`hosting.set_${cat}`)}>
                  <For each={keys()}>
                    {(key) => {
                      const p = createMemo((old: PropertyView | undefined) => items().get(key) ?? old, undefined);
                      return <Show when={p()}>{(x) => <Property p={x()} server={s()} set={(v) => set(key, v)} />}</Show>;
                    }}
                  </For>
                </Group>
              </Show>
            );
          }}
        </For>
        <Show when={(expert() || words()) && view()!.other.some((o) => hit(o.key, o.value))}>
          <Group title={t("hosting.set_other")} hint={t("hosting.set_otherHint")}>
            <For each={view()!.other.filter((o) => hit(o.key, o.value))}>
              {(o) => (
                <Setting title={o.key}>
                  <TextField value={o.value} onCommit={(v) => v !== o.value && set(o.key, v)} aria-label={o.key} fieldClass="hst-wide" />
                </Setting>
              )}
            </For>
          </Group>
        </Show>
        <Show when={!any()}>
          <Empty icon="search" title={t("common.noResults")} />
        </Show>
        <Show when={!expert() && !words() && hidden()}>
          <Button tone="ghost" icon="chevron-down" style={{ "align-self": "center" }} onClick={() => void setExpert(true)}>
            {t("hosting.showHidden", { count: hidden() })}
          </Button>
        </Show>
      </Show>
    </div>
  );
}

const Group = (props: { title: string; hint?: string; children: JSX.Element }) => (
  <section class="hst-group">
    <h2>{props.title}</h2>
    <Show when={props.hint}>
      <p class="muted">{props.hint}</p>
    </Show>
    <div class="card">{props.children}</div>
  </section>
);

function Property(props: { p: PropertyView; server: TabProps["server"]; set: (v: string | null) => Promise<void> }) {
  const p = () => props.p;
  const [dragged, setDragged] = createSignal<number>();
  const n = () => {
    const k = p().kind;
    return k.type === "number" ? k : undefined;
  };
  const choices = () => {
    const k = p().kind;
    return k.type === "choice" ? k : undefined;
  };
  const [bad, setBad] = createSignal(false);
  const number = (v: string) => {
    const x = Number(v.trim());
    const ok = /^-?\d+$/.test(v.trim()) && x >= n()!.min && x <= n()!.max;
    setBad(!ok);
    if (ok && v.trim() !== p().value) void props.set(v.trim());
  };
  const hint = () => (
    <>
      {tx(p().about)}
      <Show when={bad()}>
        <span class="hst-bad"> {t("hosting.range", { min: num(n()!.min), max: num(n()!.max) })}</span>
      </Show>
    </>
  );
  const title = () => tx(p().name);
  return (
    <div class="hst-prop" data-changed={p().changed ? "" : undefined}>
      <Setting title={title()} hint={hint()} stack={p().key === "motd"}>
        <Show when={p().changed && p().key !== "motd"}>
          <button type="button" class="hst-reset" aria-label={t("hosting.reset")} ref={(el) => tooltip(el, () => t("hosting.resetTo", { value: shownDefault(p()) }))} onClick={() => props.set(null)}>
            <Icon name="rotate-ccw" size={15} />
          </button>
        </Show>
        <Flow>
          <Match when={p().key === "motd"}>
            <MotdField value={p().value} name={props.server.name} icon={props.server} onCommit={(v) => v !== p().value && props.set(v)} />
          </Match>
          <Match when={p().kind.type === "toggle"}>
            <Switch label={title()} checked={p().value === "true"} onChange={(v) => props.set(String(v))} />
          </Match>
          <Match when={choices()}>
            {(k) => (
              <Select
                label={title()}
                value={p().value}
                onChange={(v) => props.set(v)}
                style={{ "min-width": "180px" }}
                options={[
                  ...k().options.map((o) => ({ value: o.value, label: tx(o.label) })),
                  // Mods and data packs bring values of their own.
                  ...(k().options.some((o) => o.value === p().value) ? [] : [{ value: p().value, label: p().value }]),
                ]}
              />
            )}
          </Match>
          <Match when={n() && n()!.max - n()!.min <= 40}>
            <div class="row hst-slide">
              <Slider label={title()} value={Number(p().value)} min={n()!.min} max={n()!.max} onInput={setDragged} onCommit={(v) => (setDragged(), void props.set(String(v)))} />
              <b class="num">{dragged() ?? p().value}</b>
            </div>
          </Match>
          <Match when={n()}>
            <TextField value={p().value} inputmode="numeric" invalid={bad()} onCommit={number} onInput={() => setBad(false)} aria-label={title()} fieldClass="hst-num" />
          </Match>
          <Match when={true}>
            <TextField value={p().value} onCommit={(v) => v !== p().value && props.set(v)} aria-label={title()} fieldClass="hst-wide" />
          </Match>
        </Flow>
      </Setting>
    </div>
  );
}

function shownDefault(p: PropertyView): string {
  const d = String(p.default);
  if (p.kind.type === "toggle") return t(d === "true" ? "common.enabled" : "common.disabled");
  if (p.kind.type === "choice") return tx(p.kind.options.find((o) => o.value === d)?.label) || d;
  return d || t("hosting.nothing");
}

function Java(props: TabProps & { update: (p: Omit<UpdateServerParams, "server">) => Promise<void> }) {
  const s = () => props.server;
  const plan = useQuery("hosting.javaOptions", () => ({ server: s().id }), { on: (e) => e.type === "hostingChanged" && e.server === s().id });
  const [open, setOpen] = createSignal(false);
  const own = () => (s().java?.mode === "path" ? (s().java as { path: string }).path : undefined);
  const pick = async () => {
    const path = await pickFile({ title: t("hosting.javaPick"), extensions: navigator.userAgent.includes("Windows") ? ["exe"] : undefined });
    if (path) await props.update({ java: { mode: "path", path } });
  };
  return (
    <>
      <Setting title={t("hosting.javaTitle")} hint={own() ?? t("hosting.javaAuto", { version: s().javaMajor || "?" })}>
        <Show when={own()}>
          <Button tone="ghost" onClick={() => props.update({ java: { mode: "auto" } })}>
            {t("common.auto")}
          </Button>
        </Show>
        <Button icon="coffee" onClick={pick}>
          {t("hosting.javaChoose")}
        </Button>
      </Setting>
      <Setting title={t("hosting.preset")} hint={tx(plan()?.why)}>
        <Switch label={t("hosting.preset")} checked={(s().jvmPreset ?? "auto") === "auto"} onChange={(v) => props.update({ jvmPreset: v ? "auto" : "none" })} />
      </Setting>
      <Setting title={t("hosting.jvmArgs")} hint={t("hosting.jvmArgsHint")} stack>
        <TextField value={(s().jvmArgs ?? []).join(" ")} onCommit={(v) => props.update({ jvmArgs: v.split(/\s+/).filter(Boolean) })} aria-label={t("hosting.jvmArgs")} placeholder="-Dexample=true" />
        <Show when={plan()}>
          {(p) => (
            <>
              <For each={p().warnings}>{(w) => <Callout tone="warn">{tx(w)}</Callout>}</For>
              <Button size="s" tone="ghost" iconEnd={open() ? "chevron-up" : "chevron-down"} aria-expanded={open()} style={{ "align-self": "flex-start" }} onClick={() => void setOpen(!open())}>
                {t("hosting.allArgs", { count: p().args.length })}
              </Button>
              <Show when={open()}>
                <pre class="hst-args mono selectable">{p().args.join("\n")}</pre>
              </Show>
            </>
          )}
        </Show>
      </Setting>
    </>
  );
}
