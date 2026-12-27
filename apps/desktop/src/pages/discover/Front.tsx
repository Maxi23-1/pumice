// What people see before they type: ideas instead of an empty box.
import { createMemo, createSignal, For, Show } from "solid-js";
import type { Instance, SearchHit } from "../../api/types";
import { t } from "../../lib/i18n";
import { setQuery } from "../../lib/router";
import { Block, RemoteIcon } from "../../ui/art";
import { Button, Checkbox, Icon, Segmented, Skeleton } from "../../ui/kit";
import { Card, type CardContext } from "./cards";
import { add } from "./install";
import { type Filters, keyOf, type Kind, modLoaders, readFilters, rowHeight, toParams, writeFilters } from "./model";
import { search, type Session } from "./search";

interface Collection {
  id: string;
  block: string;
  filters: Partial<Filters>;
}

/** Plain filters with a good name. What is inside is decided by the catalogues, not by us. */
const COLLECTIONS: Record<Kind, Collection[]> = {
  mod: [
    { id: "fast", block: "bolt", filters: { include: ["optimization"], sort: "downloads" } },
    { id: "client", block: "shield", filters: { env: "client", sort: "downloads" } },
    { id: "places", block: "island", filters: { include: ["worldgen"], sort: "downloads" } },
    { id: "creatures", block: "bee", filters: { include: ["mobs"], sort: "downloads" } },
    { id: "building", block: "castle", filters: { include: ["decoration"], sort: "downloads" } },
    { id: "machines", block: "gear", filters: { include: ["technology"], sort: "downloads" } },
    { id: "magic", block: "potion", filters: { include: ["magic"], sort: "downloads" } },
    { id: "tiny", block: "slime", filters: { size: 524288, alone: true, sort: "downloads" } },
  ],
  modpack: [
    { id: "packLight", block: "rocket", filters: { include: ["lightweight"], sort: "downloads" } },
    { id: "packFast", block: "flame", filters: { include: ["optimization"], sort: "downloads" } },
    { id: "packAdventure", block: "map", filters: { include: ["adventure"], sort: "downloads" } },
    { id: "packQuests", block: "trophy", filters: { include: ["quests"], sort: "downloads" } },
    { id: "packFriends", block: "heart", filters: { include: ["multiplayer"], sort: "downloads" } },
    { id: "packEverything", block: "cake", filters: { include: ["kitchen-sink"], sort: "downloads" } },
  ],
  shaderpack: [
    { id: "shPotato", block: "pumpkin", filters: { include: ["potato"], sort: "downloads" } },
    { id: "shLow", block: "meadow", filters: { include: ["low"], sort: "downloads" } },
    { id: "shMedium", block: "tide", filters: { include: ["medium"], sort: "downloads" } },
    { id: "shHigh", block: "lantern", filters: { include: ["high"], sort: "downloads" } },
    { id: "shVanilla", block: "grass", filters: { include: ["vanilla-like"], sort: "downloads" } },
    { id: "shPhoto", block: "moon", filters: { include: ["screenshot"], sort: "downloads" } },
  ],
  resourcepack: [
    { id: "rpVanilla", block: "grass", filters: { include: ["vanilla-like"], sort: "downloads" } },
    { id: "rpLight", block: "stone", filters: { include: ["16x"], sort: "downloads" } },
    { id: "rpSharp", block: "gem", filters: { include: ["64x"], sort: "downloads" } },
    { id: "rpReal", block: "frost", filters: { include: ["realistic"], sort: "downloads" } },
    { id: "rpGui", block: "book", filters: { include: ["gui"], sort: "downloads" } },
    { id: "rpSound", block: "note", filters: { include: ["audio"], sort: "downloads" } },
  ],
  datapack: [
    { id: "places", block: "island", filters: { include: ["worldgen"], sort: "downloads" } },
    { id: "dpRules", block: "key", filters: { include: ["game-mechanics"], sort: "downloads" } },
    { id: "dpAdventure", block: "sword", filters: { include: ["adventure"], sort: "downloads" } },
    { id: "dpHandy", block: "pickaxe", filters: { include: ["utility"], sort: "downloads" } },
  ],
  plugin: [
    { id: "plManage", block: "shield", filters: { include: ["management"], sort: "downloads" } },
    { id: "plEconomy", block: "aurum", filters: { include: ["economy"], sort: "downloads" } },
    { id: "plGames", block: "crown", filters: { include: ["minigame"], sort: "downloads" } },
    { id: "plSocial", block: "heart", filters: { include: ["social"], sort: "downloads" } },
  ],
  world: [
    { id: "mapAdventure", block: "map", filters: { include: ["adventure"], sort: "downloads" } },
    { id: "mapParkour", block: "slime", filters: { include: ["parkour"], sort: "downloads" } },
    { id: "mapPuzzle", block: "key", filters: { include: ["puzzle"], sort: "downloads" } },
    { id: "mapSurvival", block: "island", filters: { include: ["survival"], sort: "downloads" } },
    { id: "mapGames", block: "trophy", filters: { include: ["game-map"], sort: "downloads" } },
    { id: "mapBuilt", block: "castle", filters: { include: ["creation"], sort: "downloads" } },
  ],
};
/** Ideas that say nothing about the mods of Rust Edition, which are few or do not name it. */
const NOT_RUST = new Set(["client", "tiny", "fast"]);
/** How many ideas there are at a time. More of them would start a second line. */
const IDEAS = 4;

/** The ideas of today. Tomorrow it goes on with the next one, so that all of them get their turn. */
function ideasOf(kind: Kind, i: Instance | undefined): Collection[] {
  const all = COLLECTIONS[kind].filter((c) => i?.game !== "horizon" || kind !== "mod" || !NOT_RUST.has(c.id));
  const from = all.length > IDEAS ? Math.floor(Date.now() / 86_400_000) % all.length : 0;
  return [...all.slice(from), ...all.slice(0, from)].slice(0, IDEAS);
}

const NONE = readFilters(new URLSearchParams());
export type Top = "downloads" | "updated" | "newest";
/** The lists people can leaf through without having searched for anything. */
const TOPS: Record<Top, Partial<Filters>> = {
  downloads: { sort: "downloads" },
  updated: { sort: "updated", min: 100000 },
  newest: { sort: "newest", min: 1000 },
};
export const topOf = (v: string | null): Top => (v === "updated" || v === "newest" ? v : "downloads");
export function topFilters(top: Top, kind: Kind, i: Instance | undefined): Filters {
  const f = { ...NONE, ...TOPS[top] };
  // The minimum keeps noise out of the big lists. The small ones have none to spare.
  const small = kind === "world" || (kind === "mod" && i?.game === "horizon");
  return small ? { ...f, min: 0 } : f;
}

export function Front(props: { kind: Kind; instance: Instance | undefined; match: boolean; providers: string[]; ctx: CardContext; top: Top; width: number }) {
  const small = () => props.width > 0 && props.width < 860;
  const ideas = createMemo(() => ideasOf(props.kind, props.instance));
  const makers = createMemo(() => (props.kind === "world" ? props.providers.filter((p) => MAKERS.includes(p)) : []));
  return (
    <>
      <Show when={props.kind === "mod" && props.instance && props.instance.game !== "horizon" && modLoaders(props.instance).length && props.width}>
        <Starter instance={props.instance!} session={search(toParams(props.kind, "", { ...NONE, include: ["optimization"], sort: "downloads" }, props.instance, props.match), props.providers)} ctx={props.ctx} />
      </Show>
      <Show when={ideas().length}>
        <section class="section">
          <header>
            <h2>{t("discover.ideas")}</h2>
          </header>
          <div class="disc-ideas" data-small={small() ? "" : undefined}>
            <For each={ideas()}>
              {(c) => (
                <button type="button" class="disc-idea" data-part="collection" onClick={() => setQuery(writeFilters(c.filters))}>
                  <Block name={c.block} size={small() ? 38 : 54} />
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
      <Show when={makers().length && props.width}>
        <Makers session={search(toParams("world", "", NONE, props.instance, props.match), makers())} ctx={props.ctx} columns={Math.max(1, Math.floor((props.width + 12) / 292))} onAll={() => setQuery({ p: makers().join(",") })} />
      </Show>
      <div class="disc-tops">
        <Segmented
          label={t("discover.ideas")}
          value={props.top}
          onChange={(v) => setQuery({ top: v === "downloads" ? null : v })}
          options={[
            { value: "downloads", label: t("discover.popular"), icon: "flame" },
            { value: "updated", label: t("discover.fresh"), icon: "refresh-cw" },
            { value: "newest", label: t("discover.brandNew"), icon: "sparkles" },
          ]}
        />
      </div>
    </>
  );
}

/** Sources without a count of downloads, or with small ones. Next to CurseForge nobody would ever see them. */
const MAKERS = ["hielkemaps", "github"];

/** Maps that their authors publish themselves: one line of them, before the long list. */
function Makers(props: { session: Session; ctx: CardContext; columns: number; onAll: () => void }) {
  // With a picture first: this line is for the eyes.
  const shown = () => [...props.session.hits()].sort((a, b) => Number(!!b.bannerUrl) - Number(!!a.bannerUrl)).slice(0, Math.max(2, props.columns));
  return (
    <Show when={shown().length || props.session.busy()}>
      <section class="section" data-part="makers">
        <header>
          <h2>{t("discover.makers")}</h2>
          <span class="muted truncate">{t("discover.makersHint")}</span>
          <span class="grow" />
          <Button size="s" tone="ghost" iconEnd="chevron-right" onClick={props.onAll}>
            {t("discover.seeAll")}
          </Button>
        </header>
        <div class="disc-grid" style={{ "grid-template-columns": `repeat(${props.columns}, minmax(0, 1fr))`, "--h": `${rowHeight("grid", true)}px` }}>
          <For each={shown()} fallback={<For each={Array.from({ length: props.columns })}>{() => <Skeleton h="100%" r="var(--p-radius-l)" />}</For>}>
            {(h) => <Card hit={h} ctx={props.ctx} view="grid" pictures />}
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

