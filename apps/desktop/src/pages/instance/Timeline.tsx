// The history of an instance: a line of points one can go back to.
import { createMemo, createSignal, For, onCleanup, Show } from "solid-js";
import type { OutcomeResult, TimelineEntry } from "../../api/types";
import { bytes, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate, query, segments, setQuery } from "../../lib/router";
import { useCommands } from "../../shell/CommandPalette";
import { Badge, Button, Callout, Empty, ErrorNote, Icon, type IconName, MenuButton, openMenu, SearchField, Select, Skeleton, VirtualList } from "../../ui/kit";
import { useInst } from "./data";
import { branchMenu, CleanDialog, nameOf, pointMenu, restore, running, SaveDialog, undoLast } from "./timeline/actions";
import { Detail } from "./timeline/Detail";
import { branchColors, clock, day, iconOf, isAbout, type Rail, rails, sameDay, say, sentence, titleOf } from "./timeline/model";
import { Search } from "./timeline/Search";
import "./timeline/timeline.css";

export default function Timeline() {
  return (
    <Show when={segments()[3] === "search"} fallback={<History />}>
      <Search />
    </Show>
  );
}

const ROW = 64;
interface Point {
  e: TimelineEntry;
  rail: Rail;
  /** First of its day. */
  day: boolean;
}
type Filter = "all" | "named" | "worked" | "crashed";

function History() {
  const d = useInst();
  const [save, setSave] = createSignal(false);
  const [clean, setClean] = createSignal(false);
  const list = useQuery("timeline.list", () => ({ instance: d.id }), { on: (e) => (e.type === "contentChanged" && e.instance === d.id) || isAbout(e, "timeline", d.id) });
  const usage = useQuery("timeline.usage", () => !!list()?.entries.length && { instance: d.id }, { on: (e) => isAbout(e, "timeline", d.id) });
  const search = useQuery("timeline.bisectState", () => ({ instance: d.id }), { on: (e) => isAbout(e, "timeline.bisect", d.id) });
  // Settings files change in the game or an editor, and nobody tells us.
  const look = () => void list.refetch();
  addEventListener("focus", look);
  onCleanup(() => removeEventListener("focus", look));

  const byId = createMemo(() => new Map(list()?.entries.map((e) => [e.id, e])));
  const id = () => query().get("p") ?? "now";
  const vs = () => query().get("vs") ?? "";
  const picking = () => vs() === "pick";
  const text = () => query().get("q") ?? "";
  const filter = () => (query().get("show") ?? "all") as Filter;
  const filtered = () => !!text() || filter() !== "all";

  const color = createMemo(() => (list() ? branchColors(list()!) : () => 0));
  const drawn = createMemo(() => rails(list()?.entries ?? [], list()?.head, color(), 0));
  const points = createMemo<Point[]>(() => {
    const words = text().toLowerCase().split(/\s+/).filter(Boolean);
    const fits = (e: TimelineEntry) => {
      const f = filter();
      if (f === "named" && !e.label && !e.pinned) return false;
      if ((f === "worked" || f === "crashed") && !e.outcomes.some((o) => o.result === f)) return false;
      const all = words.length ? `${titleOf(e, byId())} ${sentence(e.changes)} ${say(e.reason)} ${e.branch}`.toLowerCase() : "";
      return words.every((w) => all.includes(w));
    };
    const alone: Rail = { lane: 0, pass: [], join: [] };
    const kept = (list()?.entries ?? []).flatMap((e, i) => (fits(e) ? [{ e, rail: filtered() ? alone : drawn().rails[i]! }] : []));
    return kept.map((p, i) => ({ ...p, day: !i || !sameDay(p.e.at, kept[i - 1]!.e.at) }));
  });
  const lanes = () => (filtered() ? 1 : drawn().width);
  const gap = () => Math.min(30, 132 / lanes());
  const tips = createMemo(() => {
    const m = new Map<string, string[]>();
    if ((list()?.branches.length ?? 0) > 1) for (const b of list()!.branches) if (b.tip) m.set(b.tip, [...(m.get(b.tip) ?? []), b.name]);
    return m;
  });

  const select = (p: string) => {
    if (picking() && p !== "now" && p !== id()) setQuery({ vs: p });
    else setQuery({ p: p === "now" ? null : p, vs: null });
  };
  let box!: HTMLDivElement;
  const key = (e: KeyboardEvent) => {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step || picking()) return;
    e.preventDefault();
    const ids = ["now", ...points().map((p) => p.e.id)];
    const next = ids[Math.min(ids.length - 1, Math.max(0, ids.indexOf(id()) + step))]!;
    select(next);
    requestAnimationFrame(() => {
      const el = box.querySelector<HTMLElement>(`[data-id="${next}"]`);
      el?.focus({ preventScroll: true });
      el?.scrollIntoView({ block: "nearest" });
    });
  };

  // After going back, the way forward again is the one thing that matters.
  const back = createMemo(() => {
    const h = list()?.head ? byId().get(list()!.head!) : undefined;
    return h?.restoredFrom && h.parent && byId().has(h.parent) && !list()!.pending ? h : undefined;
  });
  /** The present came from undoing a restore. */
  const redo = () => {
    const h = back()!;
    const before = byId().get(h.parent!);
    return !!before?.restoredFrom && before.parent === h.restoredFrom;
  };
  const undoable = () => !back() && (list()?.pending || (list()?.entries.length ?? 0) > 1);
  const searching = () => search() && search()!.phase !== "idle";
  useCommands(() => [
    { id: "tl:save", title: t("timeline.save"), group: t("instance.tab_timeline"), icon: "bookmark", run: () => setSave(true) },
    { id: "tl:search", title: t("timeline.whatBroke"), group: t("instance.tab_timeline"), icon: "scan-search", run: () => navigate(d.at("timeline/search")) },
  ]);

  return (
    <div class="tl" data-open={id() !== "now" ? "" : undefined} data-part="timeline">
      <div class="tl-bar">
        <Button tone="soft" icon="bookmark" onClick={() => setSave(true)}>
          {t("timeline.save")}
        </Button>
        <Show when={undoable()}>
          <Button icon="undo-2" disabled={running(d)} tip={running(d) ? t("timeline.closeGame") : undefined} onClick={() => undoLast(d)}>
            {t("timeline.undoLast")}
          </Button>
        </Show>
        <Show when={(list()?.entries.length ?? 0) > 1}>
          <Button icon="scan-search" onClick={() => navigate(d.at("timeline/search"))}>
            {t("timeline.whatBroke")}
          </Button>
        </Show>
        <span class="grow" />
        <Show when={(list()?.branches.length ?? 0) > 1} fallback={<Show when={list()?.entries.length}><MenuButton tone="ghost" icon="ellipsis" tip={t("common.more")} items={() => branchMenu(d, list()!)} /></Show>}>
          <MenuButton icon="git-branch" iconEnd="chevron-down" items={() => branchMenu(d, list()!)}>
            <span class="truncate tl-branch-name">{list()!.branch}</span>
          </MenuButton>
        </Show>
      </div>

      <Show when={searching()}>
        <Callout
          tone={search()!.phase === "done" ? "ok" : "accent"}
          icon="scan-search"
          title={t(search()!.phase === "done" ? "timeline.searchDone" : "timeline.searchOpen")}
          actions={
            <Button size="s" onClick={() => navigate(d.at("timeline/search"))}>
              {t(search()!.phase === "done" ? "timeline.seeResult" : "timeline.goOn")}
            </Button>
          }
        >
          {t(search()!.phase === "done" ? "timeline.searchDoneBody" : "timeline.searchOpenBody")}
        </Callout>
      </Show>
      <Show when={back()}>
        {(h) => (
          <Callout
            tone="accent"
            icon="history"
            title={redo() ? t("timeline.undone") : titleOf(h(), byId())}
            actions={
              <Button size="s" tone={redo() ? "neutral" : "primary"} icon={redo() ? "redo-2" : "undo-2"} disabled={running(d)} onClick={() => restore(d, h().parent!, { title: t(redo() ? "timeline.redone" : "timeline.undone"), back: t(redo() ? "common.undo" : "timeline.redo") })}>
                {redo() ? t("timeline.redo") : t("common.undo")}
              </Button>
            }
          >
            {t("timeline.backBody")}
          </Callout>
        )}
      </Show>
      <Show when={picking() && byId().get(id())}>
        {(e) => (
          <Callout tone="accent" icon="git-compare" title={t("timeline.pickOther", { when: nameOf(e()) })} actions={<Button size="s" onClick={() => setQuery({ vs: null })}>{t("common.cancel")}</Button>}>
            {t("timeline.pickOtherBody")}
          </Callout>
        )}
      </Show>

      <Show when={!list.error() || list()} fallback={<ErrorNote error={list.error()} retry={list.refetch} />}>
        <Show when={list()} fallback={<Loading />}>
          {(tl) => (
            <Show
              when={tl().entries.length}
              fallback={
                <Empty icon="history" title={t("timeline.empty")} actions={<Button tone="primary" icon="bookmark" onClick={() => setSave(true)}>{t("timeline.saveFirst")}</Button>}>
                  {t("timeline.emptyBody")}
                </Empty>
              }
            >
              <div class="tl-body" data-picking={picking() ? "" : undefined}>
                <div class="tl-main" ref={box} onKeyDown={key} style={{ "--lanes": `${lanes() * gap()}px` }}>
                  <Show when={tl().entries.length > 8}>
                    <div class="tl-filter">
                      <SearchField size="s" value={text()} placeholder={t("timeline.find")} aria-label={t("timeline.find")} onInput={(v) => setQuery({ q: v })} fieldClass="grow" />
                      <Select<Filter>
                        size="s"
                        label={t("timeline.show")}
                        value={filter()}
                        onChange={(v) => setQuery({ show: v === "all" ? null : v })}
                        options={(["all", "named", "worked", "crashed"] as const).map((value) => ({ value, label: t(`timeline.show_${value}`) }))}
                      />
                    </div>
                  </Show>
                  <Show when={!filtered()}>
                    <button type="button" class="tl-row tl-now" data-id="now" aria-current={id() === "now" ? "true" : undefined} onClick={() => select("now")}>
                      <span class="tl-when" />
                      <span class="tl-rail">
                        <Lines rail={{ lane: 0, down: tl().head ? 0 : undefined, pass: [], join: [] }} gap={gap()} lanes={lanes()} />
                        <span class="tl-dot" data-now="" style={{ "--x": `${gap() / 2}px` }} />
                      </span>
                      <span class="tl-text">
                        <b class="truncate">{t("timeline.now")}</b>
                        <span class="truncate" classList={{ muted: !tl().pending }}>
                          {tl().pending ? sentence(tl().pending) || t("timeline.somethingChanged") : t("timeline.allSaved")}
                        </span>
                      </span>
                    </button>
                  </Show>
                  <Show when={points().length} fallback={<Empty icon="search" title={t("common.noResults")} actions={<Button onClick={() => setQuery({ q: null, show: null })}>{t("timeline.showAll")}</Button>} />}>
                    <VirtualList items={points()} rowHeight={ROW} overscan={6}>
                      {(p) => (
                        <button
                          type="button"
                          class="tl-row"
                          data-id={p.e.id}
                          data-self={picking() && p.e.id === id() ? "" : undefined}
                          aria-current={id() === p.e.id || vs() === p.e.id ? "true" : undefined}
                          onClick={() => select(p.e.id)}
                          onContextMenu={(ev) => openMenu(ev, pointMenu(d, tl(), p.e))}
                        >
                          <span class="tl-when num">
                            <Show when={p.day}>
                              <b>{day(p.e.at)}</b>
                            </Show>
                            <span class="muted">{clock(p.e.at)}</span>
                          </span>
                          <span class="tl-rail">
                            <Show when={!filtered()}>
                              <Lines rail={p.rail} gap={gap()} lanes={lanes()} />
                            </Show>
                            <span class="tl-dot" data-c={filtered() ? 0 : color()(p.e.branch)} data-named={p.e.label || p.e.pinned ? "" : undefined} style={{ "--x": `${p.rail.lane * gap() + gap() / 2}px` }}>
                              <Icon name={iconOf(p.e)} size={14} />
                            </span>
                          </span>
                          <Words e={p.e} byId={byId()} />
                          <span class="tl-marks">
                            <For each={tips().get(p.e.id)}>
                              {(b) => (
                                <span class="badge tl-tip" data-c={color()(b)}>
                                  <Icon name="git-branch" />
                                  <span class="truncate">{b}</span>
                                </span>
                              )}
                            </For>
                            <Show when={p.e.pinned}>
                              <Icon name="pin" size={15} class="muted" />
                            </Show>
                            <Mark e={p.e} />
                          </span>
                        </button>
                      )}
                    </VirtualList>
                  </Show>
                  <Show when={usage()}>
                    {(u) => (
                      <footer class="tl-foot">
                        <Icon name="hard-drive" size={16} />
                        <span class="grow">{t("timeline.usage", { count: u().snapshots, size: bytes(u().extraBytes + u().listBytes) })}</span>
                        <button type="button" class="ins-link" onClick={() => setClean(true)}>
                          {t("timeline.cleanUp")}
                        </button>
                      </footer>
                    )}
                  </Show>
                </div>
                <aside class="tl-side card" aria-live="polite">
                  <Detail tl={tl()} byId={byId()} id={id()} vs={vs()} />
                </aside>
              </div>
            </Show>
          )}
        </Show>
      </Show>
      <Show when={save()}>
        <SaveDialog d={d} onClose={() => setSave(false)} />
      </Show>
      <Show when={clean() && usage()}>
        <CleanDialog d={d} usage={usage()!} onClose={() => setClean(false)} />
      </Show>
    </div>
  );
}

function Words(props: { e: TimelineEntry; byId: Map<string, TimelineEntry> }) {
  const title = () => titleOf(props.e, props.byId);
  const below = () => {
    const s = sentence(props.e.changes);
    if ((props.e.label || props.e.restoredFrom) && s) return s;
    const r = say(props.e.reason);
    return r === title() ? "" : r;
  };
  return (
    <span class="tl-text">
      <b class="truncate">{title()}</b>
      <span class="truncate muted">{below()}</span>
    </span>
  );
}

const MARKS: Partial<Record<OutcomeResult, ["ok" | "danger" | "info", IconName, string]>> = {
  worked: ["ok", "circle-check", "timeline.markWorked"],
  crashed: ["danger", "bug", "timeline.markCrashed"],
  running: ["info", "play", "timeline.markRunning"],
};

function Mark(props: { e: TimelineEntry }) {
  // A crash is worth showing even when another run went well.
  const m = () => {
    const last = props.e.outcomes.at(-1)?.result;
    return MARKS[last === "crashed" ? "crashed" : (props.e.verdict ?? "unclear")];
  };
  return (
    <Show when={m()} keyed>
      {([tone, icon, key]) => (
        <Badge tone={tone} icon={icon}>
          {t(key)}
        </Badge>
      )}
    </Show>
  );
}

function Lines(props: { rail: Rail; gap: number; lanes: number }) {
  const x = (l: number) => l * props.gap + props.gap / 2;
  const mid = ROW / 2;
  return (
    <svg width={props.lanes * props.gap} height={ROW} aria-hidden="true">
      <For each={props.rail.pass}>{([l, c]) => <path data-c={c} d={`M${x(l)} 0V${ROW}`} />}</For>
      <For each={props.rail.join}>{([l, c]) => <path data-c={c} d={`M${x(l)} 0C${x(l)} ${mid * 0.8} ${x(l)} ${mid} ${x(props.rail.lane)} ${mid}`} />}</For>
      <Show when={props.rail.up !== undefined}>
        <path data-c={props.rail.up} d={`M${x(props.rail.lane)} 0V${mid}`} />
      </Show>
      <Show when={props.rail.down !== undefined}>
        <path data-c={props.rail.down} d={`M${x(props.rail.lane)} ${mid}V${ROW}`} />
      </Show>
    </svg>
  );
}

const Loading = () => (
  <div class="tl-body">
    <div class="tl-main col">
      <For each={[1, 2, 3, 4, 5, 6]}>{() => <Skeleton h="52px" r="12px" />}</For>
    </div>
    <div class="tl-side">
      <Skeleton h="320px" r="18px" />
    </div>
  </div>
);
