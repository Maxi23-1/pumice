// "Find skins": what people share, next to the player that tries it on.
import { createEffect, createMemo, createSignal, For, Match, on, onCleanup, onMount, Show, Switch, untrack } from "solid-js";
import type { CatalogueSkin, SkinCategory, SkinSite, SkinSort } from "../../api/types";
import { t } from "../../lib/i18n";
import { query, setQuery } from "../../lib/router";
import { Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, SearchField, Select, Skeleton, Spinner, useWidth, VirtualList } from "../../ui/kit";
import { CATEGORIES, type Finder, finder, foundName, foundPath, SITES, siteOf } from "./catalogue";
import { SkinThumb } from "./Player";

const ROW = 224;

export function Find(props: { tried?: string; saved: (s: CatalogueSkin) => boolean; onTry: (s: CatalogueSkin) => void; onEdit: (s: CatalogueSkin) => void; menu: (s: CatalogueSkin) => MenuEntry[] }) {
  const [measure, width] = useWidth();
  const text = createMemo(() => (query().get("q") ?? "").trim());
  const category = createMemo(() => CATEGORIES.find((c) => c === query().get("c")));
  const sort = createMemo<SkinSort>(() => (query().get("sort") === "new" ? "new" : "popular"));
  const site = createMemo(() => (Object.keys(SITES) as SkinSite[]).find((s) => s === query().get("site")));

  const [typed, setTyped] = createSignal(text());
  let timer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(timer));
  const type = (v: string) => {
    setTyped(v);
    clearTimeout(timer);
    timer = setTimeout(() => setQuery({ q: v.trim() || null }), v ? 320 : 0);
  };

  const now = createMemo(() => finder({ query: text(), category: category(), sort: sort(), site: site() }));
  // The last skins stay until the next ones are here.
  const shown = createMemo<Finder>((old) => (old && !now().skins().length && now().busy() ? old : now()));
  const columns = () => Math.max(2, Math.floor((width() + 12) / 152));
  const card = () => (width() - 12 * (columns() - 1)) / columns();

  // What does not fit goes behind "More", so that the skins stay in sight.
  const room = () => (width() < 560 ? 5 : width() < 860 ? 7 : CATEGORIES.length);
  const chips = createMemo(() => {
    const first = CATEGORIES.slice(0, room());
    const c = category();
    return c && !first.includes(c) ? [...first.slice(0, -1), c] : first;
  });
  const pick = (c: SkinCategory) => setQuery({ c: category() === c ? null : c });

  return (
    <section class="wd-find" ref={measure}>
      <div class="wd-find-bar">
        <SearchField type="text" fieldClass="wd-find-text" value={typed()} onInput={type} placeholder={t("wardrobe.findPlaceholder")} aria-label={t("wardrobe.findPlaceholder")} />
        <Select
          label={t("wardrobe.sort")}
          value={sort()}
          onChange={(v) => setQuery({ sort: v === "new" ? "new" : null })}
          options={[
            { value: "popular", label: t("wardrobe.sort_popular") },
            { value: "new", label: t("wardrobe.sort_new") },
          ]}
        />
        <Select
          label={t("wardrobe.site")}
          value={site() ?? "all"}
          onChange={(v) => setQuery({ site: v === "all" ? null : v })}
          options={[{ value: "all", label: t("wardrobe.allSites") }, ...Object.entries(SITES).map(([value, label]) => ({ value, label }))]}
        />
      </div>
      <div class="row wrap gap-s wd-tags">
        <For each={chips()}>
          {(c) => (
            <button type="button" class="chip" aria-pressed={category() === c} onClick={() => pick(c)}>
              {t(`wardrobe.cat_${c}`)}
            </button>
          )}
        </For>
        <Show when={chips().length < CATEGORIES.length}>
          <MenuButton
            size="s"
            tone="ghost"
            iconEnd="chevron-down"
            align="start"
            items={() => CATEGORIES.filter((c) => !chips().includes(c)).map((c) => ({ label: t(`wardrobe.cat_${c}`), onSelect: () => pick(c) }))}
          >
            {t("common.more")}
          </MenuButton>
        </Show>
      </div>
      <Switch>
        <Match when={now().error() && !now().skins().length}>
          <ErrorNote error={now().error()} retry={now().more} />
        </Match>
        <Match when={!shown().skins().length && shown().done()}>
          <Empty icon="search" title={t("common.noResults")}>
            {t("wardrobe.nothingFound")}
          </Empty>
        </Match>
        <Match when={!shown().skins().length || !width()}>
          <div class="wd-grid" style={{ "--n": columns() }} aria-busy="true">
            <For each={Array.from({ length: columns() * 3 })}>{() => <Skeleton h={`${ROW}px`} r="var(--p-radius-l)" />}</For>
          </div>
        </Match>
        <Match when={true}>
          <div class="wd-found" data-stale={shown() !== now() ? "" : undefined}>
            <VirtualList items={shown().skins()} columns={columns()} rowHeight={ROW} gap={12} overscan={2}>
              {(s) => <Card skin={s} />}
            </VirtualList>
          </div>
          <End finder={shown()} />
        </Match>
      </Switch>
    </section>
  );

  function Card(p: { skin: CatalogueSkin }) {
    const s = p.skin;
    return (
      <div class="wd-skin" data-part="skin-card" data-on={props.tried === s.id ? "" : undefined} onContextMenu={(e) => openMenu(e, props.menu(s))}>
        <button type="button" class="open" aria-label={foundName(s)} aria-pressed={props.tried === s.id} onClick={() => props.onTry(s)} onDblClick={() => props.onEdit(s)} />
        <SkinThumb path={foundPath(s)} flat={`/skin-body/catalogue/${s.id}.png?s=128`} variant={s.variant} width={Math.floor(card())} height={166} />
        <div class="wd-name">
          <Show when={props.saved(s)}>
            <Icon name="circle-check" size={16} class="wd-worn" />
            <span class="sr-only">{t("wardrobe.saved")}</span>
          </Show>
          <b class="truncate">{foundName(s)}</b>
        </div>
        <span class="wd-by truncate">{s.site === "player" ? t("wardrobe.playerSkin") : (s.author ?? (s.name ? siteOf(s) : "\u00a0"))}</span>
        <span class="wd-more">
          <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => props.menu(s)} />
        </span>
      </div>
    );
  }
}

/** Asks for more before people reach the end. */
function End(props: { finder: Finder }) {
  let el!: HTMLDivElement;
  const [near, setNear] = createSignal(false);
  onMount(() => {
    const io = new IntersectionObserver(([e]) => setNear(e!.isIntersecting), { root: el.closest(".scroll"), rootMargin: "900px 0px" });
    io.observe(el);
    onCleanup(() => io.disconnect());
  });
  createEffect(
    on([near, () => props.finder.skins().length, () => props.finder.busy()], ([is, , busy]) => {
      if (is && !busy && !untrack(props.finder.error)) props.finder.more();
    }),
  );
  return (
    <div ref={el} class="wd-end" aria-live="polite">
      <Show when={!props.finder.error()} fallback={<ErrorNote error={props.finder.error()} retry={props.finder.more} />}>
        <Show when={props.finder.busy()}>
          <Spinner size={22} />
        </Show>
      </Show>
    </div>
  );
}
