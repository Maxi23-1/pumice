import { createEffect, createMemo, createSignal, For, Match, on, onCleanup, onMount, Show, Switch, untrack } from "solid-js";
import type { SearchHit } from "../../api/types";
import { copyText, openExternal } from "../../lib/files";
import { sayError, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { location_, navigate, query, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { useCommands } from "../../shell/CommandPalette";
import { editionName } from "../../shell/loaders";
import { Badge, Button, Callout, Dialog, Empty, ErrorNote, Icon, MenuButton, SearchField, Segmented, Select, Skeleton, Tabs, toast, useWidth, VirtualList } from "../../ui/kit";
import { act, Card, type CardContext, projectPath, sourceName } from "./cards";
import { exportText, favorites, favoritesError, importText, loadFavorites } from "./favorites";
import { ActiveFilters, change, FilterPanel, panelOpen, setPanelOpen } from "./Filters";
import { Front, hasFront, topFilters, topOf } from "./Front";
import { BasketBar, InstallHost, InstancePick, packWorld, useInstalled } from "./install";
import { asKind, countFilters, goesInside, isVisual, type Kind, KIND_ICON, KINDS, ownMods, readFilters, rowHeight, setView, SORTS, toParams, viewOf } from "./model";
import { Notes } from "./Notes";
import { type Report, search, type Session } from "./search";
import "./discover.css";

// Where people were in each search. The shell restores this too, but it reads the position after the
// next page has replaced this one, when a shorter page has already moved it.
const places = new Map<string, number>();

export default function Discover() {
  const kind = createMemo<Kind>(() => asKind(query().get("kind")));
  const inst = createMemo(() => instanceById(query().get("instance")));
  const match = () => !query().has("any");
  const saved = () => query().has("saved");
  const text = createMemo(() => (query().get("q") ?? "").trim());
  const filters = createMemo(() => readFilters(query()));
  const active = createMemo(() => countFilters(filters()));
  // Plugins run on servers, so that tab is only there for people who made one here.
  const hosted = useQuery("hosting.list", undefined, { on: ["hostingChanged"] });
  const kinds = () => KINDS.filter((k) => k !== "plugin" || kind() === "plugin" || (!inst() && !!hosted()?.length));

  const sources = useQuery("sources.list", () => ({}), { on: ["settingsChanged"] });
  const usable = createMemo(() => (sources() ?? []).filter((s) => s.kinds.includes(kind())));
  const ready = createMemo(() => usable().filter((s) => s.status === "ready" && s.enabled !== false).map((s) => s.id));
  const providers = createMemo(() => ready().filter((p) => !filters().providers.length || filters().providers.includes(p)), undefined, { equals: (a, b) => a.join() === b.join() });
  const categories = useQuery("content.categories", () => (ready().length ? { kind: kind() } : undefined));

  const target = () => (goesInside(kind()) ? inst()?.id : undefined);
  const installed = useInstalled(target);
  const [measure, width] = useWidth();
  const ctx: CardContext = {
    get instance() {
      return target();
    },
    installed: installed.find,
    get tight() {
      return width() > 0 && width() < 640;
    },
  };

  const front = () => !text() && !active() && filters().sort === "relevance" && hasFront(kind());
  const top = createMemo(() => topOf(query().get("top")));
  const session = createMemo<Session | undefined>(() => {
    if (saved() || !sources() || !providers().length) return undefined;
    // Before anybody searches there is a list too, as long as people care to scroll.
    const params = toParams(kind(), front() ? "" : text(), front() ? topFilters(top()) : filters(), inst(), match());
    return untrack(() => search(params, providers()));
  });
  // The last results stay until the next ones are here.
  const shown = createMemo<Session | undefined>((old) => {
    const s = session();
    if (!s || !old || s.hits().length || !s.busy()) return s;
    return old;
  });

  let page!: HTMLDivElement;
  let input!: HTMLInputElement;
  const scroller = () => page.closest<HTMLElement>(".scroll");
  const [at, setAt] = createSignal(-1);
  createEffect(on(session, () => setAt(-1)));

  onMount(() => {
    void loadFavorites();
    const s = scroller();
    if (!s) return;
    const onScroll = () => {
      places.set(location_(), s.scrollTop);
      const now = session();
      if (now && s.scrollTop > 60) now.touched = true;
    };
    const back = places.get(location_());
    s.addEventListener("scroll", onScroll, { passive: true });
    // The list needs a frame or two to know how wide, and so how long, it is.
    const restore = (tries: number) => {
      if (!back || !page.isConnected) return;
      s.scrollTop = back;
      if (tries && Math.abs(s.scrollTop - back) > 2) requestAnimationFrame(() => restore(tries - 1));
    };
    if (back) requestAnimationFrame(() => restore(12));
    if (!back) input?.focus({ preventScroll: true });
    onCleanup(() => s.removeEventListener("scroll", onScroll));
  });
  const slash = (e: KeyboardEvent) => {
    const el = e.target as HTMLElement;
    if (e.key !== "/" || e.ctrlKey || e.metaKey || el.closest("input, textarea, [contenteditable], .dialog, .palette")) return;
    e.preventDefault();
    input?.focus();
    input?.select();
  };
  addEventListener("keydown", slash);
  onCleanup(() => removeEventListener("keydown", slash));

  useCommands(() => [
    ...kinds().map((k) => ({ id: `disc:${k}`, title: t("discover.cmdFind", { kind: t(`discover.kind_${k}`).toLowerCase() }), group: t("shell.nav_discover"), icon: KIND_ICON[k], run: () => navigate(`/discover?kind=${k}${inst() ? `&instance=${encodeURIComponent(inst()!.id)}` : ""}`) })),
    { id: "disc:saved", title: t("discover.saved"), group: t("shell.nav_discover"), icon: "bookmark", run: () => setQuery({ saved: "1" }) },
  ]);

  // ---- typing ----
  const [typed, setTyped] = createSignal(query().get("q") ?? "");
  let timer: ReturnType<typeof setTimeout> | undefined;
  const type = (v: string) => {
    setTyped(v);
    clearTimeout(timer);
    timer = setTimeout(() => setQuery({ q: v.trim() ? v : null, saved: null }), v ? 220 : 0);
  };
  onCleanup(() => clearTimeout(timer));
  createEffect(on(() => query().get("q") ?? "", (q) => q.trim() !== typed().trim() && setTyped(q), { defer: true }));

  const view = () => viewOf(kind());
  const pictures = () => view() === "grid" && isVisual(kind());
  const columns = () => (view() === "grid" ? Math.max(1, Math.floor((width() + 12) / 292)) : 1);
  const hits = () => shown()?.hits() ?? [];
  const stale = () => !!session() && shown() !== session();
  const open = (h: SearchHit) => navigate(projectPath(h, ctx.instance));
  const key = (e: KeyboardEvent) => {
    const n = hits().length;
    const go = (i: number) => {
      e.preventDefault();
      setAt(i);
      if (session()) session()!.touched = true;
      if (i > n - columns() * 4) shown()?.more();
      requestAnimationFrame(() => (i < 0 ? scroller()?.scrollTo({ top: 0 }) : document.getElementById(`disc-hit-${i}`)?.scrollIntoView({ block: "nearest" })));
    };
    if (e.key === "ArrowDown" && n) go(at() < 0 ? 0 : Math.min(n - 1, at() + columns()));
    else if (e.key === "ArrowUp" && at() >= 0) go(at() - columns() < 0 ? -1 : at() - columns());
    else if (e.key === "ArrowRight" && at() >= 0 && columns() > 1) go(Math.min(n - 1, at() + 1));
    else if (e.key === "ArrowLeft" && at() >= 0 && columns() > 1) go(Math.max(0, at() - 1));
    else if (e.key === "Escape" && at() >= 0) go(-1);
    else if (e.key === "Enter") {
      const h = hits()[Math.max(0, at())];
      if (!h || stale() || typed().trim() !== text()) return;
      e.preventDefault();
      if (e.shiftKey) void act(h, ctx);
      else open(h);
    }
  };

  const savedCount = () => t("discover.savedCount", { count: favorites()?.length ?? 0 });
  return (
    <div class="page disc" ref={page} data-part="discover">
      <header class="disc-head">
        <h1>
          <Show when={!saved()} fallback={t("discover.saved")}>
            {t("discover.findingFor")}
          </Show>
        </h1>
        <Show when={!saved()}>
          <InstancePick large value={inst()?.id} any={t("discover.anyVersion")} onChange={(id) => setQuery({ instance: id ?? null, world: null, any: null, v: null, l: null })} />
          <Show when={kind() === "datapack" && packWorld(inst()?.id)}>
            {(world) => (
              <button type="button" class="chip" aria-pressed title={t("discover.intoWorldHint")} onClick={() => setQuery({ world: null })}>
                <Icon name="globe" />
                {t("discover.intoWorld", { world: world() })}
                <Icon name="x" />
              </button>
            )}
          </Show>
          <Show when={!ownMods(inst(), kind()) && inst()}>
            {(i) => (
              <button
                type="button"
                class="chip disc-match"
                aria-pressed={match()}
                title={t(match() ? "discover.matchOn" : "discover.matchOff")}
                onClick={() => setQuery({ any: match() ? "1" : null })}
              >
                <Icon name={match() ? "check" : "x"} />
                {t("discover.onlyFits", { version: `${editionName(i())} ${i().mcVersion}` })}
              </button>
            )}
          </Show>
        </Show>
        <span class="grow" />
        <Show when={saved()} fallback={<Button tone="ghost" class="disc-saved" icon="bookmark" aria-label={savedCount()} onClick={() => setQuery({ saved: "1" })}><span>{savedCount()}</span></Button>}>
          <Button tone="ghost" icon="arrow-left" onClick={() => setQuery({ saved: null })}>
            {t("discover.backToSearch")}
          </Button>
        </Show>
      </header>

      <Show when={!saved()} fallback={<Saved ctx={{ ...ctx, instance: inst()?.id }} />}>
        <Tabs
          label={t("discover.kinds")}
          value={kind()}
          onChange={(k) => setQuery({ kind: k === "mod" ? null : k, c: null, x: null, l: null, sl: null, env: null, needs: null, p: null, top: null })}
          tabs={kinds().map((k) => ({ value: k, label: t(`discover.kind_${k}`), icon: KIND_ICON[k] }))}
        />

        <Show when={!ownMods(inst(), kind())}>
        <div class="disc-bar">
          <SearchField
            // The browser draws a second clear button in fields of type "search".
            type="text"
            ref={(el: HTMLInputElement) => (input = el)}
            fieldClass="grow disc-search"
            value={typed()}
            onInput={type}
            onKeyDown={key}
            placeholder={t(`discover.search_${kind()}`)}
            aria-label={t(`discover.search_${kind()}`)}
            aria-controls="disc-results"
            aria-activedescendant={at() >= 0 ? `disc-hit-${at()}` : undefined}
          />
          <Show when={!sources() || ready().length}>
            <Button icon="sliders-horizontal" pressed={panelOpen()} aria-expanded={panelOpen()} onClick={() => void setPanelOpen(!panelOpen())}>
              {t("discover.filters")}
              <Show when={active()}>
                <span class="disc-count num">{active()}</span>
              </Show>
            </Button>
            <Select icon="arrow-down-up" label={t("discover.sort")} value={filters().sort} onChange={(sort) => change({ sort })} options={SORTS.map((s) => ({ value: s, label: t(`discover.sort_${s}`) }))} />
            <Segmented
              label={t("discover.view")}
              value={view()}
              onChange={(v) => void setView(kind(), v)}
              options={[
                { value: "list", label: "", icon: "list" },
                { value: "grid", label: "", icon: "layout-grid" },
              ]}
            />
          </Show>
        </div>

        <Show when={panelOpen() && ready().length}>
          <FilterPanel kind={kind()} filters={filters()} instance={inst()} match={match()} categories={categories} providers={ready()} />
        </Show>
        <ActiveFilters kind={kind()} filters={filters()} categories={categories()} />
        </Show>

        <div ref={measure} id="disc-results" class="disc-results">
          <Notes kind={kind()} instance={inst()?.id} />
          <Switch>
            {/* The note above leads to where its mods are. */}
            <Match when={ownMods(inst(), kind())}>{null}</Match>
            <Match when={sources.error()}>
              <ErrorNote error={sources.error()} retry={sources.refetch} />
            </Match>
            <Match when={!sources()}>
              <Waiting view={view()} columns={columns()} pictures={pictures()} />
            </Match>
            <Match when={!providers().length}>
              <Empty icon={KIND_ICON[kind()]} title={t("discover.noSource", { kind: t(`discover.kind_${kind()}`).toLowerCase() })}>
                {t("discover.noSourceHint")}
              </Empty>
              <Looked reports={[]} usable={usable()} text={text()} retry={() => {}} />
            </Match>
            <Match when={shown()}>
              {(s) => (
                <>
                  <Show when={front()}>
                    <Front kind={kind()} instance={goesInside(kind()) ? inst() : undefined} match={match()} providers={providers()} ctx={ctx} top={top()} width={width()} />
                  </Show>
                  <Looked reports={session()!.reports().filter((r) => !front() || r.error)} usable={usable()} text={text()} retry={() => session()!.retry()} />
                  <div data-stale={stale() ? "" : undefined} class="disc-hits">
                    <Show
                      when={hits().length}
                      fallback={
                        <Show when={s().done() || s().paused()} fallback={<Waiting view={view()} columns={columns()} pictures={pictures()} />}>
                          <Show when={!s().reports().every((r) => r.error)}>
                            <Empty
                              icon="search"
                              title={text() ? t("discover.nothingFor", { text: text() }) : t("common.noResults")}
                              actions={
                                <>
                                  <Show when={active()}>
                                    <Button onClick={() => navigate(`/discover?kind=${kind()}${inst() ? `&instance=${encodeURIComponent(inst()!.id)}` : ""}${text() ? `&q=${encodeURIComponent(text())}` : ""}`, { replace: true })}>{t("discover.clearFilters")}</Button>
                                  </Show>
                                  <Show when={inst() && match() && goesInside(kind())}>
                                    <Button onClick={() => setQuery({ any: "1" })}>{t("discover.tryAnyVersion")}</Button>
                                  </Show>
                                  <Show when={s().paused()}>
                                    <Button onClick={() => s().more(true)}>{t("discover.lookFurther")}</Button>
                                  </Show>
                                </>
                              }
                            >
                              {t("discover.nothingHint")}
                            </Empty>
                          </Show>
                        </Show>
                      }
                    >
                      <Show when={width()}>
                        <Show
                          when={view() === "grid"}
                          fallback={
                            <div class="list">
                              <VirtualList items={hits()} rowHeight={rowHeight("list", false)}>
                                {(h, i) => <Card hit={h} ctx={ctx} view="list" index={i} active={i() === at()} />}
                              </VirtualList>
                            </div>
                          }
                        >
                          <VirtualList items={hits()} rowHeight={rowHeight("grid", pictures())} columns={columns()} gap={12} overscan={2}>
                            {(h, i) => <Card hit={h} ctx={ctx} view="grid" pictures={pictures()} index={i} active={i() === at()} />}
                          </VirtualList>
                        </Show>
                      </Show>
                    </Show>
                  </div>
                  <End session={s()} />
                </>
              )}
            </Match>
          </Switch>
        </div>
      </Show>
      <BasketBar instance={inst()?.id} />
      <InstallHost />
    </div>
  );
}

function Waiting(props: { view: "list" | "grid"; columns: number; pictures: boolean }) {
  const h = () => `${rowHeight(props.view, props.pictures)}px`;
  return (
    <Show
      when={props.view === "grid"}
      fallback={
        <div class="list" aria-busy="true">
          <For each={Array.from({ length: 8 })}>
            {() => (
              <div class="disc-row" style={{ height: h() }}>
                <Skeleton w="48px" h="48px" r="12px" />
                <span class="grow col gap-s">
                  <Skeleton w="32%" h="14px" />
                  <Skeleton w="68%" h="12px" />
                </span>
              </div>
            )}
          </For>
        </div>
      }
    >
      <div class="disc-grid" aria-busy="true" style={{ "grid-template-columns": `repeat(${props.columns}, minmax(0, 1fr))`, "--h": h() }}>
        <For each={Array.from({ length: props.columns * 3 })}>{() => <Skeleton h="100%" r="var(--p-radius-l)" />}</For>
      </div>
    </Show>
  );
}

/** Loads the next page before people reach the end of this one. */
function End(props: { session: Session }) {
  let el!: HTMLDivElement;
  const [near, setNear] = createSignal(false);
  onMount(() => {
    const io = new IntersectionObserver(([e]) => setNear(e!.isIntersecting), { root: el.closest(".scroll"), rootMargin: "1000px 0px" });
    io.observe(el);
    onCleanup(() => io.disconnect());
  });
  createEffect(() => {
    props.session.hits().length;
    if (near() && !props.session.busy()) untrack(() => props.session.more());
  });
  return (
    <div ref={el} class="disc-end" aria-live="polite">
      <Switch>
        <Match when={props.session.busy() && props.session.hits().length}>
          <Icon name="loader-circle" spin />
        </Match>
        <Match when={props.session.paused() && props.session.hits().length}>
          <span class="muted">{t("discover.pausedHint")}</span>
          <Button size="s" onClick={() => props.session.more(true)}>
            {t("discover.lookFurther")}
          </Button>
        </Match>
        <Match when={props.session.done() && props.session.hits().length > 8}>
          <span class="muted">{t("discover.end")}</span>
        </Match>
      </Switch>
    </div>
  );
}

type Source = { id: string; name: string; status: string; searchUrl: string; reason?: { key: string; en: string } | null };

/** Which sites were asked, what each one said, and where else to look. */
function Looked(props: { reports: Report[]; usable: Source[]; text: string; retry: () => void }) {
  const needKey = () => props.usable.filter((s) => s.status === "needsKey");
  const links = () => props.usable.filter((s) => s.status === "linkOut");
  const failed = () => props.reports.filter((r) => r.error);
  const blind = () => props.reports.filter((r) => r.ignored?.length);
  return (
    <div class="disc-looked" data-part="sources">
      <For each={props.reports.filter((r) => !r.error)}>
        {(r) => (
          <span data-busy={r.busy && !r.total ? "" : undefined}>
            <b>{sourceName(r.provider)}</b> {r.total === undefined ? t("discover.asking") : t(r.filteredHere?.length ? "discover.foundAbout" : "discover.found", { count: r.total })}
          </span>
        )}
      </For>
      <For each={needKey()}>
        {(s) => (
          <span title={tx(s.reason as never)}>
            {t("discover.notConnected", { name: s.name })}{" "}
            <button type="button" class="disc-link" onClick={() => navigate("/settings/network")}>
              {t("discover.connect")}
            </button>
          </span>
        )}
      </For>
      <For each={links()}>
        {(s) => (
          <span title={tx(s.reason as never)}>
            <button type="button" class="disc-link" onClick={() => openExternal(s.searchUrl.replace("{query}", encodeURIComponent(props.text)))}>
              {t("discover.lookOn", { name: s.name })}
              <Icon name="external-link" size={13} />
            </button>{" "}
            {t("discover.linkOnlyShort")}
          </span>
        )}
      </For>
      <Show when={blind().length}>
        <For each={blind()}>
          {(r) => <span class="wide">{t("discover.cannotFilter", { site: sourceName(r.provider), what: r.ignored!.map((f) => t(`discover.filter_${f}`)).join(", ") })}</span>}
        </For>
      </Show>
      <For each={failed()}>
        {(r) => (
          <div class="wide">
            <Callout tone="warn" title={t("discover.siteFailed", { site: sourceName(r.provider) })} actions={<Button size="s" icon="rotate-cw" onClick={props.retry}>{t("common.retry")}</Button>}>
              {sayError(r.error!.message)}
            </Callout>
          </div>
        )}
      </For>
    </div>
  );
}

function Saved(props: { ctx: CardContext }) {
  const [paste, setPaste] = createSignal<string>();
  const [busy, setBusy] = createSignal(false);
  const [only, setOnly] = createSignal<Kind | "all">("all");
  const kinds = createMemo(() => KINDS.filter((k) => favorites()?.some((f) => f.favorite.kind === k)));
  const shown = createMemo(() => (favorites() ?? []).filter((f) => only() === "all" || f.favorite.kind === only()));
  const read = async () => {
    setBusy(true);
    try {
      const r = await importText(paste()!);
      setPaste();
      toast({ tone: r.added ? "ok" : "info", title: t("discover.importDone", { count: r.added }), body: r.failed ? t("discover.importFailed", { count: r.failed }) : undefined });
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <div class="row wrap" style={{ "margin-bottom": "16px" }}>
        <p class="muted grow">{t("discover.savedHint")}</p>
        <Show when={kinds().length > 1}>
          <Select size="s" label={t("discover.kinds")} value={only()} onChange={setOnly} options={[{ value: "all", label: t("discover.allKinds") }, ...kinds().map((k) => ({ value: k, label: t(`discover.kind_${k}`), icon: KIND_ICON[k] }))]} />
        </Show>
        <MenuButton
          size="s"
          icon="arrow-left-right"
          items={() => [
            { label: t("discover.exportList"), icon: "copy", disabled: !favorites()?.length, onSelect: async () => (await copyText(exportText()), toast({ tone: "ok", title: t("discover.exported") })) },
            { label: t("discover.importList"), icon: "clipboard-paste", onSelect: () => void setPaste("") },
          ]}
        >
          {t("discover.moveList")}
        </MenuButton>
      </div>
      <Show when={favoritesError()}>
        <ErrorNote error={favoritesError()} retry={() => loadFavorites(true)} />
      </Show>
      <Show when={favorites()} fallback={<Waiting view="list" columns={1} pictures={false} />}>
        <Show
          when={shown().length}
          fallback={
            <Empty icon="bookmark" title={t("discover.savedEmpty")}>
              {t("discover.savedEmptyHint")}
            </Empty>
          }
        >
          <div class="list">
            <For each={shown()}>
              {(f) => (
                <div style={{ height: `${rowHeight("list", false)}px` }} class="disc-slot">
                  <Show
                    when={f.hit}
                    fallback={
                      <div class="disc-row">
                        <span class="text">
                          <b>{f.favorite.title || t("common.unknown")}</b>
                          <span class="muted">{t("discover.savedOffline", { site: sourceName(f.favorite.provider) })}</span>
                        </span>
                        <Badge>{t(`discover.kind_${asKind(f.favorite.kind)}`)}</Badge>
                      </div>
                    }
                  >
                    {(h) => <Card hit={h()} ctx={{ ...props.ctx, instance: goesInside(h().kind) ? props.ctx.instance : undefined }} view="list" />}
                  </Show>
                </div>
              )}
            </For>
          </div>
        </Show>
      </Show>
      <Dialog
        open={paste() !== undefined}
        onClose={() => setPaste()}
        title={t("discover.importList")}
        footer={
          <Button tone="primary" busy={busy()} disabled={!paste()?.trim()} onClick={read}>
            {t("common.import")}
          </Button>
        }
      >
        <div class="col">
          <p class="soft">{t("discover.importHint")}</p>
          <textarea class="field" rows={8} autofocus value={paste() ?? ""} onInput={(e) => setPaste(e.currentTarget.value)} placeholder="https://modrinth.com/mod/sodium" />
        </div>
      </Dialog>
    </>
  );
}
