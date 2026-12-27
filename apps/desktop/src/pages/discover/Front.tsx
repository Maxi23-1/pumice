// What people see before they type: ideas instead of an empty box.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { Instance, SearchHit } from "../../api/types";
import { t } from "../../lib/i18n";
import { setQuery } from "../../lib/router";
import { Block, RemoteIcon } from "../../ui/art";
import { Button, Checkbox, Icon, Skeleton, useWidth } from "../../ui/kit";
import { Card, type CardContext } from "./cards";
import { add } from "./install";
import { asKind, type Filters, goesInside, isVisual, keyOf, type Kind, modLoaders, readFilters, toParams, writeFilters } from "./model";
import { search, type Session } from "./search";

interface Collection {
  id: string;
  block: string;
  filters: Partial<Filters>;
}

/** Plain filters with a good name. What is inside is decided by the catalogues, not by us. */
const COLLECTIONS: Record<Kind, Collection[]> = {
  mod: [
    { id: "fast", block: "ember", filters: { include: ["optimization"], sort: "downloads" } },
    { id: "client", block: "frost", filters: { env: "client", sort: "downloads" } },
    { id: "places", block: "meadow", filters: { include: ["worldgen"], sort: "downloads" } },
    { id: "creatures", block: "petal", filters: { include: ["mobs"], sort: "downloads" } },
    { id: "building", block: "timber", filters: { include: ["decoration"], sort: "downloads" } },
    { id: "machines", block: "aurum", filters: { include: ["technology"], sort: "downloads" } },
    { id: "magic", block: "geode", filters: { include: ["magic"], sort: "downloads" } },
    { id: "tiny", block: "stone", filters: { size: 524288, alone: true, sort: "downloads" } },
  ],
  modpack: [
    { id: "packLight", block: "frost", filters: { include: ["lightweight"], sort: "downloads" } },
    { id: "packFast", block: "ember", filters: { include: ["optimization"], sort: "downloads" } },
    { id: "packAdventure", block: "meadow", filters: { include: ["adventure"], sort: "downloads" } },
    { id: "packQuests", block: "aurum", filters: { include: ["quests"], sort: "downloads" } },
    { id: "packFriends", block: "petal", filters: { include: ["multiplayer"], sort: "downloads" } },
    { id: "packEverything", block: "gem", filters: { include: ["kitchen-sink"], sort: "downloads" } },
  ],
  shaderpack: [
    { id: "shPotato", block: "stone", filters: { include: ["potato"], sort: "downloads" } },
    { id: "shLow", block: "meadow", filters: { include: ["low"], sort: "downloads" } },
    { id: "shMedium", block: "tide", filters: { include: ["medium"], sort: "downloads" } },
    { id: "shHigh", block: "ember", filters: { include: ["high"], sort: "downloads" } },
    { id: "shVanilla", block: "timber", filters: { include: ["vanilla-like"], sort: "downloads" } },
    { id: "shPhoto", block: "void", filters: { include: ["screenshot"], sort: "downloads" } },
  ],
  resourcepack: [
    { id: "rpVanilla", block: "meadow", filters: { include: ["vanilla-like"], sort: "downloads" } },
    { id: "rpLight", block: "stone", filters: { include: ["16x"], sort: "downloads" } },
    { id: "rpSharp", block: "gem", filters: { include: ["64x"], sort: "downloads" } },
    { id: "rpReal", block: "tide", filters: { include: ["realistic"], sort: "downloads" } },
    { id: "rpGui", block: "geode", filters: { include: ["gui"], sort: "downloads" } },
    { id: "rpSound", block: "petal", filters: { include: ["audio"], sort: "downloads" } },
  ],
  datapack: [
    { id: "places", block: "meadow", filters: { include: ["worldgen"], sort: "downloads" } },
    { id: "dpRules", block: "aurum", filters: { include: ["game-mechanics"], sort: "downloads" } },
    { id: "dpAdventure", block: "dune", filters: { include: ["adventure"], sort: "downloads" } },
    { id: "dpHandy", block: "timber", filters: { include: ["utility"], sort: "downloads" } },
  ],
  plugin: [
    { id: "plManage", block: "stone", filters: { include: ["management"], sort: "downloads" } },
    { id: "plEconomy", block: "aurum", filters: { include: ["economy"], sort: "downloads" } },
    { id: "plGames", block: "petal", filters: { include: ["minigame"], sort: "downloads" } },
    { id: "plSocial", block: "tide", filters: { include: ["social"], sort: "downloads" } },
  ],
  world: [],
};

const NONE = readFilters(new URLSearchParams());

export function Front(props: { kind: Kind; instance: Instance | undefined; match: boolean; providers: string[]; ctx: CardContext }) {
  const run = (f: Partial<Filters>) => search(toParams(props.kind, "", { ...NONE, ...f }, props.instance, props.match), props.providers);
  const [measure, width] = useWidth();
  const small = () => width() > 0 && width() < 700;
  const pictures = () => isVisual(props.kind);
  const columns = () => Math.max(1, Math.min(4, Math.floor((width() + 12) / (pictures() ? 282 : 300))));
  return (
    <div ref={measure}>
      <Show when={props.kind === "mod" && props.instance && modLoaders(props.instance).length && width()}>
        <Starter instance={props.instance!} session={run({ include: ["optimization"], sort: "downloads" })} ctx={props.ctx} />
      </Show>
      <Show when={COLLECTIONS[props.kind].length}>
        <section class="section">
          <header>
            <h2>{t("discover.ideas")}</h2>
          </header>
          <div class="disc-ideas" data-small={small() ? "" : undefined}>
            <For each={COLLECTIONS[props.kind]}>
              {(c) => (
                <button type="button" class="disc-idea" data-part="collection" onClick={() => setQuery(writeFilters(c.filters))}>
                  <Block name={c.block} seed={c.id} size={52} />
                  <span class="grow">
                    <b>{t(`discover.idea_${c.id}`)}</b>
                    <span class="muted">{t(`discover.idea_${c.id}_hint`)}</span>
                  </span>
                </button>
              )}
            </For>
          </div>
        </section>
      </Show>
      <Show when={width()}>
        <Row title={t("discover.popular")} session={run({ sort: "downloads" })} all={{ sort: "downloads" }} columns={columns()} rows={2} pictures={pictures()} ctx={props.ctx} kind={props.kind} />
        <Row title={t("discover.fresh")} hint={t("discover.freshHint")} session={run({ sort: "updated", min: 100000 })} all={{ sort: "updated", min: 100000 }} columns={columns()} rows={1} pictures={pictures()} ctx={props.ctx} kind={props.kind} />
        <Row title={t("discover.brandNew")} hint={t("discover.brandNewHint")} session={run({ sort: "newest", min: 1000 })} all={{ sort: "newest", min: 1000 }} columns={columns()} rows={1} pictures={pictures()} ctx={props.ctx} kind={props.kind} />
      </Show>
    </div>
  );
}

function Row(props: { title: string; hint?: string; session: Session; all: Partial<Filters>; columns: number; rows: number; pictures: boolean; ctx: CardContext; kind: Kind }) {
  const n = () => props.columns * props.rows;
  const hits = createMemo(() => props.session.hits().slice(0, n()));
  const waiting = () => !hits().length && props.session.busy();
  return (
    <Show when={hits().length || waiting()}>
      <section class="section">
        <header>
          <h2>{props.title}</h2>
          <Show when={props.hint}>
            <span class="muted truncate">{props.hint}</span>
          </Show>
          <span class="grow" />
          <Button size="s" tone="ghost" iconEnd="chevron-right" onClick={() => setQuery(writeFilters(props.all))}>
            {t("discover.seeAll")}
          </Button>
        </header>
        <div class="disc-grid" data-pictures={props.pictures ? "" : undefined} style={{ "grid-template-columns": `repeat(${props.columns}, minmax(0, 1fr))` }}>
          <For each={hits()} fallback={<For each={Array.from({ length: n() })}>{() => <Skeleton h="100%" r="var(--p-radius-l)" />}</For>}>
            {(h) => <Card hit={h} ctx={props.ctx} view="grid" pictures={props.pictures} />}
          </For>
        </div>
      </section>
    </Show>
  );
}

/** Mods that do the same job. Offering two of them would only cause a conflict. */
const FAMILY = [
  ["sodium", "embeddium", "rubidium", "optifine", "canvas-renderer", "vulkanmod"],
  ["lithium", "canary", "radium", "radium-reforged"],
  ["starlight", "phosphor", "scalablelux"],
];

/** The most used performance mods for this very instance, ready to go in together. */
function Starter(props: { instance: Instance; session: Session; ctx: CardContext }) {
  const picks = createMemo(() => {
    const out: SearchHit[] = [];
    const used = new Set<number>();
    for (const h of props.session.hits()) {
      if (h.performance !== "improves" || !h.downloadable) continue;
      const family = FAMILY.findIndex((l) => l.includes(h.slug));
      if (family >= 0 && used.has(family)) continue;
      if (family >= 0) used.add(family);
      out.push(h);
      if (out.length === 6) break;
    }
    return out;
  });
  const missing = createMemo(() => picks().filter((h) => !props.ctx.installed(h)));
  const [skip, setSkip] = createSignal<string[]>([]);
  const chosen = () => missing().filter((h) => !skip().includes(keyOf(h)));
  const flip = (h: SearchHit) => setSkip((l) => (l.includes(keyOf(h)) ? l.filter((k) => k !== keyOf(h)) : [...l, keyOf(h)]));
  return (
    <Show when={missing().length > 1 || (props.session.busy() && !picks().length)}>
      <section class="disc-starter card" data-part="starter">
        <div class="intro">
          <Icon name="zap" size={22} />
          <h2>{t("discover.starter", { name: props.instance.name })}</h2>
          <p class="muted">{t("discover.starterHint", { version: props.instance.mcVersion })}</p>
          <Button tone="primary" icon="plus" disabled={!chosen().length} onClick={() => add(props.instance.id, chosen(), { review: true })}>
            {t("discover.starterAdd", { count: chosen().length })}
          </Button>
        </div>
        <div class="picks">
          <For each={picks()} fallback={<For each={Array.from({ length: 6 })}>{() => <Skeleton h="58px" r="var(--p-radius-m)" />}</For>}>
            {(h) => {
              const have = () => !!props.ctx.installed(h);
              return (
                <label class="pick" data-on={have() || !skip().includes(keyOf(h)) ? "" : undefined}>
                  <RemoteIcon url={h.iconUrl} name={h.title} size={38} />
                  <span class="grow">
                    <b class="truncate">{h.title}</b>
                    <span class="muted truncate">{h.description}</span>
                  </span>
                  <Show when={!have()} fallback={<Icon name="check" class="done" />}>
                    <Checkbox checked={!skip().includes(keyOf(h))} label={h.title} onChange={() => flip(h)} />
                  </Show>
                </label>
              );
            }}
          </For>
        </div>
      </section>
    </Show>
  );
}

export const hasFront = (k: Kind) => asKind(k) === k && (goesInside(k) || k === "modpack" || k === "plugin");
