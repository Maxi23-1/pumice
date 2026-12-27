// One sentence, three answers: these instances, share these things, this often. The right side
// always shows exactly what would change.
import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { bytes, t, tx } from "../../../lib/i18n";
import { useRaw } from "../../../lib/query";
import { navigate, query } from "../../../lib/router";
import { instances } from "../../../lib/state";
import { InstanceIcon } from "../../../ui/art";
import { Button, Callout, Checkbox, Dialog, ErrorNote, Icon, SearchField, Select, Setting, Skeleton, Switch, TextField, VirtualList } from "../../../ui/kit";
import { type CatalogItem, isMissing, raw, type SyncGroup, type SyncReport, task } from "../api";
import { ToolHead } from "../parts";
import { Changes } from "./Changes";
import { tell } from "./Groups";
import { type Entry, entries, fromItems, hasPart, type Picks, set, setPart, state, toItems, usual } from "./model";

type Often = "live" | "once" | "now";

export function Editor(props: { group?: SyncGroup; onSaved: () => Promise<void> }) {
  const g = props.group;
  const [everyone, setEveryone] = createSignal(g?.everyone ?? false);
  const [some, setMembers] = createSignal<string[]>(g?.members ?? [query().get("from")].filter((x) => !!x) as string[]);
  const members = () => (everyone() ? instances().map((i) => i.id) : some());
  const [source, setSource] = createSignal(g?.source ?? query().get("from") ?? "");
  const [picks, setPicks] = createSignal<Picks>(g ? fromItems(g.items) : usual());
  const [often, setOften] = createSignal<Often>(g?.mode ?? "live");
  const [deletes, setDeletes] = createSignal(g?.deletes ?? false);
  const [name, setName] = createSignal(g?.name ?? "");
  const [parts, setParts] = createSignal<Entry>();

  const from = () => (members().includes(source()) ? source() : members()[0]);
  const catalog = useRaw<{ items: CatalogItem[] }>("sync.catalog", () => from() && { instance: from() });
  const list = createMemo(() => entries(catalog()?.items ?? []));
  // A new group takes only what is on screen: nothing is shared that the player did not see.
  const items = createMemo(() => {
    const p = picks();
    if (g) return toItems(p);
    const ids = new Set(list().map((e) => e.id));
    return toItems({ ...p, categories: p.categories.filter((c) => ids.has(`options/${c}`)), whole: p.whole.filter((w) => ids.has(w)) });
  });
  const ready = () => members().length > 1 && items().length > 0;
  const preview = useRaw<SyncReport>("sync.preview", () => ready() && { from: from(), to: members().filter((m) => m !== from()), items: items() }, { debounce: 250 });
  const toggle = (id: string) => setMembers((l) => (l.includes(id) ? l.filter((x) => x !== id) : [...l, id]));
  const nameOf = (id: string | undefined) => instances().find((i) => i.id === id)?.name ?? "";
  const title = () => name().trim() || (everyone() ? t("onboarding.shareName") : t("tools.sync.defaultName", { name: nameOf(from()) }));
  // A choice of nothing must not keep showing the old answer.
  createEffect(on(ready, (r) => !r && preview.set(undefined as unknown as SyncReport), { defer: true }));

  const save = async () => {
    if (often() === "now") {
      tell(await task<SyncReport>("sync.copy", { from: from(), to: members().filter((m) => m !== from()), items: items() }));
      return navigate("/tools/sync");
    }
    const body = { name: title(), mode: often(), everyone: everyone(), members: members(), source: from(), items: items(), deletes: deletes() };
    if (g) await raw("sync.update", { group: g.id, ...body });
    else {
      const made = await raw<SyncGroup>("sync.create", body);
      // The first round makes them equal; the preview on the right said how.
      tell(await task<SyncReport>("sync.apply", { group: made.id }));
    }
    await props.onSaved();
    navigate("/tools/sync");
  };

  return (
    <>
      <ToolHead back="/tools/sync" title={g ? g.name : t("tools.sync.new")} hint={t("tools.sync.editHint")} />
      <Show when={catalog.error() && isMissing(catalog.error())}>
        <Callout tone="warn" title={t("tools.missing")}>
          {t("tools.missingHint")}
        </Callout>
      </Show>
      <div class="tg-editor">
        <div class="col gap-l">
          <section>
            <h2 class="tg-h">
              <i>1</i>
              {t("tools.sync.who")}
            </h2>
            <button type="button" class="tg-inst tg-all" aria-pressed={everyone()} onClick={() => setEveryone(!everyone())}>
              <Icon name="infinity" size={24} />
              <span class="grow">
                <b>{t("tools.sync.everyone")}</b>
                <span class="muted">{t("tools.sync.everyoneHint")}</span>
              </span>
              <Icon name={everyone() ? "circle-check" : "circle"} />
            </button>
            <div class="tg-pick" hidden={everyone()}>
              <For each={instances()}>
                {(i) => (
                  <button type="button" class="tg-inst" aria-pressed={members().includes(i.id)} onClick={() => toggle(i.id)}>
                    <InstanceIcon instance={i} size={36} />
                    <span class="grow">
                      <b class="truncate">{i.name}</b>
                      <span class="muted">{i.mcVersion}</span>
                    </span>
                    <Icon name={members().includes(i.id) ? "circle-check" : "circle"} />
                  </button>
                )}
              </For>
            </div>
            <Show when={members().length > 1}>
              <div class="row tg-from">
                <span>{t("tools.sync.startFrom")}</span>
                <Select value={from()} label={t("tools.sync.startFrom")} onChange={setSource} options={members().map((m) => ({ value: m, label: nameOf(m) }))} />
              </div>
            </Show>
          </section>

          <section>
            <h2 class="tg-h">
              <i>2</i>
              {t("tools.sync.what")}
            </h2>
            <Show when={from()} fallback={<p class="muted">{t("tools.sync.pickFirst")}</p>}>
              <Show when={catalog.error() && !isMissing(catalog.error())}>
                <ErrorNote error={catalog.error()} retry={catalog.refetch} />
              </Show>
              <Show when={!catalog() && !catalog.error()}>
                <Skeleton h="220px" r="14px" />
              </Show>
              <Show when={catalog() && !list().length}>
                <Callout tone="info">{t("tools.sync.nothingYet", { name: nameOf(from()) })}</Callout>
              </Show>
              <div class="tg-things">
                <For each={list()}>
                  {(e) => (
                    <div class="tg-thing" data-on={state(picks(), e) ? "" : undefined}>
                      <button type="button" class="tl-cover" role="checkbox" aria-checked={state(picks(), e)} aria-label={tx(e.item.title)} onClick={() => setPicks((p) => set(p, e, state(p, e) !== true))} />
                      <Icon name={e.icon} size={20} />
                      <span class="grow">
                        <b class="truncate">{tx(e.item.title)}</b>
                        <span class="muted">{e.item.bytes ? bytes(e.item.bytes) : t("tools.sync.count", { count: e.item.count })}</span>
                      </span>
                      <Show when={e.parts.length > 1}>
                        <Button tone="ghost" size="s" icon="list-filter" tip={t("tools.sync.choose")} onClick={() => void setParts(e)} />
                      </Show>
                      <Icon name={state(picks(), e) === "mixed" ? "minus" : state(picks(), e) ? "check" : "plus"} size={17} class="tg-mark" />
                    </div>
                  )}
                </For>
              </div>
            </Show>
          </section>

          <section>
            <h2 class="tg-h">
              <i>3</i>
              {t("tools.sync.when")}
            </h2>
            <div class="tg-when" role="radiogroup" aria-label={t("tools.sync.when")}>
              <For each={(g ? ["live", "once"] : ["live", "once", "now"]) as Often[]}>
                {(o) => (
                  <button type="button" role="radio" class="tg-inst" aria-checked={often() === o} onClick={() => setOften(o)}>
                    <span class="grow">
                      <b>{t(`tools.sync.often_${o}`)}</b>
                      <span class="muted">{t(`tools.sync.oftenHint_${o}`)}</span>
                    </span>
                    <Icon name={often() === o ? "circle-dot" : "circle"} />
                  </button>
                )}
              </For>
            </div>
            <Show when={often() !== "now"}>
              <Setting title={t("tools.sync.deletes")} hint={t("tools.sync.deletesHint")}>
                <Switch checked={deletes()} onChange={setDeletes} label={t("tools.sync.deletes")} />
              </Setting>
              <Setting title={t("shell.name")}>
                <TextField value={name()} onInput={setName} placeholder={title()} aria-label={t("shell.name")} />
              </Setting>
            </Show>
          </section>
        </div>

        <aside class="card tg-side" data-pad>
          <h2>{t("tools.sync.willChange")}</h2>
          <div class="tg-side-body" aria-busy={preview.loading()}>
            <Show when={ready()} fallback={<p class="muted">{members().length < 2 ? t("tools.sync.pickTwo") : t("tools.sync.pickThing")}</p>}>
              <Show when={preview.error() && !isMissing(preview.error())}>
                <ErrorNote error={preview.error()} retry={preview.refetch} />
              </Show>
              <Show when={preview()} fallback={<Show when={!preview.error()}><Skeleton h="120px" r="12px" /></Show>}>
                {(r) => <Changes report={r()} />}
              </Show>
            </Show>
          </div>
          <Button tone="primary" size="l" disabled={!ready() || !preview() || !!preview.error()} onClick={save}>
            {g ? t("common.save") : often() === "now" ? t("tools.sync.copyNow") : t("tools.sync.start")}
          </Button>
        </aside>
      </div>
      <Show when={parts()}>{(e) => <Parts entry={e()} picks={picks()} onChange={setPicks} onClose={() => setParts()} />}</Show>
    </>
  );
}

/** Single keys, packs or files of one thing. */
function Parts(props: { entry: Entry; picks: Picks; onChange: (p: Picks) => void; onClose: () => void }) {
  const [search, setSearch] = createSignal("");
  const label = (p: Entry["parts"][number]) => (typeof p.title === "string" ? p.title : tx(p.title));
  const shown = createMemo(() => {
    const q = search().trim().toLowerCase();
    return props.entry.parts.filter((p) => !q || `${label(p)} ${p.note ?? ""}`.toLowerCase().includes(q));
  });
  const all = () => state(props.picks, props.entry);
  return (
    <Dialog
      open
      width={520}
      title={tx(props.entry.item.title)}
      onClose={props.onClose}
      footer={
        <Button tone="primary" onClick={props.onClose}>
          {t("common.done")}
        </Button>
      }
    >
      <div class="col">
        <div class="row">
          <Checkbox checked={all()} label={t("common.all")} onChange={(v) => props.onChange(set(props.picks, props.entry, v))} />
          <span class="grow">{t("common.all")}</span>
          <SearchField value={search()} onInput={setSearch} placeholder={t("common.search")} aria-label={t("common.search")} />
        </div>
        <div class="tg-parts">
          <VirtualList items={shown()} rowHeight={44}>
            {(p) => (
              <label class="tg-part">
                <Checkbox checked={hasPart(props.picks, props.entry, p.id)} label={label(p)} onChange={(v) => props.onChange(setPart(props.picks, props.entry, p.id, v))} />
                <span class="grow truncate">{label(p)}</span>
                <span class="muted truncate">{p.note ?? (p.bytes ? bytes(p.bytes) : "")}</span>
              </label>
            )}
          </VirtualList>
        </div>
      </div>
    </Dialog>
  );
}
