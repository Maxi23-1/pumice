// Putting things into instances: the plan, the questions worth asking, and the basket.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { Portal } from "solid-js/web";
import { ApiError, call, callRaw } from "../../api/client";
import type { ContentEntry, ContentKind, HorizonMod, InstallItem, InstallPlan, Instance, OptionalStep, PlanProblem, SearchHit, ShaderSupport, TaskInfo, Version, WorldInfo } from "../../api/types";
import { openExternal } from "../../lib/files";
import { bytes, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate, query } from "../../lib/router";
import { instanceById, instances, runTask, tasks, waitTask } from "../../lib/state";
import { openCreate } from "../../shell/create";
import { editionName, loaderName } from "../../shell/loaders";
import { InstanceIcon, RemoteIcon } from "../../ui/art";
import { PlanNotes, planTells } from "../instance/compat/PlanNotes";
import * as rust from "../instance/rust/model";
import { Badge, Button, Callout, Checkbox, confirm, Dialog, ErrorNote, Icon, Popover, SearchField, Skeleton, Spinner, toast, toastError } from "../../ui/kit";
import { ByHandHost, askByHand } from "./ByHand";
import { type Fit, fits, goesInside, keyOf, RUST } from "./model";
import { fromStore, preparedPlan, StoreHost } from "./stores";
import { StoreMark, storeName } from "./store-mark";

/** What the cards, the project page and the basket have in common. */
export type Item = Pick<SearchHit, "provider" | "projectId" | "kind" | "title" | "iconUrl" | "gameVersions" | "loaders"> & {
  versionId?: string;
  /** The same project in other stores. */
  alsoOn?: { provider: string; projectId: string }[];
};

interface Outcome {
  installed: ContentEntry[];
  plan: InstallPlan;
  /** The world that got the data packs, and their ids in it. */
  world?: string;
  packs?: string[];
}

/** The world people came from to look for data packs. What they add goes into it. */
export const packWorld = (instance: string | undefined) => (instance && query().get("instance") === instance ? (query().get("world") ?? undefined) : undefined);

// ---- what is there already -----------------------------------------------------------------

/** Something that is in an instance: a file, something of Rust Edition, or a map with its worlds. */
export interface Have {
  entry: Pick<ContentEntry, "path" | "name" | "version" | "enabled">;
  versionId?: string;
  rust?: HorizonMod;
  worlds?: string[];
}
export type Lookup = (h: { provider: string; projectId: string; slug?: string; alsoOn?: { provider: string; projectId: string }[] }) => Have | undefined;

/** What an instance has, by where it came from. Follows every change. */
export function useInstalled(instance: () => string | undefined): { find: Lookup; loaded: () => boolean } {
  const list = useQuery("content.list", () => (instance() ? { instance: instance()! } : undefined), {
    on: (e) => e.type === "contentChanged" && e.instance === instance(),
  });
  const own = useQuery("horizon.mods", () => (instanceById(instance())?.game === "horizon" ? { instance: instance()! } : undefined), {
    on: (e) => e.type === "contentChanged" && e.instance === instance(),
  });
  const maps = useQuery("content.maps", () => (instance() ? { instance: instance()! } : undefined), {
    on: (e) => e.type === "worldsChanged" && e.instance === instance(),
  });
  const index = createMemo(() => {
    const map = new Map<string, Have>();
    if (!instance()) return map;
    const isRust = instanceById(instance())?.game === "horizon";
    const files = new Map((isRust ? (own()?.items ?? []) : []).map((m) => [m.file, m]));
    for (const m of files.values()) map.set(`${RUST}:${m.id}`, { entry: { path: m.file, name: m.name, version: m.version, enabled: m.enabled }, rust: m });
    for (const m of maps() ?? []) map.set(keyOf(m), { entry: { path: m.folders[0]!, name: m.folders.join(", "), version: "", enabled: true }, versionId: m.versionId, worlds: m.folders });
    for (const file of list() ?? []) {
      // Whether it is on is written somewhere else in Rust Edition.
      const m = files.get(file.entry.path);
      const i = m ? { entry: { ...file.entry, enabled: m.enabled }, rust: m } : file;
      if (m && !file.entry.origin) continue;
      if (file.entry.origin) map.set(keyOf(file.entry.origin), i);
      else for (const id of file.entry.modIds ?? []) map.set(`id:${id.toLowerCase().replace(/[^a-z0-9]/g, "")}`, i);
    }
    return map;
  });
  return {
    find: (h) => {
      const m = index();
      if (!m.size) return undefined;
      return (
        m.get(keyOf(h)) ??
        h.alsoOn?.map((x) => m.get(keyOf(x))).find(Boolean) ??
        (h.slug ? m.get(`id:${h.slug.toLowerCase().replace(/[^a-z0-9]/g, "")}`) : undefined)
      );
    },
    loaded: () => !!list(),
  };
}

// ---- work in progress ----------------------------------------------------------------------

/** `instance|provider:project` to the task that installs it, or "" while the plan is made. */
const [working, setWorking] = createStore<Record<string, string>>({});
const slot = (instance: string, i: { provider: string; projectId: string }) => `${instance}|${keyOf(i)}`;

/** Undefined when idle, otherwise progress from 0 to 1, or null when it cannot be told. */
export function progressOf(instance: string | undefined, i: { provider: string; projectId: string }): number | null | undefined {
  const id = working[slot(instance ?? "", i)];
  if (id === undefined) return undefined;
  return id ? (tasks().find((x) => x.id === id)?.progress ?? null) : null;
}

async function during<T>(instance: string, items: Item[], run: (started: (id: string) => void) => Promise<T>): Promise<T> {
  // On the card it was started from too, when it comes from another store.
  const slots = items.flatMap((i) => [i, ...(i.alsoOn ?? [])]).map((i) => slot(instance, i));
  const mark = (v: string) => setWorking(produce((w) => slots.forEach((s) => (w[s] = v))));
  mark("");
  try {
    return await run(mark);
  } finally {
    setWorking(produce((w) => slots.forEach((s) => delete w[s])));
  }
}

const wants = (items: Item[]): InstallItem[] => items.map((i) => ({ provider: i.provider, projectId: i.projectId, versionId: i.versionId ?? null, kind: i.kind }));

export async function planFor(instance: string, items: Item[]): Promise<InstallPlan> {
  const early = await preparedPlan(instance, items)?.catch(() => undefined);
  if (early) return early;
  return (await call("content.install", { instance, items: wants(items), dryRun: true })).plan!;
}

const shaderSupport = (instance: string) => call("content.shaderSupport", { instance });

/** Anything a person should see before it happens. Plain requirements are not: they are simply added. */
const needsLook = (p: InstallPlan) => p.problems.length > 0 || p.optional.length > 0 || !p.steps.length || p.steps.some((s) => s.replaces) || planTells(p);

async function carryOut(instance: string, items: Item[], force: boolean): Promise<Outcome> {
  const world = packWorld(instance);
  return during(instance, items, async (started) => {
    const { task } = await call("content.install", { instance, items: wants(items), force });
    started(task!.id);
    const out = (await waitTask(task as TaskInfo)).result as Outcome;
    const packs = world ? out.installed.filter((e) => e.kind === "datapack") : [];
    // Its files do nothing in Rust Edition until they are switched on.
    if (instanceById(instance)?.game === "horizon")
      for (const e of out.installed) if (e.kind === "shaderpack" || e.kind === "resourcepack") await call("horizon.toggle", { instance, file: e.path, enabled: true });
    for (const e of packs) await call("worlds.addDatapack", { instance, world: world!, source: e.path });
    return packs.length ? { ...out, world, packs: packs.map((e) => `file/${e.path.split("/").at(-1)}`) } : out;
  });
}

async function undo(instance: string, out: Outcome) {
  for (const id of out.packs ?? []) await call("worlds.removeDatapack", { instance, world: out.world!, id });
  await call("content.remove", { instance, paths: out.installed.map((e) => e.path) });
}

function announce(instance: string, out: Outcome) {
  const name = out.world ?? instanceById(instance)?.name ?? "";
  const asked = out.plan.steps.filter((s) => s.reason === "requested");
  const extra = out.plan.steps.length - asked.length;
  const first = asked[0]?.title ?? out.installed[0]?.name ?? "";
  const fresh = out.plan.steps.every((s) => !s.replaces);
  toast({
    tone: "ok",
    title: asked.length > 1 ? t("discover.addedMany", { count: asked.length, instance: name }) : t("discover.added", { name: first, instance: name }),
    body: extra > 0 ? t("discover.addedExtra", { names: out.plan.steps.filter((s) => s.reason !== "requested").map((s) => s.title).slice(0, 4).join(", ") }) : undefined,
    action:
      fresh && out.installed.length
        ? { label: t("common.undo"), run: () => undo(instance, out) }
        : undefined,
  });
}

/**
 * Add things to an instance. Goes straight ahead when there is nothing to decide, and shows the plan
 * when there is. Without an instance it asks for one first.
 */
export async function add(instance: string | undefined, items: Item[], opts: { review?: boolean; done?: () => void } = {}) {
  if (!instance) return void setAsk({ items, done: opts.done });
  try {
    if (items.length === 1 && items[0]!.kind === "world") return void ((await addMap(instance, items[0]!)) && opts.done?.());
    if (items.length === 1 && items[0]!.provider === RUST) return void ((await during(instance, items, (started) => rust.add({ id: instance }, items[0]!.projectId, started))) && opts.done?.());
    if (items.length === 1) {
      const one = await during(instance, items, () => fromStore(items[0]!, instance));
      if (!one) return;
      items = [one];
    }
    if (opts.review) return void setAsk({ instance, items, done: opts.done });
    const [plan, shaders] = await during(instance, items, () =>
      Promise.all([planFor(instance, items), items.some((i) => i.kind === "shaderpack") ? shaderSupport(instance) : undefined]),
    );
    if (needsLook(plan) || (shaders && !shaders.ready)) return void setAsk({ instance, items, plan, done: opts.done });
    announce(instance, await carryOut(instance, items, false));
    opts.done?.();
  } catch (e) {
    toastError(e);
  }
}

/** Download a map and unpack it as a world. False when people changed their mind. */
async function addMap(instance: string, item: Item): Promise<boolean> {
  const name = instanceById(instance)?.name ?? "";
  let [force, byHand] = [false, false];
  for (;;) {
    try {
      const worlds = await during(instance, [item], async (started) => {
        const task = await call("content.installWorld", { instance, provider: item.provider, projectId: item.projectId, versionId: item.versionId ?? null, force, byHand });
        started(task.id);
        return (await waitTask(task)).result as WorldInfo[];
      });
      toast({
        tone: "ok",
        title: t("discover.mapAdded", { name: item.title, instance: name }),
        body: worlds.length > 1 ? t("discover.mapWorlds", { count: worlds.length }) : undefined,
        action: { label: t("discover.mapSee"), run: () => navigate(`/instance/${encodeURIComponent(instance)}/worlds`) },
      });
      return true;
    } catch (e) {
      const { key, details } = e instanceof ApiError ? e : { key: undefined, details: undefined };
      const said = (details ?? {}) as { minecraft?: string; url?: string };
      if (key === "error.content.newerWorld" && !force) {
        const yes = await confirm({
          title: t("discover.mapNewer", { version: said.minecraft ?? "?" }),
          body: t("discover.mapNewerHint", { instance: name, version: instanceById(instance)?.mcVersion ?? "" }),
          confirm: t("discover.addAnyway"),
          tone: "danger",
          icon: "triangle-alert",
        });
        if (!yes) return false;
        force = true;
      } else if (key === "error.content.blocked" && !byHand && said.url) {
        const yes = await confirm({ title: t("discover.mapByHand", { name: item.title }), body: t("discover.mapByHandHint"), confirm: t("stores.inBrowser"), icon: "external-link" });
        if (!yes) return false;
        void openExternal(said.url);
        byHand = true;
      } else if (key === undefined && (e as { code?: string }).code === "cancelled") return false;
      else throw e;
    }
  }
}

export async function toggleIn(instance: string, item: Have) {
  const enabled = !item.entry.enabled;
  try {
    if (item.rust) await rust.toggle({ id: instance }, item.rust, enabled);
    else await call("content.toggle", { instance, paths: [item.entry.path], enabled });
  } catch (e) {
    toastError(e);
  }
}

export async function removeFrom(instance: string, item: Have) {
  const { entry } = item;
  try {
    if (item.rust) return await rust.remove({ id: instance }, item.rust);
    if (item.worlds) {
      const yes = await confirm({ title: t("discover.mapRemove", { count: item.worlds.length, name: entry.name }), body: t("discover.mapRemoveHint"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" });
      if (yes) for (const world of item.worlds) await call("worlds.delete", { instance, world });
      return;
    }
    const r = await call("content.remove", { instance, paths: [entry.path] });
    toast({
      tone: "ok",
      title: t("discover.removed", { name: entry.name }),
      body: r.neededBy.length ? t("discover.stillNeeded", { names: r.neededBy.map((x) => x.name).join(", ") }) : undefined,
    });
  } catch (e) {
    toastError(e);
  }
}

// ---- modpacks ------------------------------------------------------------------------------

/** The one place that knows how a modpack from a catalogue becomes an instance. */
const installPack = async (provider: string, project: string, version: string) => (await callRaw("packs.install", { provider, project, version })) as TaskInfo;

const bestPack = (list: Version[]) => list.find((v) => v.channel === "release") ?? list[0];

export async function createFromPack(pack: Item) {
  try {
    if (pack.provider === RUST) return await during("", [pack], (started) => rust.createPack(pack.projectId, pack.title, started));
    const chosen = await during("", [pack], () => fromStore(pack));
    if (!chosen) return;
    pack = chosen;
    const i = await during("", [pack], async (started) => {
      const version = pack.versionId ?? bestPack((await call("content.versions", { provider: pack.provider, projectId: pack.projectId })).versions)?.id;
      if (!version) throw new Error(t("discover.noVersions"));
      const task = await installPack(pack.provider, pack.projectId, version);
      started(task.id);
      return (await waitTask(task)).result as Instance;
    });
    const left = i?.id ? (await call("packs.status", { instance: i.id }).catch(() => undefined))?.needsManual : undefined;
    if (left?.length) askByHand(i.id, left);
    toast({ tone: "ok", title: t("discover.packReady", { name: i?.name ?? pack.title }), action: i?.id ? { label: t("common.open"), run: () => navigate(`/instance/${encodeURIComponent(i.id)}`) } : undefined });
  } catch (e) {
    toastError(e);
  }
}

// ---- choosing an instance ------------------------------------------------------------------

/** Best first: instances where every item runs, last played on top. */
function ranked(items: Pick<Item, "kind" | "gameVersions" | "loaders">[]) {
  return instances()
    .map((i) => ({ i, fit: items.map((h) => fits(h, i)).find((f) => f !== "yes") ?? ("yes" as Fit) }))
    .sort((a, b) => Number(b.fit === "yes") - Number(a.fit === "yes") || (b.i.lastPlayed ?? b.i.createdAt) - (a.i.lastPlayed ?? a.i.createdAt));
}

export const about = (i: Instance) => `${editionName(i)} ${i.mcVersion}`;

/** A sentence-sized button that says which instance things are for, and changes it. */
export function InstancePick(props: { value: string | undefined; onChange: (id: string | undefined) => void; items?: Item[]; any?: string; large?: boolean; /** Only the arrow, joined to a main button. */ split?: boolean }) {
  const [open, setOpen] = createSignal(false);
  const [el, setEl] = createSignal<HTMLButtonElement>();
  const [filter, setFilter] = createSignal("");
  const inst = () => instanceById(props.value);
  const shown = () => ranked(props.items ?? []).filter(({ i }) => `${i.name} ${about(i)}`.toLowerCase().includes(filter().trim().toLowerCase()));
  const pick = (id: string | undefined) => {
    setOpen(false);
    el()?.focus();
    if (id !== props.value) props.onChange(id);
  };
  let menu!: HTMLDivElement;
  const key = (e: KeyboardEvent) => {
    const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const list = [...menu.querySelectorAll<HTMLElement>(".menu-item")];
    list[(list.indexOf(document.activeElement as HTMLElement) + d + list.length) % list.length]?.focus();
  };
  return (
    <>
      <Show
        when={!props.split}
        fallback={<Button ref={setEl} size="l" tone="primary" icon="chevron-down" tip={t("discover.anotherInstance")} aria-haspopup="menu" aria-expanded={open()} onClick={() => (setFilter(""), void setOpen(!open()))} />}
      >
        <button
          ref={setEl}
          type="button"
          class="disc-pick"
          data-large={props.large ? "" : undefined}
          aria-haspopup="menu"
          aria-expanded={open()}
          onClick={() => (setFilter(""), setOpen(!open()))}
          onKeyDown={(e) => e.key === "ArrowDown" && !open() && (e.preventDefault(), setOpen(true))}
        >
          <Show when={inst()} fallback={<Icon name="boxes" />}>
            {(i) => <InstanceIcon instance={i()} size={props.large ? 30 : 24} />}
          </Show>
          <span class="truncate">{inst()?.name ?? props.any ?? t("discover.anyInstance")}</span>
          <Icon name="chevron-down" size={18} />
        </button>
      </Show>
      <Popover open={open()} onClose={() => setOpen(false)} anchor={el()} class="disc-pick-menu">
        <div ref={(d) => ((menu = d), setTimeout(() => (d.querySelector<HTMLElement>("input") ?? d.querySelector<HTMLElement>("[aria-checked=true]") ?? d.querySelector<HTMLElement>(".menu-item"))?.focus()))} role="menu" onKeyDown={key}>
          <Show when={instances().length > 8}>
            <div style={{ padding: "2px 2px 6px" }}>
              <SearchField type="text" size="s" value={filter()} onInput={setFilter} placeholder={t("discover.findInstance")} />
            </div>
          </Show>
          <Show when={props.any && !filter()}>
            <button type="button" class="menu-item" role="menuitemradio" aria-checked={!props.value} onClick={() => pick(undefined)}>
              <span class="disc-any">
                <Icon name="boxes" />
              </span>
              <span class="grow">
                <b>{props.any}</b>
                <span class="muted">{t("discover.anyHint")}</span>
              </span>
              <Show when={!props.value}>
                <Icon name="check" />
              </Show>
            </button>
            <div class="menu-sep" />
          </Show>
          <For each={shown()} fallback={<div class="menu-title">{t("common.noResults")}</div>}>
            {({ i, fit }) => (
              <button type="button" class="menu-item" role="menuitemradio" aria-checked={i.id === props.value} data-dim={fit !== "yes" ? "" : undefined} onClick={() => pick(i.id)}>
                <InstanceIcon instance={i} size={32} />
                <span class="grow">
                  <b class="truncate">{i.name}</b>
                  <span class="muted">{fit === "yes" ? about(i) : t(`discover.fit_${fit}`, { version: i.mcVersion, loader: loaderName(i.loader?.kind) })}</span>
                </span>
                <Show when={i.id === props.value}>
                  <Icon name="check" />
                </Show>
              </button>
            )}
          </For>
        </div>
      </Popover>
    </>
  );
}

// ---- the plan ------------------------------------------------------------------------------

interface Ask {
  instance?: string;
  items: Item[];
  plan?: InstallPlan;
  done?: () => void;
}
const [ask, setAsk] = createSignal<Ask>();

/** Rendered once by each page. */
export const InstallHost = () => (
  <>
    <Show when={ask()} keyed>
      {(a) => <PlanDialog ask={a} close={() => setAsk()} />}
    </Show>
    <StoreHost />
    <ByHandHost />
  </>
);

function PlanDialog(props: { ask: Ask; close: () => void }) {
  const [instance, setInstance] = createSignal(props.ask.instance);
  const [asked, setAsked] = createSignal<Item[]>(props.ask.items);
  const [extra, setExtra] = createSignal<Item[]>([]);
  const [plan, setPlan] = createSignal<InstallPlan | undefined>(props.ask.plan);
  // Suggestions stay listed after they are ticked, although the next plan no longer calls them optional.
  const [offers, setOffers] = createSignal<OptionalStep[]>(props.ask.plan?.optional ?? []);
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(false);
  const [shaders, setShaders] = createSignal<ShaderSupport>();
  let ticket = 0;

  const all = () => [...asked(), ...extra()];
  const load = async () => {
    const [id, items] = [instance(), all()];
    const mine = ++ticket;
    if (!id || !items.length) return void setPlan();
    setBusy(true);
    setError();
    try {
      const p = await planFor(id, items);
      if (mine !== ticket) return;
      setPlan(p);
      setOffers((old) => [...old, ...p.optional.filter((o) => !old.some((x) => keyOf(x) === keyOf(o)))]);
    } catch (e) {
      if (mine === ticket) setError(e);
    } finally {
      if (mine === ticket) setBusy(false);
    }
  };
  createEffect(on([instance, asked, extra], () => void load(), { defer: !!props.ask.plan }));
  createEffect(
    on(instance, (id) => {
      setShaders();
      if (id && props.ask.items.some((i) => i.kind === "shaderpack")) shaderSupport(id).then((s) => instance() === id && setShaders(s), toastError);
    }),
  );

  // The dialog focuses its main button, which cannot take the focus while the plan is being made.
  // Without the focus inside, Escape would not reach it.
  createEffect(
    on(instance, () =>
      setTimeout(() => {
        const box = document.querySelector<HTMLElement>(".dialog");
        if (box && !box.contains(document.activeElement)) box.focus({ preventScroll: true });
      }),
    ),
  );

  const pickInstance = (id: string) => {
    // One thing goes the same way as from a page that already knows the instance.
    if (props.ask.items.length > 1) return change(id);
    props.close();
    void add(id, props.ask.items, { done: props.ask.done });
  };
  const change = (id: string | undefined) => {
    setOffers([]);
    setExtra([]);
    setPlan();
    setInstance(id);
  };
  const toggle = (o: { provider: string; projectId: string; title: string; iconUrl?: string | null }, kind: ContentKind) =>
    setExtra((l) => (l.some((x) => keyOf(x) === keyOf(o)) ? l.filter((x) => keyOf(x) !== keyOf(o)) : [...l, { ...o, iconUrl: o.iconUrl ?? null, kind, gameVersions: [], loaders: [] }]));
  const has = (o: { provider: string; projectId: string }) => extra().some((x) => keyOf(x) === keyOf(o));
  const support = () => (shaders() && !shaders()!.ready ? shaders() : undefined);
  const loaderPicks = () => support()?.suggestions.filter((s) => !s.installed) ?? [];
  const serious = () => plan()?.problems.some((p) => p.serious);
  const name = () => instanceById(instance())?.name ?? "";
  const go = () => {
    const [id, items] = [instance()!, all()];
    const force = !!serious();
    props.close();
    void carryOut(id, items, force).then((out) => {
      announce(id, out);
      props.ask.done?.();
    }, toastError);
  };
  /** Take a file that this store does not give out from another one. */
  const swap = (p: PlanProblem) => {
    const to = p.instead!;
    const from = (i: Item) => (p.manual ? keyOf(i) === keyOf(p.manual) : i.title === p.subject);
    const other = (i: Item): Item => ({ ...i, ...to, alsoOn: [{ provider: i.provider, projectId: i.projectId }] });
    if (asked().some(from)) setAsked((l) => l.map((i) => (from(i) ? other(i) : i)));
    else if (extra().some(from)) setExtra((l) => l.map((i) => (from(i) ? other(i) : i)));
    else setExtra((l) => [...l, { ...to, title: p.subject, kind: asked()[0]!.kind, iconUrl: null, gameVersions: [], loaders: [] }]);
  };
  // Files that only a browser may fetch. Pumice sees them arrive and installs everything together.
  const [waiting, setWaiting] = createSignal(false);
  const byHand = async (p: PlanProblem) => {
    void openExternal(p.url!);
    if (waiting()) return;
    setWaiting(true);
    const [id, items] = [instance()!, all()];
    const files = plan()!.problems.flatMap((x) => (x.manual ? [x.manual] : []));
    try {
      const out = await runTask("content.awaitDownload", { instance: id, items: wants(items), files });
      props.close();
      announce(id, out as Outcome);
      props.ask.done?.();
    } catch (e) {
      setWaiting(false);
      if ((e as { code?: string }).code !== "cancelled") toastError(e);
    }
  };
  const title = () => (props.ask.items.length > 1 ? t("discover.planTitleMany", { count: props.ask.items.length }) : t("discover.planTitle", { name: props.ask.items[0]!.title }));

  return (
    <Dialog
      open
      width={620}
      title={title()}
      onClose={props.close}
      footer={
        instance() ? <>
          <span class="muted grow" style={{ "align-self": "center" }} aria-live="polite">
            <Show when={plan()?.steps.length}>{t("discover.planSize", { count: plan()!.steps.length, size: bytes(plan()!.downloadSize) })}</Show>
          </span>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone={serious() ? "danger" : "primary"} icon={serious() ? "triangle-alert" : "download"} busy={busy()} disabled={!plan()?.steps.length && !plan()?.enable.length} onClick={go}>
            {serious() ? t("discover.addAnyway") : t("discover.addTo", { name: name() })}
          </Button>
        </> : undefined
      }
    >
      <Show
        when={instance()}
        fallback={
          <div class="col">
            <p class="soft">{t("discover.whichInstance")}</p>
            <InstanceList items={asked()} onPick={pickInstance} close={props.close} />
          </div>
        }
      >
        <div class="col gap-l">
          <div class="row">
            <span class="soft">{t("discover.into")}</span>
            <InstancePick value={instance()} onChange={(id) => id && change(id)} items={asked()} />
          </div>
          <Show when={error()}>
            <ErrorNote error={error()} retry={load} />
          </Show>
          <Show when={support()}>
            {(s) => (
              <Callout
                tone="warn"
                icon="sun"
                title={t("discover.shaderNeeds")}
                actions={
                  <Show when={loaderPicks().length}>
                    <Button
                      size="s"
                      tone={loaderPicks().every(has) ? "soft" : "primary"}
                      icon={loaderPicks().every(has) ? "check" : "plus"}
                      onClick={() => {
                        const on = loaderPicks().every(has);
                        for (const p of loaderPicks()) if (has(p) === on) toggle({ ...p, title: p.name }, "mod");
                      }}
                    >
                      {t(loaderPicks().every(has) ? "discover.included" : "discover.includeNames", { names: loaderPicks().map((p) => p.name).join(" + ") })}
                    </Button>
                  </Show>
                }
              >
                {tx(s().message)}
              </Callout>
            )}
          </Show>
          <For each={plan()?.problems}>
            {(p) => (
              <Callout
                tone={p.serious && !p.manual ? "danger" : "warn"}
                title={tx(p.message)}
                actions={
                  <>
                    <Show when={p.instead}>
                      {(o) => (
                        <Button size="s" tone="primary" onClick={() => swap(p)}>
                          <StoreMark store={o().provider} size={16} />
                          {t("stores.insteadOf", { store: storeName(o().provider) ?? o().provider })}
                        </Button>
                      )}
                    </Show>
                    <Show when={p.url}>
                      <Button size="s" tone={p.manual && !p.instead ? "primary" : undefined} iconEnd="external-link" onClick={() => (p.manual ? void byHand(p) : openExternal(p.url!))}>
                        {t(p.manual ? "stores.inBrowser" : "discover.website")}
                      </Button>
                    </Show>
                  </>
                }
              />
            )}
          </For>
          <Show when={waiting()}>
            <p class="store-hand" role="status">
              <Spinner size={16} />
              {t("stores.waiting")}
            </p>
          </Show>
          <PlanNotes plan={plan()} />
          <Show when={plan()} fallback={<Show when={!error()}><div class="list"><For each={asked()}>{() => <div class="list-row"><Skeleton w="36px" h="36px" r="9px" /><Skeleton w="45%" /></div>}</For></div></Show>}>
            {(p) => (
              <>
                <Show when={!p().steps.length && !p().problems.length}>
                  <Callout tone="ok">{t("discover.nothingToDo", { name: name() })}</Callout>
                </Show>
                <Show when={p().steps.length}>
                  <div class="list" data-busy={busy() ? "" : undefined}>
                    <For each={p().steps}>
                      {(s) => (
                        <div class="list-row">
                          <RemoteIcon url={s.iconUrl} name={s.title} size={36} />
                          <div class="grow">
                            <b class="truncate" style={{ display: "block" }}>
                              {s.title}
                            </b>
                            <span class="muted truncate" style={{ display: "block" }}>
                              {s.reason === "dependency" ? t("discover.neededBy", { names: s.requiredBy.join(", ") }) : s.replaces ? t("discover.replaces", { version: s.version }) : s.version}
                            </span>
                          </div>
                          <Show when={s.channel !== "release"}>
                            <Badge tone="warn">{t(`discover.channel_${s.channel}`)}</Badge>
                          </Show>
                          <span class="muted num">{bytes(s.size)}</span>
                          <Show when={s.reason === "requested" && asked().length > 1 && asked().some((a) => keyOf(a) === keyOf(s))}>
                            <Button size="s" tone="ghost" icon="x" tip={t("discover.leaveOut")} onClick={() => setAsked((l) => l.filter((a) => keyOf(a) !== keyOf(s)))} />
                          </Show>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
                <Show when={p().satisfied.length}>
                  <p class="muted row gap-s">
                    <Icon name="circle-check" size={16} />
                    {t("discover.satisfied", { count: p().satisfied.length })}
                  </p>
                </Show>
              </>
            )}
          </Show>
          <Show when={offers().length}>
            <div>
              <h3 class="disc-sub">{t("discover.goesWell")}</h3>
              <div class="list">
                <For each={offers()}>
                  {(o) => (
                    <div class="list-row" data-hover>
                      <Checkbox checked={has(o)} label={o.title} onChange={() => toggle(o, "mod")} />
                      <RemoteIcon url={o.iconUrl} name={o.title} size={32} />
                      <button type="button" class="grow" onClick={() => toggle(o, "mod")}>
                        <b class="truncate" style={{ display: "block" }}>
                          {o.title}
                        </b>
                        <span class="muted truncate" style={{ display: "block" }}>
                          {t("discover.suggestedBy", { name: o.suggestedBy })}
                        </span>
                      </button>
                    </div>
                  )}
                </For>
              </div>
            </div>
          </Show>
        </div>
      </Show>
    </Dialog>
  );
}

function InstanceList(props: { items: Item[]; onPick: (id: string) => void; close: () => void }) {
  const list = createMemo(() => ranked(props.items));
  const first = () => props.items[0]!;
  return (
    <div class="list">
      <For each={list()}>
        {({ i, fit }) => (
          <button type="button" class="list-row disc-inst" data-hover data-dim={fit !== "yes" ? "" : undefined} onClick={() => props.onPick(i.id)}>
            <InstanceIcon instance={i} size={38} />
            <span class="grow">
              <b class="truncate" style={{ display: "block" }}>
                {i.name}
              </b>
              <span class="muted">{about(i)}</span>
            </span>
            <Show when={fit === "yes"} fallback={<span class="muted">{t(`discover.fit_${fit}`, { version: i.mcVersion, loader: loaderName(i.loader?.kind) })}</span>}>
              <Badge tone="ok" icon="check">
                {t("discover.fit_yes")}
              </Badge>
            </Show>
          </button>
        )}
      </For>
      <button
        type="button"
        class="list-row disc-inst"
        data-hover
        onClick={() => {
          props.close();
          const versions = first().gameVersions.filter((v) => /^\d+(\.\d+)+$/.test(v));
          const loader = first().kind === "mod" ? first().loaders.find((l) => ["fabric", "neoforge", "forge", "quilt"].includes(l)) : undefined;
          openCreate("new", { ...(versions.length ? { version: versions[versions.length - 1]! } : {}), ...(loader ? { loader } : {}) });
        }}
      >
        <span class="disc-any">
          <Icon name="plus" />
        </span>
        <b>{t("shell.newInstance")}</b>
      </button>
    </div>
  );
}

// ---- basket --------------------------------------------------------------------------------

const [basket, setBasket] = createSignal<Item[]>([]);
export { basket };
export const inBasket = (h: { provider: string; projectId: string }) => basket().some((b) => keyOf(b) === keyOf(h));
export const toggleBasket = (h: Item) => setBasket((l) => (inBasket(h) ? l.filter((b) => keyOf(b) !== keyOf(h)) : [...l, h]));
export const addToBasket = (items: Item[]) => setBasket((l) => [...l, ...items.filter((h) => !l.some((b) => keyOf(b) === keyOf(h)))]);
export const clearBasket = () => setBasket([]);
export const canBasket = (h: Pick<SearchHit, "kind" | "downloadable" | "provider">) => goesInside(h.kind) && h.kind !== "world" && h.provider !== RUST && h.downloadable;

/** Floats over the bottom of the page while something is chosen. */
export function BasketBar(props: { instance: string | undefined }) {
  const [open, setOpen] = createSignal(false);
  const [el, setEl] = createSignal<HTMLButtonElement>();
  return (
    <Show when={basket().length}>
      <Portal mount={document.querySelector(".main") ?? document.body}>
        <div class="disc-basket" data-part="basket" role="region" aria-label={t("discover.basket")}>
          <button ref={setEl} type="button" class="disc-stack" aria-expanded={open()} aria-label={t("discover.basketShow")} onClick={() => setOpen(!open())}>
            <For each={basket().slice(0, 5)}>{(b) => <RemoteIcon url={b.iconUrl} name={b.title} size={34} />}</For>
            <Show when={basket().length > 5}>
              <span class="tile-icon more">+{basket().length - 5}</span>
            </Show>
          </button>
          <b class="grow truncate">{t("discover.basketCount", { count: basket().length })}</b>
          <Button tone="ghost" onClick={clearBasket}>
            {t("common.clear")}
          </Button>
          <Button tone="primary" icon="package-check" onClick={() => void add(props.instance, basket(), { review: true, done: clearBasket })}>
            {t("discover.basketGo")}
          </Button>
        </div>
        <Popover open={open() && basket().length > 0} onClose={() => setOpen(false)} anchor={el()} side="top">
          <For each={basket()}>
            {(b) => (
              <div class="row" style={{ padding: "5px 6px 5px 8px", width: "300px" }}>
                <RemoteIcon url={b.iconUrl} name={b.title} size={28} />
                <span class="grow truncate">{b.title}</span>
                <Button size="s" tone="ghost" icon="x" tip={t("common.remove")} onClick={() => toggleBasket(b)} />
              </div>
            )}
          </For>
        </Popover>
      </Portal>
    </Show>
  );
}

export const Working = (props: { value: number | null | undefined }) => (
  <Show when={props.value} fallback={<Spinner size={16} />}>
    {(v) => <span class="num">{Math.round(v() * 100)}%</span>}
  </Show>
);
