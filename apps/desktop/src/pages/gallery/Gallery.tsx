import { createEffect, createMemo, createSignal, For, Match, on, onCleanup, onMount, Show, Switch } from "solid-js";
import { assetUrl } from "../../api/client";
import type { Screenshot, ScreenshotQuery, ScreenshotSort } from "../../api/types";
import { language, month, num, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { query, setQuery } from "../../lib/router";
import { instanceById } from "../../lib/state";
import { useCommands } from "../../shell/CommandPalette";
import { InstanceIcon } from "../../ui/art";
import { Button, Empty, ErrorNote, Icon, type IconName, type MenuEntry, openMenu, SearchField, Select, Skeleton, toastError, useWidth } from "../../ui/kit";
import { Compare } from "./Compare";
import { arrange, between, type Cell, neighbour, type Row, type Section } from "./layout";
import { ShotViewer } from "./ShotViewer";
import { changeTags, copyShot, exportShots, keyOf, placeOf, removeShots, setBanner, setFavourite, showFolder, useShots } from "./shots";
import { TagsDialog } from "./TagsDialog";
import "./gallery.css";

const SIZES = { s: 130, m: 190, l: 290 };
type Size = keyof typeof SIZES;
const SORTS: ScreenshotSort[] = ["newest", "oldest", "largest"];

export default function Gallery() {
  const q = (k: string) => query().get(k) ?? undefined;
  const tag = () => q("tag");
  const sort = () => (SORTS.includes(q("sort") as ScreenshotSort) ? (q("sort") as ScreenshotSort) : "newest");
  const filter = createMemo<ScreenshotQuery>(() => ({
    instance: q("instance"),
    world: q("world"),
    server: q("server"),
    favorite: q("favourite") ? true : undefined,
    tags: tag() ? [tag()!] : [],
    text: q("text") ?? "",
    sort: sort(),
  }));
  const filtered = () => ["instance", "world", "server", "favourite", "tag", "text"].some((k) => q(k));
  const clearFilters = () => (setText(""), setQuery({ instance: null, world: null, server: null, favourite: null, tag: null, text: null }));
  const shots = useShots(filter);
  const list = () => shots.items() ?? [];

  // Counted over everything, so that a filter always shows what else there is.
  const fresh = { on: ["screenshotsChanged" as const] };
  const byInstance = useQuery("screenshots.list", () => ({ groupBy: "instance" as const, limit: 1 }), fresh);
  const byWorld = useQuery("screenshots.list", () => ({ groupBy: "world" as const, limit: 1 }), fresh);
  const byServer = useQuery("screenshots.list", () => ({ groupBy: "server" as const, limit: 1 }), fresh);
  const tags = useQuery("screenshots.tags", () => ({}), fresh);

  const [text, setText] = createSignal(q("text") ?? "");
  createEffect(
    on(text, (v) => {
      const id = setTimeout(() => v.trim() !== (q("text") ?? "") && setQuery({ text: v.trim() || null }), 220);
      onCleanup(() => clearTimeout(id));
    }, { defer: true }),
  );

  const [size, setSize] = createSignal<Size>(readSize());
  createEffect(() => {
    try {
      localStorage.setItem("pumice.gallery.size", size());
    } catch {
      /* storage can be unavailable */
    }
  });

  // ---- selection ----

  const [chosen, setChosen] = createSignal<ReadonlySet<string>>(new Set());
  const selected = createMemo(() => list().filter((s) => chosen().has(keyOf(s))));
  let anchor = -1;
  const toggle = (i: number, range = false) => {
    const next = new Set(chosen());
    if (range && anchor >= 0) for (let k = Math.min(anchor, i); k <= Math.max(anchor, i); k++) next.add(keyOf(list()[k]!));
    else {
      const k = keyOf(list()[i]!);
      next.has(k) ? next.delete(k) : next.add(k);
    }
    anchor = i;
    setChosen(next);
  };
  const clear = () => setChosen(new Set<string>());
  createEffect(on(filter, clear, { defer: true }));

  const [open, setOpen] = createSignal(q("instance") && q("open") ? `${q("instance")}/${q("open")}` : undefined);
  const [comparing, setComparing] = createSignal<[string, string]>();
  const [tagging, setTagging] = createSignal<Screenshot[]>();
  const at = (key: string | undefined) => (key ? list().findIndex((s) => keyOf(s) === key) : -1);

  const drop = async (l: Screenshot[]) => {
    if (await removeShots(l)) clear();
  };
  const compare = (a: Screenshot, b: Screenshot) => setComparing(a.takenAt <= b.takenAt ? [keyOf(a), keyOf(b)] : [keyOf(b), keyOf(a)]);

  const menu = (s: Screenshot): MenuEntry[] => {
    const many = chosen().has(keyOf(s)) && selected().length > 1 ? selected() : undefined;
    const l = many ?? [s];
    const on = l.every((x) => x.favorite);
    return [
      many ? { title: t("common.selected", { count: many.length }) } : { label: t("common.open"), icon: "maximize-2", onSelect: () => setOpen(keyOf(s)) },
      { label: on ? t("gallery.unfavourite") : t("gallery.favourite"), icon: "heart", onSelect: () => setFavourite(shots, l, !on) },
      { label: t("gallery.tags"), icon: "tag", onSelect: () => void setTagging(l) },
      { separator: true },
      !many && { label: t("gallery.copy"), icon: "copy", onSelect: () => copyShot(s) },
      { label: t("gallery.export"), icon: "folder-output", onSelect: () => exportShots(l) },
      !many && { label: t("common.openFolder"), icon: "folder-open", onSelect: () => showFolder(s) },
      !many && instanceById(s.instance) && { label: t("gallery.banner", { name: instanceById(s.instance)!.name }), icon: "image-plus", onSelect: () => setBanner(s, s.instance) },
      l.length === 2 && { label: t("gallery.compare"), icon: "columns-2", onSelect: () => compare(l[0]!, l[1]!) },
      { separator: true },
      { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => drop(l) },
    ];
  };

  useCommands(() => [
    { id: "gl:fav", title: t("gallery.showFavourites"), words: "screenshots photos", group: t("shell.actions"), icon: "heart", run: () => setQuery({ favourite: "1" }) },
    { id: "gl:all", title: t("gallery.selectAll"), words: "screenshots photos", group: t("shell.actions"), icon: "copy-check", run: () => setChosen(new Set(list().map(keyOf))) },
  ]);

  // ---- the grid ----

  let grid!: HTMLDivElement;
  let scroller: HTMLElement = document.documentElement;
  const [measure, width] = useWidth();
  const byTime = () => sort() !== "largest";
  const sections = createMemo<Section[]>(() => arrange(list(), Math.floor(width()), Math.min(SIZES[size()], Math.max(110, width() / 3.2)), byTime()));
  const height = () => sections().reduce((n, s) => n + s.height, 0);
  // In steps, so that most scroll events change nothing.
  const [view, setView] = createSignal<[number, number]>([0, 1400], { equals: (a, b) => a[0] === b[0] && a[1] === b[1] });
  const look = () => {
    const top = scroller.getBoundingClientRect().top - grid.getBoundingClientRect().top;
    const step = 240;
    setView([Math.floor(top / step) * step - 480, Math.ceil((top + scroller.clientHeight) / step) * step + 720]);
  };
  onMount(() => {
    scroller = grid.closest<HTMLElement>(".scroll") ?? scroller;
    scroller.addEventListener("scroll", look, { passive: true });
    const ro = new ResizeObserver(look);
    ro.observe(scroller);
    onCleanup(() => {
      scroller.removeEventListener("scroll", look);
      ro.disconnect();
    });
    createEffect(on(sections, look));
  });

  /** Move the keyboard focus, scrolling when needed. */
  const focus = (i: number) => {
    const s = sections().find((x) => i >= x.first && i < x.first + x.count);
    const row = s?.rows.find((r) => r.cells.some((c) => c.index === i));
    if (!s || !row) return;
    const offset = grid.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop;
    const top = offset + s.top + row.top;
    if (top - 60 < scroller.scrollTop) scroller.scrollTop = top - 60;
    else if (top + row.height + 20 > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = top + row.height + 20 - scroller.clientHeight;
    look();
    grid.querySelector<HTMLElement>(`[data-i="${i}"]`)?.focus({ preventScroll: true });
  };
  const keys = (e: KeyboardEvent) => {
    if (open() || comparing() || (e.target as Element).closest?.("input, .popover, .dialog")) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setChosen(new Set(list().map(keyOf)));
      return;
    }
    if (e.key === "Escape" && chosen().size) return clear();
    const tile = (e.target as Element).closest?.<HTMLElement>("[data-i]");
    if (!tile) return;
    const i = Number(tile.dataset.i);
    const go = { ArrowLeft: i - 1, ArrowRight: i + 1, ArrowUp: neighbour(sections(), i, false), ArrowDown: neighbour(sections(), i, true), Home: 0, End: list().length - 1 }[e.key];
    if (go !== undefined) focus(Math.min(list().length - 1, Math.max(0, go)));
    else if (e.key === " ") toggle(i, e.shiftKey);
    else if (e.key === "Delete") void drop(chosen().size ? selected() : [list()[i]!]).catch(toastError);
    else if (e.key.toLowerCase() === "f" && !e.ctrlKey && !e.metaKey) void setFavourite(shots, [list()[i]!], !list()[i]!.favorite).catch(toastError);
    else return;
    e.preventDefault();
  };
  addEventListener("keydown", keys);
  onCleanup(() => removeEventListener("keydown", keys));

  const count = (n: number) => num(n);
  const place = () => (q("world") ? `w:${q("world")}` : q("server") ? `s:${q("server")}` : "");
  const places = () => [
    { value: "", label: t("gallery.anywhere"), icon: "map-pin" as IconName },
    ...(byWorld()?.groups ?? []).filter((g) => g.key).map((g) => ({ value: `w:${g.key}`, label: g.key!, hint: count(g.count), icon: "globe" as IconName, group: t("shell.nav_worlds") })),
    ...(byServer()?.groups ?? []).filter((g) => g.key).map((g) => ({ value: `s:${g.key}`, label: g.key!, hint: count(g.count), icon: "server" as IconName, group: t("shell.nav_servers") })),
  ];
  const instancesWithShots = () => [
    { value: "", label: t("gallery.allInstances"), icon: "boxes" as IconName },
    ...(byInstance()?.groups ?? []).flatMap((g) => (g.key ? [{ value: g.key, label: instanceById(g.key)?.name ?? g.key, hint: count(g.count) }] : [])),
  ];
  const nothing = () => shots.items() && !list().length && !filtered();

  return (
    <div class="page gl" data-wide="">
      <header class="page-head">
        <div class="grow">
          <h1>{t("gallery.title")}</h1>
          <Show when={shots.items() && !nothing()}>
            <p class="gl-count num">{t("gallery.count", { count: shots.total() })}</p>
          </Show>
        </div>
        <Show when={!nothing()}>
          <SearchField value={text()} onInput={setText} placeholder={t("gallery.search")} fieldStyle={{ width: "min(280px, 40%)" }} />
          <div class="btn-group" role="group" aria-label={t("gallery.size")}>
            <For each={[["s", "grid-3x3"], ["m", "grid-2x2"], ["l", "square"]] as [Size, IconName][]}>
              {([v, icon]) => <Button icon={icon} pressed={size() === v} tip={t(`gallery.size_${v}`)} onClick={() => void setSize(v)} />}
            </For>
          </div>
        </Show>
      </header>

      <Show when={!nothing()}>
        <div class="gl-filters">
          <Select size="s" label={t("gallery.instance")} value={q("instance") ?? ""} options={instancesWithShots()} onChange={(v) => setQuery({ instance: v || null })} />
          <Select size="s" label={t("gallery.place")} value={place()} options={places()} onChange={(v) => setQuery({ world: v.startsWith("w:") ? v.slice(2) : null, server: v.startsWith("s:") ? v.slice(2) : null })} />
          <button type="button" class="chip" aria-pressed={!!q("favourite")} onClick={() => setQuery({ favourite: q("favourite") ? null : "1" })}>
            <Icon name="heart" />
            {t("gallery.favourites")}
          </button>
          <Show when={(tags()?.length ?? 0) > 4} fallback={<For each={tags()}>{(x) => <TagChip name={x.tag} />}</For>}>
            <Select
              size="s"
              icon="tag"
              label={t("gallery.tags")}
              value={tag() ?? ""}
              onChange={(v) => setQuery({ tag: v || null })}
              options={[{ value: "", label: t("gallery.anyTag"), icon: "tag" }, ...tags()!.map((x) => ({ value: x.tag, label: x.tag, hint: count(x.count) }))]}
            />
          </Show>
          <Show when={filtered()}>
            <Button size="s" tone="ghost" icon="x" onClick={clearFilters}>
              {t("common.clear")}
            </Button>
          </Show>
          <span class="grow" />
          <Select size="s" icon="arrow-down-up" label={t("gallery.sort")} value={sort()} options={SORTS.map((v) => ({ value: v, label: t(`gallery.sort_${v}`) }))} onChange={(v) => setQuery({ sort: v === "newest" ? null : v })} />
        </div>
      </Show>

      <Show when={shots.error()}>
        <ErrorNote error={shots.error()} retry={shots.reload} />
      </Show>
      <div ref={measure}>
        <Switch>
          <Match when={!shots.items() && !shots.error()}>
            <Placeholder height={SIZES[size()]} />
          </Match>
          <Match when={nothing()}>
            <div class="card">
              <Empty icon="image" title={t("gallery.emptyTitle")}>
                {t("gallery.emptyBody")}
              </Empty>
            </div>
          </Match>
          <Match when={shots.items() && !list().length}>
            <Empty icon="search" title={t("common.noResults")} actions={<Button onClick={clearFilters}>{t("gallery.showAll")}</Button>} />
          </Match>
        </Switch>
        <div ref={grid} class="gl-grid" data-picking={chosen().size ? "" : undefined} style={{ height: `${height()}px` }}>
          <For each={between(sections(), ...view())}>{(s) => <Month section={s} />}</For>
        </div>
      </div>

      <Show when={chosen().size}>
        <div class="gl-bar" role="toolbar" aria-label={t("common.selected", { count: selected().length })}>
          <Button tone="ghost" size="s" icon="x" tip={t("gallery.unselect")} onClick={clear} />
          <b class="num">{t("common.selected", { count: selected().length })}</b>
          <Button size="s" tone="ghost" icon="heart" onClick={() => setFavourite(shots, selected(), !selected().every((s) => s.favorite))}>
            {selected().every((s) => s.favorite) ? t("gallery.unfavouriteShort") : t("gallery.favouriteShort")}
          </Button>
          <Button size="s" tone="ghost" icon="tag" onClick={() => void setTagging(selected())}>
            {t("gallery.tags")}
          </Button>
          <Show when={selected().length === 2}>
            <Button size="s" tone="ghost" icon="columns-2" onClick={() => void compare(selected()[0]!, selected()[1]!)}>
              {t("gallery.compare")}
            </Button>
          </Show>
          <Button size="s" tone="ghost" icon="folder-output" onClick={() => exportShots(selected())}>
            {t("common.export")}
          </Button>
          <Button size="s" tone="danger" icon="trash-2" onClick={() => drop(selected())}>
            {t("common.delete")}
          </Button>
        </div>
      </Show>

      <Show when={at(open()) >= 0}>
        <ShotViewer
          shots={shots}
          index={at(open())}
          onIndex={(i) => setOpen(keyOf(list()[i]!))}
          onClose={() => {
            const i = at(open());
            setOpen();
            if (i >= 0) focus(i);
          }}
          onTags={(s) => void setTagging([s])}
          onCompare={compare}
        />
      </Show>
      <Show when={comparing()}>
        {(c) => <Compare list={list()} before={list()[at(c()[0])]} after={list()[at(c()[1])]} onChange={(a, b) => setComparing([keyOf(a), keyOf(b)])} onClose={() => setComparing()} />}
      </Show>
      <Show when={tagging()} keyed>
        {(l) => (
          <TagsDialog
            title={l.length > 1 ? t("gallery.tagMany", { count: l.length }) : t("gallery.tags")}
            tags={l.map((s) => s.tags)}
            known={(tags() ?? []).map((x) => x.tag)}
            onClose={() => setTagging()}
            onSave={(c) => changeTags(l, c.add, c.remove)}
          />
        )}
      </Show>
    </div>
  );

  function TagChip(props: { name: string }) {
    return (
      <button type="button" class="chip" aria-pressed={tag() === props.name} onClick={() => setQuery({ tag: tag() === props.name ? null : props.name })}>
        <Icon name="tag" />
        {props.name}
      </button>
    );
  }

  function Month(props: { section: Section }) {
    const s = props.section;
    const own = () => list().slice(s.first, s.first + s.count);
    const all = () => own().every((x) => chosen().has(keyOf(x)));
    const flip = () => {
      const next = new Set(chosen());
      const off = all();
      for (const x of own()) off ? next.delete(keyOf(x)) : next.add(keyOf(x));
      setChosen(next);
    };
    const rows = createMemo(() => between(s.rows, view()[0] - s.top, view()[1] - s.top));
    return (
      <section class="gl-month" style={{ top: `${s.top}px`, height: `${s.height}px` }} aria-label={s.at ? month(s.at) : t("gallery.title")}>
        <Show when={s.at}>
          {(at) => (
            <header>
              <h2>{month(at())}</h2>
              <span class="muted num">{num(s.count)}</span>
              <Button size="s" tone="ghost" onClick={flip}>
                {all() ? t("gallery.unselect") : t("gallery.selectMonth")}
              </Button>
            </header>
          )}
        </Show>
        <For each={rows()}>{(r) => <Line row={r} />}</For>
      </section>
    );
  }

  function Line(props: { row: Row }) {
    const r = props.row;
    return (
      <>
        <For each={r.days}>
          {(d) => (
            <div class="gl-day truncate" style={{ top: `${r.top - 25}px`, left: `${d.x}px`, width: `${d.w}px` }}>
              {dayName(d.at)}
            </div>
          )}
        </For>
        <For each={r.cells}>{(c) => <Tile cell={c} row={r} />}</For>
      </>
    );
  }

  function Tile(props: { cell: Cell; row: Row }) {
    const { cell, row } = props;
    const s = cell.shot;
    const on = () => chosen().has(keyOf(s));
    const name = () => `${dayName(s.takenAt)}, ${placeOf(s) ?? instanceById(s.instance)?.name ?? s.instance}`;
    return (
      <div class="gl-tile" data-part="screenshot" data-on={on() ? "" : undefined} style={{ top: `${row.top}px`, left: `${cell.x}px`, width: `${cell.w}px`, height: `${row.height}px` }} onContextMenu={(e) => openMenu(e, menu(s))}>
        <button
          type="button"
          class="open"
          data-i={cell.index}
          aria-label={name()}
          onClick={(e) => (chosen().size || e.ctrlKey || e.metaKey || e.shiftKey ? toggle(cell.index, e.shiftKey) : setOpen(keyOf(s)))}
        >
          <img src={assetUrl(`${s.url}&w=${Math.ceil(cell.w * devicePixelRatio)}`)} alt="" loading="lazy" decoding="async" draggable={false} />
        </button>
        <button type="button" class="gl-check" role="checkbox" aria-checked={on()} aria-label={t("gallery.select")} tabindex={-1} onClick={(e) => toggle(cell.index, e.shiftKey)}>
          <Icon name="check" />
        </button>
        <Show when={s.favorite}>
          <Icon name="heart" size={17} class="gl-heart" />
        </Show>
        <Show when={!q("instance") && size() !== "s" && instanceById(s.instance)}>
          {(i) => (
            <span class="gl-from">
              <InstanceIcon instance={i()} size={20} />
              <span class="truncate">{placeOf(s) ?? i().name}</span>
            </span>
          )}
        </Show>
      </div>
    );
  }
}

function readSize(): Size {
  try {
    const v = localStorage.getItem("pumice.gallery.size");
    return v && v in SIZES ? (v as Size) : "m";
  } catch {
    return "m";
  }
}

/** "Saturday 26", because the month is in the heading. */
let dayFormat: { lang: string; f: Intl.DateTimeFormat } | undefined;
function dayName(ms: number) {
  if (dayFormat?.lang !== language()) dayFormat = { lang: language(), f: new Intl.DateTimeFormat(language(), { weekday: "short", day: "numeric", month: "short" }) };
  return dayFormat.f.format(ms);
}

function Placeholder(props: { height: number }) {
  return (
    <div class="gl-wait" aria-busy="true">
      <For each={[1.8, 1.3, 1.8, 0.7, 1.8, 1.8, 1.3, 1.8, 2.3, 1.8, 1.8, 1.8]}>{(a) => <Skeleton h={`${props.height}px`} w={`${props.height * a}px`} r="var(--p-radius-s)" />}</For>
    </div>
  );
}

