// One project, several stores: which of them has the best file, and where people want theirs from.
import { createMemo, createResource, createSignal, For, onMount, Show } from "solid-js";
import { call, onEvent } from "../../api/client";
import type { InstallPlan, SearchHit, StoreList, StoreOption } from "../../api/types";
import { openExternal } from "../../lib/files";
import { ago, bytes, compact, date, t } from "../../lib/i18n";
import { appSettings, instanceById, setSettings } from "../../lib/state";
import { Badge, Button, Checkbox, Dialog, tooltip } from "../../ui/kit";
import type { Item } from "./install";
import { goesInside, keyOf, RUST } from "./model";
import { StoreMark, storeName } from "./store-mark";
import "./stores.css";

interface ContentSettings {
  disabledSources: string[];
  store: string;
}
/** What `settings.modules.content` holds. */
export const contentSettings = (): ContentSettings => ({ disabledSources: [], store: "", ...((appSettings()?.modules as Record<string, Partial<ContentSettings>> | undefined)?.content ?? {}) });
export const setContentSettings = (patch: Partial<ContentSettings>) => setSettings({ modules: { content: patch } });

// ---- answers worth keeping for a moment ------------------------------------------------------

const FRESH = 60_000;
function kept<T>() {
  const map = new Map<string, { at: number; value: Promise<T> }>();
  return {
    clear: () => map.clear(),
    peek: (key: string) => {
      const x = map.get(key);
      return x && Date.now() - x.at < FRESH ? x.value : undefined;
    },
    get(key: string, make: () => Promise<T>) {
      const old = this.peek(key);
      if (old) return old;
      const value = make();
      map.set(key, { at: Date.now(), value });
      value.catch(() => map.get(key)?.value === value && map.delete(key));
      return value;
    },
  };
}
const lists = kept<StoreList>();
const plans = kept<InstallPlan>();
onEvent((e) => {
  if (e.type === "contentChanged" || e.type === "settingsChanged") {
    lists.clear();
    plans.clear();
  }
});

/** A map is on one site, and what is made for Rust Edition is only in its own catalogue. */
const single = (i: Item) => i.kind === "world" || i.provider === RUST;

export function storesOf(item: Item, instance?: string): Promise<StoreList> {
  const { provider, projectId, kind } = item;
  const alsoOn = (item.alsoOn ?? []).map((x) => ({ provider: x.provider, projectId: x.projectId }));
  return lists.get(`${instance ?? ""}|${keyOf(item)}`, () => call("content.stores", { provider, projectId, kind, instance: instance ?? null, alsoOn, look: !alsoOn.length }));
}

const planKey = (instance: string, i: Item) => `${instance}|${keyOf(i)}|${i.versionId ?? ""}`;
const prepare = (instance: string, i: Item) =>
  plans.get(planKey(instance, i), () => call("content.prepare", { instance, items: [{ provider: i.provider, projectId: i.projectId, versionId: i.versionId ?? null, kind: i.kind }] }));

/** The plan that was made while the pointer was on its way, if there is one. */
export const preparedPlan = (instance: string, items: Item[]) => (items.length === 1 ? plans.peek(planKey(instance, items[0]!)) : undefined);

/** Somebody is about to press "Add": have the answers ready. Failures are told when they press it. */
export function prefetch(instance: string | undefined, item: Item) {
  const quiet = () => {};
  if (single(item)) return;
  if (item.versionId ? !instance : item.kind !== "modpack" && !(instance && goesInside(item.kind))) return;
  if (!item.versionId && contentSettings().store !== item.provider) void storesOf(item, instance).catch(quiet);
  if (instance && item.kind !== "modpack") void prepare(instance, item).catch(quiet);
}

/** `ref` for a button that adds: a pointer that rests on it for a moment means it. */
export function ahead(el: HTMLElement, what: () => [string | undefined, Item]) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const go = () => {
    clearTimeout(timer);
    timer = setTimeout(() => prefetch(...what()), 70);
  };
  el.addEventListener("pointerenter", go);
  el.addEventListener("focus", go);
  el.addEventListener("pointerleave", () => clearTimeout(timer));
}

// ---- the decision ----------------------------------------------------------------------------

interface Choice {
  item: Item;
  instance?: string;
  list: StoreList;
  done: (o: StoreOption | undefined) => void;
}
const [choice, setChoice] = createSignal<Choice>();
/** Projects whose store was picked by hand on their page. Nobody wants to be asked twice. */
const decided = new Set<string>();

/**
 * The item from the store it should come from. Asks only when more than one store has a file that suits
 * and nothing was decided before. Undefined when people changed their mind.
 */
export async function fromStore(item: Item, instance?: string): Promise<Item | undefined> {
  if (single(item) || item.versionId || contentSettings().store === item.provider || decided.has(keyOf(item))) return item;
  // When the comparison fails, installing from where they are still works.
  const list = await storesOf(item, instance).catch(() => undefined);
  if (!list) return item;
  let to = list.options.find((o) => o.recommended && o.downloadable);
  if (list.ask) {
    if (to && instance) void prepare(instance, moved(item, to)).catch(() => {});
    to = await new Promise<StoreOption | undefined>((done) => setChoice({ item, instance, list, done }));
    if (!to) return undefined;
  }
  return to ? moved(item, to) : item;
}

function moved(item: Item, o: StoreOption): Item {
  // A pack is installed by version, the rest finds its own.
  const versionId = item.kind === "modpack" ? o.version?.id : undefined;
  if (o.provider === item.provider) return { ...item, versionId };
  const alsoOn = [{ provider: item.provider, projectId: item.projectId }, ...(item.alsoOn ?? []).filter((x) => x.provider !== o.provider)];
  return { ...item, provider: o.provider, projectId: o.projectId, alsoOn, versionId };
}

/** Rendered with the install dialogs. */
export const StoreHost = () => (
  <Show when={choice()} keyed>
    {(c) => {
      const end = (o?: StoreOption) => {
        setChoice();
        c.done(o);
      };
      return <Chooser choice={c} end={end} />;
    }}
  </Show>
);

function Chooser(props: { choice: Choice; end: (o?: StoreOption) => void }) {
  const list = () => props.choice.list.options;
  const usable = () => list().filter((o) => o.downloadable);
  const [at, setAt] = createSignal(usable()[0]!.provider);
  const [always, setAlways] = createSignal(false);
  const option = () => list().find((o) => o.provider === at())!;
  let box!: HTMLDivElement;
  const step = (e: KeyboardEvent) => {
    const d = ["ArrowDown", "ArrowRight"].includes(e.key) ? 1 : ["ArrowUp", "ArrowLeft"].includes(e.key) ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const all = usable();
    const next = all[(all.indexOf(option()) + d + all.length) % all.length]!;
    setAt(next.provider);
    box.querySelector<HTMLElement>(`[data-store="${next.provider}"]`)?.focus();
  };
  const go = () => {
    // Saved in the background: the download does not wait for it.
    if (always()) void setContentSettings({ store: at() });
    props.end(option());
  };
  const target = () => instanceById(props.choice.instance);
  return (
    <Dialog
      open
      width={560}
      title={t("stores.title")}
      onClose={() => props.end()}
      footer={
        <>
          <label class="store-always">
            <Checkbox checked={always()} onChange={setAlways} label={t("stores.always", { store: option().name })} />
            <span>{t("stores.always", { store: option().name })}</span>
          </label>
          <Button onClick={() => props.end()}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="download" onClick={go}>
            {t("stores.from", { store: option().name })}
          </Button>
        </>
      }
    >
      <p class="soft store-intro">{target() ? t("stores.introFor", { name: props.choice.item.title, instance: target()!.name }) : t("stores.intro", { name: props.choice.item.title })}</p>
      <div ref={box} class="store-list" role="radiogroup" aria-label={t("stores.title")} onKeyDown={step} data-part="store-chooser">
        <For each={list()}>
          {(o) => (
            <div class="store-row" data-off={o.downloadable ? undefined : ""} data-on={o.provider === at() ? "" : undefined}>
              <button type="button" class="store-hit" role="radio" data-store={o.provider} disabled={!o.downloadable} aria-checked={o.provider === at()} tabindex={o.provider === at() ? 0 : -1} aria-label={o.name} onClick={() => setAt(o.provider)} onDblClick={go} />
              <StoreMark store={o.provider} size={26} />
              <div class="grow">
                <div class="store-name">
                  <b>{o.name}</b>
                  <Show when={o.recommended}>
                    <Badge tone="accent">{t("stores.recommended")}</Badge>
                  </Show>
                  <Show when={o.sameFile}>
                    <Badge tip={t("stores.sameHint")}>{t("stores.same")}</Badge>
                  </Show>
                  <Show when={o.version && o.version.channel !== "release"}>
                    <Badge tone="warn">{t(`discover.channel_${o.version!.channel}`)}</Badge>
                  </Show>
                </div>
                <Facts option={o} />
              </div>
              <Show when={!o.downloadable && o.url}>
                <Button size="s" tone="ghost" iconEnd="external-link" class="store-site" onClick={() => openExternal(o.version?.url ?? o.url!)}>
                  {t("discover.website")}
                </Button>
              </Show>
            </div>
          )}
        </For>
      </div>
    </Dialog>
  );
}

function Facts(props: { option: StoreOption }) {
  const o = () => props.option;
  const size = () => o().version?.files.find((f) => f.primary)?.size ?? o().version?.files[0]?.size ?? 0;
  return (
    <Show when={o().version} fallback={<span class="muted">{t(o().error ? "stores.silent" : "stores.nothing")}</span>}>
      {(v) => (
        <div class="store-facts">
          <span class="truncate">{v().number}</span>
          <span ref={(el) => tooltip(el, () => date(v().publishedAt))}>{ago(v().publishedAt)}</span>
          <Show when={size()}>
            <span>{bytes(size())}</span>
          </Show>
          <span ref={(el) => tooltip(el, () => t("discover.downloads", { count: o().downloads }))}>{t("stores.downloads", { count: compact(o().downloads) })}</span>
        </div>
      )}
    </Show>
  );
}

// ---- on the page of a project ------------------------------------------------------------------

/** The stores that have the project, to look at it in another one. Nothing when there is only one. */
export function StoreSwitch(props: { hit: SearchHit; instance?: string; onPick: (to: { provider: string; projectId: string }) => void }) {
  const [list] = createResource(
    () => ({ hit: props.hit, instance: props.instance }),
    (p) => (single(p.hit) ? undefined : storesOf(p.hit, p.instance).catch(() => undefined)),
  );
  onMount(() => prefetch(props.instance, props.hit));
  // Always in the same order, or the buttons would change places with every visit.
  const options = createMemo(() => [...(list.latest?.options ?? [])].sort((a, b) => a.name.localeCompare(b.name)));
  return (
    <Show when={options().length > 1}>
      <div class="store-switch" role="radiogroup" aria-label={t("stores.where")} data-part="store-switch">
        <span class="muted">{t("stores.where")}</span>
        <For each={options()}>
          {(o) => (
            <button
              type="button"
              role="radio"
              aria-checked={o.provider === props.hit.provider}
              onClick={() => {
                decided.add(keyOf(o));
                if (o.provider !== props.hit.provider) props.onPick(o);
              }}
              ref={(el) => tooltip(el, () => (o.version ? `${o.version.number} · ${ago(o.version.publishedAt)}` : t(o.error ? "stores.silent" : "stores.nothing")))}
            >
              <StoreMark store={o.provider} size={16} />
              {storeName(o.provider) ?? o.name}
            </button>
          )}
        </For>
      </div>
    </Show>
  );
}
