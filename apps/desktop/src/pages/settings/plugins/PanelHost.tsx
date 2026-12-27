// Draws the panels that plugins describe. A plugin only ever sends a tree of plain data; every
// element on screen is one of ours, so panels follow the theme and cannot reach the page.
//
//   <PanelHost plugin="com.example.goals" panel="goals" />
import { createEffect, createSignal, For, Match, on, onCleanup, Show, Switch } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { assetUrl, call } from "../../../api/client";
import type { PanelNode, PanelTone, PluginContribution, PluginPanelDef, PluginPanelLocation } from "../../../api/types";
import { num, t } from "../../../lib/i18n";
import { useEvent, useQuery } from "../../../lib/query";
import { LineChart } from "../../../ui/charts";
import { Button, confirm, ErrorNote, Icon, type IconName, Progress, Select, Skeleton, Switch as Toggle, TextField, toastError } from "../../../ui/kit";
import { icons } from "../../../ui/icon-data";
import { Markdown } from "./markdown";
import "./plugins.css";

/** Icons named by plugins, when we have them. */
export const pluginIcon = (name: string | null | undefined): IconName => (name && Object.hasOwn(icons, name) ? (name as IconName) : "puzzle");

/** What active plugins add. Reloads when plugins change. */
export const usePlugins = () => useQuery("plugins.contributions", () => ({}), { on: ["pluginsChanged"] });

/** The panels meant for one place, such as the side panel. */
export function panelsAt(list: PluginContribution[] | undefined, location: PluginPanelLocation): { plugin: string; name: string; def: PluginPanelDef }[] {
  return (list ?? []).flatMap((c) => (c.contributes.panels ?? []).filter((d) => d.location === location).map((def) => ({ plugin: c.plugin, name: c.name, def })));
}

type Send = (action: string, value?: unknown) => Promise<void>;
type Node<T extends PanelNode["type"]> = Extract<PanelNode, { type: T }>;

export function PanelHost(props: { plugin: string; panel: string; instance?: string }) {
  const [view, setView] = createStore<{ tree?: PanelNode }>({});
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(false);
  let ticket = 0;
  let stale = false;
  const where = () => ({ id: props.plugin, panel: props.panel, instance: props.instance });

  const show = async (ask: () => Promise<{ tree: PanelNode }>) => {
    const mine = ++ticket;
    setBusy(true);
    try {
      const r = await ask();
      if (mine !== ticket) return;
      // Keeps the elements that did not change, so a field does not lose the cursor.
      setView("tree", reconcile(r.tree, { key: null, merge: true }));
      setError(undefined);
    } catch (e) {
      if (mine !== ticket) return;
      if (view.tree) toastError(e);
      else setError(e);
    } finally {
      if (mine === ticket) setBusy(false);
    }
  };
  const load = () => {
    if (document.visibilityState === "hidden") {
      stale = true;
      return;
    }
    stale = false;
    void show(() => call("plugins.panel", where()));
  };
  const send: Send = (action, value) => show(() => call("plugins.panelEvent", { ...where(), action, value: value ?? null }));

  createEffect(
    on([() => props.plugin, () => props.panel, () => props.instance], () => {
      setView("tree", undefined);
      load();
    }),
  );
  let timer: ReturnType<typeof setTimeout> | undefined;
  useEvent((e) => {
    if (e.type !== "custom" || e.topic !== "plugin.panel") return;
    const p = e.payload as { plugin: string; panel: string };
    if (p.plugin !== props.plugin || p.panel !== props.panel) return;
    clearTimeout(timer);
    timer = setTimeout(load, 60);
  });
  const wake = () => stale && document.visibilityState === "visible" && load();
  document.addEventListener("visibilitychange", wake);
  onCleanup(() => {
    ticket++;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", wake);
  });

  return (
    <div class="pp" data-part="plugin-panel" aria-busy={busy()}>
      <Show when={!error()} fallback={<ErrorNote error={error()} retry={load} />}>
        <Show when={view.tree} fallback={<Skeleton h="120px" r="var(--p-radius-m)" />}>
          {(n) => <Element node={n()} send={send} />}
        </Show>
      </Show>
    </div>
  );
}

const toneClass = (x: PanelTone | undefined) => (x && x !== "normal" ? x : undefined);

function Children(props: { nodes: PanelNode[]; send: Send }) {
  return <For each={props.nodes}>{(n) => <Element node={n} send={props.send} />}</For>;
}

function Element(props: { node: PanelNode; send: Send }) {
  const is = <T extends PanelNode["type"]>(type: T) => (props.node.type === type ? (props.node as Node<T>) : undefined);
  return (
    <Switch>
      <Match when={is("text")}>{(n) => <p class="pp-text" data-tone={toneClass(n().tone)}>{n().text}</p>}</Match>
      <Match when={is("heading")}>
        {(n) => (
          <div class="pp-heading" role="heading" aria-level={(n().level ?? 2) + 1} data-level={n().level ?? 2}>
            {n().text}
          </div>
        )}
      </Match>
      <Match when={is("markdown")}>{(n) => <Markdown text={n().text} />}</Match>
      <Match when={is("button")}>{(n) => <PanelButton node={n()} send={props.send} />}</Match>
      <Match when={is("list")}>
        {(n) => (
          <Show when={n().items.length} fallback={<p class="muted">{n().empty}</p>}>
            <div class="pp-list">
              <For each={n().items}>
                {(i) => {
                  const inside = () => (
                    <>
                      <Show when={i.image}>{(s) => <img src={picture(s())} width={34} height={34} alt="" loading="lazy" />}</Show>
                      <span class="grow">
                        <b class="truncate">{i.title}</b>
                        <Show when={i.subtitle}>
                          <span class="muted truncate">{i.subtitle}</span>
                        </Show>
                      </span>
                      <Show when={i.meta}>
                        <span class="muted num">{i.meta}</span>
                      </Show>
                    </>
                  );
                  return (
                    <Show when={i.action} fallback={<div class="pp-item">{inside()}</div>}>
                      {(a) => (
                        <button type="button" class="pp-item" onClick={() => void props.send(a(), i.value)}>
                          {inside()}
                          <Icon name="chevron-right" class="muted" />
                        </button>
                      )}
                    </Show>
                  );
                }}
              </For>
            </div>
          </Show>
        )}
      </Match>
      <Match when={is("table")}>
        {(n) => (
          <div class="pp-table">
            <table>
              <thead>
                <tr>
                  <For each={n().columns}>{(c) => <th scope="col">{c}</th>}</For>
                </tr>
              </thead>
              <tbody>
                <For each={n().rows}>
                  {(r) => (
                    <tr>
                      <For each={r}>{(c) => <td class="num">{c == null ? "" : typeof c === "object" ? JSON.stringify(c) : String(c)}</td>}</For>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        )}
      </Match>
      <Match when={is("input")}>{(n) => <PanelInput node={n()} send={props.send} />}</Match>
      <Match when={is("select")}>
        {(n) => (
          <div class="label">
            <span>{n().label}</span>
            <Select label={n().label} value={n().value} options={n().options} onChange={(v) => void props.send(n().action, v)} />
          </div>
        )}
      </Match>
      <Match when={is("switch")}>
        {(n) => (
          <div class="pp-switch">
            <div class="grow">
              <b>{n().label}</b>
              <Show when={n().description}>
                <span class="muted">{n().description}</span>
              </Show>
            </div>
            <Toggle checked={n().value} label={n().label} onChange={(v) => props.send(n().action, v)} />
          </div>
        )}
      </Match>
      <Match when={is("progress")}>
        {(n) => (
          <div class="pp-progress" data-tone={toneClass(n().tone)}>
            <Show when={n().label}>
              <span>{n().label}</span>
            </Show>
            <Progress value={n().value} label={n().label} />
          </div>
        )}
      </Match>
      <Match when={is("image")}>{(n) => <img class="pp-image" src={picture(n().src)} alt={n().alt ?? ""} width={n().width ?? undefined} loading="lazy" />}</Match>
      <Match when={is("chart")}>{(n) => <PanelChart node={n()} />}</Match>
      <Match when={is("row")}>
        {(n) => (
          <div class="pp-row" data-wrap={n().wrap ? "" : undefined}>
            <Children nodes={n().children} send={props.send} />
          </div>
        )}
      </Match>
      <Match when={is("column")}>
        {(n) => (
          <div class="pp-column">
            <Children nodes={n().children} send={props.send} />
          </div>
        )}
      </Match>
      <Match when={is("card")}>
        {(n) => (
          <section class="card pp-card">
            <Show when={n().title}>
              <h4>{n().title}</h4>
            </Show>
            <Children nodes={n().children} send={props.send} />
          </section>
        )}
      </Match>
    </Switch>
  );
}

/** The core already turned files of the plugin into asset paths and refused everything else. */
const picture = (src: string) => (src.startsWith("/plugin/") ? assetUrl(src) : src.startsWith("data:image/") ? src : undefined);

function PanelButton(props: { node: Node<"button">; send: Send }) {
  const n = () => props.node;
  const press = async () => {
    if (n().confirm && !(await confirm({ title: n().label, body: n().confirm!, confirm: n().label, tone: n().style === "danger" ? "danger" : "primary" }))) return;
    await props.send(n().action, n().value);
  };
  return (
    <Button size="s" tone={({ primary: "primary", ghost: "ghost", danger: "danger", normal: "neutral" } as const)[n().style ?? "normal"]} disabled={n().disabled} onClick={press}>
      {n().label}
    </Button>
  );
}

/** Sends what was typed after a pause, and at once on Enter or when leaving the field. */
function PanelInput(props: { node: Node<"input">; send: Send }) {
  const n = () => props.node;
  const [value, setValue] = createSignal("");
  let sent = "";
  let editing = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    const v = n().value ?? "";
    // An answer that arrives while typing must not undo the last letters.
    if (editing && v !== "" && v !== value()) return;
    sent = v;
    setValue(v);
  });
  const flush = () => {
    clearTimeout(timer);
    editing = false;
    if (value() === sent) return;
    sent = value();
    void props.send(n().action, n().kind === "number" ? (value() === "" ? null : Number(value())) : value());
  };
  const type = (v: string) => {
    editing = true;
    setValue(v);
    clearTimeout(timer);
    timer = setTimeout(flush, 350);
  };
  onCleanup(() => clearTimeout(timer));
  return (
    <label class="label pp-input">
      <span>{n().label}</span>
      <Show when={n().kind === "multiline"} fallback={<TextField type={n().kind === "number" ? "number" : "text"} value={value()} placeholder={n().placeholder} onInput={type} onCommit={flush} />}>
        <textarea class="field" value={value()} placeholder={n().placeholder} onInput={(e) => type(e.currentTarget.value)} onBlur={flush} />
      </Show>
    </label>
  );
}

const COLORS = ["var(--p-accent)", "var(--p-info)", "var(--p-ok)", "var(--p-danger)"];

function PanelChart(props: { node: Node<"chart"> }) {
  const n = () => props.node;
  const say = (v: number) => `${num(v, 1)}${n().unit ? ` ${n().unit}` : ""}`;
  const max = () => Math.max(1e-9, ...n().series.flatMap((s) => s.values.map((v) => v ?? 0)));
  const label = () => n().series.map((s) => s.name).join(", ");
  return (
    <div class="pp-chart">
      <Show when={n().series.length > 1}>
        <div class="pp-legend">
          <For each={n().series}>
            {(s, i) => (
              <span>
                <i style={{ background: COLORS[i() % COLORS.length] }} />
                {s.name}
              </span>
            )}
          </For>
        </div>
      </Show>
      <Show
        when={(n().kind ?? "bar") === "bar"}
        fallback={
          <LineChart
            label={label()}
            height={170}
            series={n().series.map((s, k) => ({ name: s.name, color: COLORS[k % COLORS.length], points: s.values.flatMap((y, x) => (y == null ? [] : [{ x, y }])) }))}
            formatX={(x) => n().labels[Math.round(x)] ?? ""}
            formatY={say}
          />
        }
      >
        <div class="pp-bars" role="img" aria-label={label()}>
          <For each={n().labels}>
            {(l, i) => (
              <div title={n().series.map((s) => `${n().series.length > 1 ? `${s.name}: ` : ""}${s.values[i()] == null ? t("plugins.noData") : say(s.values[i()]!)}`).join("\n")}>
                <span class="pp-bar">
                  <For each={n().series}>{(s, k) => <i style={{ height: `${Math.max(0, ((s.values[i()] ?? 0) / max()) * 100)}%`, background: COLORS[k() % COLORS.length] }} />}</For>
                </span>
                <span class="muted truncate num">{l}</span>
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

/** Every panel plugins put in one place, each in a card with its title. Nothing when there are none. */
export function PluginPanels(props: { location: PluginPanelLocation; instance?: string }) {
  const list = usePlugins();
  return (
    <For each={panelsAt(list(), props.location)}>
      {(x) => (
        <section class="card pl-placed" data-part="plugin-panel" data-plugin={x.plugin} aria-label={x.def.title}>
          <header>
            <Icon name={pluginIcon(x.def.icon)} size={17} />
            <b class="grow truncate">{x.def.title}</b>
            <span class="muted truncate">{x.name}</span>
          </header>
          <PanelHost plugin={x.plugin} panel={x.def.id} instance={props.instance} />
        </section>
      )}
    </For>
  );
}
