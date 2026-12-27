// The filter panel, and the chips that say what is active.
import { createMemo, createSignal, For, type JSX, Show } from "solid-js";
import type { Category, Instance } from "../../api/types";
import { bytes, compact, t } from "../../lib/i18n";
import { type Query, useRaw } from "../../lib/query";
import { query, setQuery } from "../../lib/router";
import { Button, Icon, prompt, Select, Skeleton, Switch, TextField, toast, tooltip } from "../../ui/kit";
import { sourceName } from "./cards";
import { categoryName, countFilters, type Filters, goesInside, isActivePreset, type Kind, loaderNames, presetQuery, presetsFor, removePreset, savePreset, SHADER_WEIGHT, writeFilters } from "./model";

const MB = 1024 * 1024;
const COUNTS = [1e3, 1e4, 1e5, 1e6, 1e7];
const DAYS = [7, 30, 90, 180, 365, 730];
const SIZES = [0.1, 0.5, 1, 5, 20, 100].map((n) => Math.round(n * MB));
const LICENSES = ["MIT", "Apache-2.0", "GPL-3.0-only", "GPL-3.0-or-later", "LGPL-3.0-only", "LGPL-3.0-or-later", "AGPL-3.0-only", "MPL-2.0", "BSD-3-Clause", "CC0-1.0", "CC-BY-NC-SA-4.0", "LicenseRef-All-Rights-Reserved"];
const MOD_LOADERS = ["fabric", "neoforge", "forge", "quilt"];
const PLUGIN_LOADERS = ["paper", "spigot", "bukkit", "purpur", "folia", "velocity", "bungeecord"];
const licenseName = (l: string) => (l === "LicenseRef-All-Rights-Reserved" ? t("discover.allRights") : l);
const days = (n: number) => t(`discover.days_${n}`);

export const change = (patch: Partial<Filters>) => setQuery(writeFilters(patch));

export const without = <T,>(l: T[], x: T) => l.filter((y) => y !== x);

function Group(props: { title: string; wide?: boolean; children: JSX.Element }) {
  return (
    <div class="disc-group" data-wide={props.wide ? "" : undefined}>
      <h4>{props.title}</h4>
      {props.children}
    </div>
  );
}

export function FilterPanel(props: { kind: Kind; filters: Filters; instance: Instance | undefined; match: boolean; categories: Query<Category[]>; providers: string[] }) {
  const f = () => props.filters;
  const follows = () => !!props.instance && goesInside(props.kind) && props.match;
  const versions = useRaw<{ id: string; kind: string }[]>("versions.list", () => (follows() ? undefined : {}));
  const groups = createMemo(() => {
    const map = new Map<string, { id: string; name: string }[]>();
    const seen = new Set<string>();
    for (const c of props.categories() ?? []) {
      const name = categoryName(c.id, c.name);
      if (seen.has(name)) continue;
      seen.add(name);
      map.set(c.group, [...(map.get(c.group) ?? []), { id: c.id, name }]);
    }
    const order = (g: string) => ["categories", "performance impact", "features", "resolutions"].indexOf(g);
    const size = (id: string) => Number.parseInt(id, 10);
    return [...map]
      .sort((a, b) => order(a[0]) - order(b[0]))
      .map(([group, items]) => ({
        group,
        items: items.sort((a, b) =>
          group === "resolutions" ? size(a.id) - size(b.id) : group === "performance impact" ? SHADER_WEIGHT.indexOf(a.id as never) - SHADER_WEIGHT.indexOf(b.id as never) : a.name.localeCompare(b.name),
        ),
      }));
  });
  // Yes, no, either way.
  const cycle = (id: string, e: MouseEvent) => {
    const [inc, exc] = [f().include.includes(id), f().exclude.includes(id)];
    const no = e.type === "contextmenu" || e.shiftKey ? !exc : inc;
    const yes = e.type !== "contextmenu" && !e.shiftKey && !inc && !exc;
    change({ include: yes ? [...f().include, id] : without(f().include, id), exclude: no ? [...without(f().exclude, id), id] : without(f().exclude, id) });
  };
  const flip = (key: "loaders" | "shaderLoaders" | "providers", id: string) => change({ [key]: f()[key].includes(id) ? without(f()[key], id) : [...f()[key], id] });
  const Chips = (p: { of: "loaders" | "shaderLoaders" | "providers"; ids: string[]; name: (id: string) => string }) => (
    <div class="row wrap gap-s">
      <For each={p.ids}>
        {(id) => (
          <button type="button" class="chip" aria-pressed={f()[p.of].includes(id)} onClick={() => flip(p.of, id)}>
            {p.name(id)}
          </button>
        )}
      </For>
    </div>
  );
  const Flag = (p: { of: "open" | "alone" | "hide"; label: string }) => (
    <label class="disc-flag">
      <span>{p.label}</span>
      <Switch checked={f()[p.of]} label={p.label} onChange={(v) => change({ [p.of]: v })} />
    </label>
  );
  const loaders = () => (props.kind === "plugin" ? PLUGIN_LOADERS : MOD_LOADERS);

  return (
    <section class="disc-panel card" data-part="filters" aria-label={t("discover.filters")}>
      <div class="disc-groups">
        <Show when={props.categories() || props.categories.loading()}>
          <For each={groups()} fallback={<Show when={props.categories.loading()}><Group title={t("discover.group_categories")} wide><Skeleton h="30px" /></Group></Show>}>
            {(g) => (
              <Group title={t(`discover.group_${g.group.replace(/\W+/g, "_")}`)} wide>
                <div class="row wrap gap-s">
                  <For each={g.items}>
                    {(c) => (
                      <button
                        type="button"
                        class="chip"
                        aria-pressed={f().include.includes(c.id)}
                        data-negative={f().exclude.includes(c.id) ? "true" : undefined}
                        ref={(el) => tooltip(el, () => t(f().include.includes(c.id) ? "discover.clickExclude" : f().exclude.includes(c.id) ? "discover.clickClear" : "discover.clickInclude"))}
                        onClick={(e) => cycle(c.id, e)}
                        onContextMenu={(e) => (e.preventDefault(), cycle(c.id, e))}
                      >
                        {c.name}
                      </button>
                    )}
                  </For>
                </div>
              </Group>
            )}
          </For>
        </Show>

        <Show when={!follows()}>
          <Group title={t("discover.version")}>
            <Select
              size="s"
              searchable
              label={t("discover.version")}
              value={f().versions.length === 1 ? f().versions[0] : undefined}
              placeholder={f().versions.length ? f().versions.join(", ") : t("discover.everyVersion")}
              options={[{ value: "", label: t("discover.everyVersion") }, ...(versions() ?? []).filter((v) => v.kind === "release").map((v) => ({ value: v.id, label: v.id }))]}
              onChange={(v) => change({ versions: v ? [...without(f().versions, v), v] : [] })}
              style={{ width: "100%" }}
            />
          </Group>
          <Show when={props.kind === "mod" || props.kind === "modpack" || props.kind === "plugin"}>
            <Group title={t(props.kind === "plugin" ? "discover.serverSoftware" : "discover.loader")}>
              <Chips of="loaders" ids={loaders()} name={(id) => loaderNames([id])[0]!} />
            </Group>
          </Show>
        </Show>
        <Show when={props.kind === "shaderpack" && !follows()}>
          <Group title={t("discover.shaderLoader")}>
            <Chips of="shaderLoaders" ids={["iris", "optifine", "canvas", "vanilla"]} name={(id) => loaderNames([id])[0]!} />
          </Group>
        </Show>
        <Show when={props.kind === "mod" || props.kind === "modpack" || props.kind === "datapack"}>
          <Group title={t("discover.env")}>
            <Select
              size="s"
              label={t("discover.env")}
              value={f().env}
              onChange={(env) => change({ env })}
              options={(["", "client", "server", "both"] as const).map((v) => ({ value: v, label: t(`discover.env_${v || "any"}`) }))}
              style={{ width: "100%" }}
            />
          </Group>
        </Show>
        <Group title={t("discover.popularity")}>
          <div class="disc-pair">
            <Select size="s" label={t("discover.atLeast")} value={f().min} onChange={(min) => change({ min })} options={[{ value: 0, label: t("discover.noMin") }, ...COUNTS.map((n) => ({ value: n, label: t("discover.min", { n: compact(n) }) }))]} />
            <Select size="s" label={t("discover.atMost")} value={f().max} onChange={(max) => change({ max })} options={[{ value: 0, label: t("discover.noMax") }, ...COUNTS.map((n) => ({ value: n, label: t("discover.max", { n: compact(n) }) }))]} />
          </div>
        </Group>
        <Group title={t("discover.updated")}>
          <Select size="s" label={t("discover.updated")} value={f().updated} onChange={(updated) => change({ updated })} options={[{ value: 0, label: t("discover.anyTime") }, ...DAYS.map((n) => ({ value: n, label: days(n) }))]} style={{ width: "100%" }} />
        </Group>
        <Group title={t("discover.created")}>
          <Select size="s" label={t("discover.created")} value={f().created} onChange={(created) => change({ created, ...(created && f().sort === "relevance" ? { sort: "newest" as const } : {}) })} options={[{ value: 0, label: t("discover.anyTime") }, ...DAYS.map((n) => ({ value: n, label: days(n) }))]} style={{ width: "100%" }} />
        </Group>
        <Group title={t("discover.size")}>
          <Select size="s" label={t("discover.size")} value={f().size} onChange={(size) => change({ size })} options={[{ value: 0, label: t("discover.anySize") }, ...SIZES.map((n) => ({ value: n, label: t("discover.upTo", { size: bytes(n) }) }))]} style={{ width: "100%" }} />
        </Group>
        <Group title={t("discover.licence")}>
          <Select
            size="s"
            label={t("discover.licence")}
            value={f().licenses.length === 1 ? f().licenses[0] : undefined}
            placeholder={f().licenses.length ? f().licenses.map(licenseName).join(", ") : t("discover.anyLicence")}
            options={[{ value: "", label: t("discover.anyLicence") }, ...LICENSES.map((l) => ({ value: l, label: licenseName(l) }))]}
            onChange={(l) => change({ licenses: l ? [...without(f().licenses, l), l] : [] })}
            style={{ width: "100%" }}
          />
        </Group>
        <Group title={t("discover.author")}>
          <TextField size="s" icon="user" clearable value={f().author} placeholder={t("discover.authorHint")} aria-label={t("discover.author")} onInput={(v) => !v && change({ author: "" })} onCommit={(author) => change({ author: author.trim() })} />
        </Group>
        <Show when={props.kind === "mod" || props.kind === "modpack"}>
          <Group title={t("discover.needs")}>
            <TextField size="s" icon="link-2" clearable value={f().needs} placeholder="fabric-api" aria-label={t("discover.needs")} onInput={(v) => !v && change({ needs: "" })} onCommit={(v) => change({ needs: v.trim().toLowerCase().replace(/\s+/g, "-") })} />
          </Group>
        </Show>
        <Show when={props.providers.length > 1}>
          <Group title={t("discover.sources")}>
            <Chips of="providers" ids={props.providers} name={sourceName} />
          </Group>
        </Show>
        <Group title={t("discover.details")}>
          <Flag of="open" label={t("discover.openOnly")} />
          <Flag of="alone" label={t("discover.aloneOnly")} />
          <Show when={props.instance && goesInside(props.kind)}>
            <Flag of="hide" label={t("discover.hideInstalled")} />
          </Show>
        </Group>
      </div>
      <Presets kind={props.kind} filters={f()} />
    </section>
  );
}

function Presets(props: { kind: Kind; filters: Filters }) {
  const some = () => countFilters(props.filters) > 0 || props.filters.sort !== "relevance";
  const save = async () => {
    const name = await prompt({ title: t("discover.presetSave"), label: t("discover.presetName"), placeholder: t("discover.presetExample"), confirm: t("common.save") });
    if (!name) return;
    await savePreset(name, props.kind, query());
    toast({ tone: "ok", title: t("discover.presetSaved", { name }) });
  };
  return (
    <footer class="disc-presets">
      <Icon name="sliders-horizontal" size={16} class="muted" />
      <Show when={presetsFor(props.kind).length} fallback={<span class="muted grow">{t("discover.presetHint")}</span>}>
        <div class="row wrap gap-s grow">
          <For each={presetsFor(props.kind)}>
            {(p) => (
              <span class="disc-preset">
                <button type="button" class="chip" aria-pressed={isActivePreset(p, query())} onClick={() => setQuery(presetQuery(p))}>
                  {p.name}
                </button>
                <button type="button" aria-label={t("discover.presetRemove", { name: p.name })} onClick={() => void removePreset(p.id)}>
                  <Icon name="x" size={13} />
                </button>
              </span>
            )}
          </For>
        </div>
      </Show>
      <Button size="s" icon="save" disabled={!some()} onClick={save}>
        {t("discover.presetSave")}
      </Button>
    </footer>
  );
}

interface Active {
  text: string;
  no?: boolean;
  off: () => void;
}

export function ActiveFilters(props: { kind: Kind; filters: Filters; categories: Category[] | undefined }) {
  const name = (id: string) => categoryName(id, props.categories?.find((c) => c.id === id)?.name);
  const list = createMemo<Active[]>(() => {
    const f = props.filters;
    const out: Active[] = [];
    const add = (text: string, patch: Partial<Filters>, no = false) => out.push({ text, no, off: () => change(patch) });
    for (const c of f.include) add(name(c), { include: without(f.include, c) });
    for (const c of f.exclude) add(name(c), { exclude: without(f.exclude, c) }, true);
    for (const v of f.versions) add(v, { versions: without(f.versions, v) });
    for (const l of f.loaders) add(loaderNames([l])[0] ?? l, { loaders: without(f.loaders, l) });
    for (const l of f.shaderLoaders) add(loaderNames([l])[0] ?? l, { shaderLoaders: without(f.shaderLoaders, l) });
    if (f.env) add(t(`discover.env_${f.env}`), { env: "" });
    if (f.min) add(t("discover.min", { n: compact(f.min) }), { min: 0 });
    if (f.max) add(t("discover.max", { n: compact(f.max) }), { max: 0 });
    if (f.updated) add(t("discover.chipUpdated", { when: days(f.updated).toLowerCase() }), { updated: 0 });
    if (f.created) add(t("discover.chipCreated", { when: days(f.created).toLowerCase() }), { created: 0 });
    if (f.size) add(t("discover.upTo", { size: bytes(f.size) }), { size: 0 });
    for (const l of f.licenses) add(licenseName(l), { licenses: without(f.licenses, l) });
    if (f.open) add(t("discover.openOnly"), { open: false });
    if (f.alone) add(t("discover.aloneOnly"), { alone: false });
    if (f.hide) add(t("discover.hideInstalled"), { hide: false });
    if (f.author) add(t("discover.by", { name: f.author }), { author: "" });
    if (f.needs) add(t("discover.chipNeeds", { name: f.needs }), { needs: "" });
    for (const p of f.providers) add(sourceName(p), { providers: without(f.providers, p) });
    return out;
  });
  return (
    <Show when={list().length}>
      <div class="disc-active">
        <For each={list()}>
          {(a) => (
            <button type="button" class="chip" aria-pressed={!a.no} data-negative={a.no ? "true" : undefined} aria-label={t("discover.chipRemove", { name: a.text })} onClick={a.off}>
              <span>{a.text}</span>
              <Icon name="x" />
            </button>
          )}
        </For>
        <Button size="s" tone="ghost" onClick={() => setQuery({ ...writeAll(), sort: query().get("sort") })}>
          {t("discover.clearFilters")}
        </Button>
      </div>
    </Show>
  );
}
const writeAll = () => writeFilters({ include: [], exclude: [], versions: [], loaders: [], shaderLoaders: [], licenses: [], providers: [], env: "", min: 0, max: 0, updated: 0, created: 0, size: 0, open: false, alone: false, hide: false, author: "", needs: "" });

const [panelOpen, setPanelOpen] = createSignal(false);
export { panelOpen, setPanelOpen };
