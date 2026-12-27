// Worlds as save slots. Used by the Worlds page (every instance) and by the page of one instance.
import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from "solid-js";
import { call, onEvent } from "../../api/client";
import type { ApiEvent, Instance, WorldBackup, WorldInfo } from "../../api/types";
import { useFileDrop } from "../../lib/files";
import { ago, bytes, duration, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate, query, setQuery } from "../../lib/router";
import { activeTasks, gameOf, instanceById, instances, instancesLoaded } from "../../lib/state";
import { openCreate } from "../../shell/create";
import { loaderName } from "../../shell/loaders";
import { InstanceIcon } from "../../ui/art";
import { Badge, Button, Dialog, Empty, ErrorNote, Icon, MenuButton, openMenu, Progress, SearchField, Select, Skeleton } from "../../ui/kit";
import { importWorld, playWorld, restore, worldMenu } from "./actions";
import { cleanName, measure, onVisible, openDialog, sizeOf, WorldIcon, worldPath } from "./shared";
import "./worlds.css";

type Sort = "played" | "name" | "size";
type Shelf = { list: WorldInfo[]; error?: unknown };

/** Worlds of the given instances. Each instance loads on its own, so a slow or broken one holds back nobody. */
function useWorlds(ids: () => string[]) {
  const [shelves, setShelves] = createSignal<Record<string, Shelf>>({});
  let gone = false;
  const load = async (instance: string) => {
    let shelf: Shelf;
    try {
      // Worlds that did not change stay the same object, so their cards are not drawn again.
      const old = new Map(shelves()[instance]?.list.map((w) => [JSON.stringify(w), w]));
      shelf = { list: (await call("worlds.list", { instance })).map((w) => old.get(JSON.stringify(w)) ?? w) };
    } catch (error) {
      shelf = { list: shelves()[instance]?.list ?? [], error };
    }
    if (!gone) setShelves((s) => ({ ...s, [instance]: shelf }));
  };
  createEffect(on(() => ids().join("\n"), () => ids().forEach((i) => shelves()[i] || void load(i))));
  const pending = new Map<string, ReturnType<typeof setTimeout>>();
  const off = onEvent((e: ApiEvent) => {
    const hit = e.type === "worldsChanged" ? e.instance : e.type === "game" && ["running", "exited", "crashed"].includes(e.state.phase) ? e.state.instance : undefined;
    if (!hit || !ids().includes(hit)) return;
    clearTimeout(pending.get(hit));
    pending.set(hit, setTimeout(() => void load(hit), 60));
  });
  onCleanup(() => {
    gone = true;
    off();
    pending.forEach(clearTimeout);
  });
  return { shelves, load, ready: () => ids().every((i) => shelves()[i]) };
}

export function WorldList(props: { instance?: string }) {
  const one = () => props.instance;
  const [text, setText] = createSignal(query().get("q") ?? "");
  const [sort, setSort] = createSignal<Sort>((query().get("sort") as Sort) ?? "played");
  const only = () => one() ?? (query().get("in") || undefined);
  const ids = createMemo(() => (one() ? [one()!] : instances().map((i) => i.id)));
  const { shelves, load, ready } = useWorlds(ids);
  const stats = useQuery("stats.overview", () => ({}), { on: (e) => e.type === "game" && e.state.phase === "exited" });
  const played = (w: WorldInfo) => stats()?.worlds.find((x) => x.instance === w.instance && (x.name === w.folder || x.name === w.name))?.playSecs;

  const all = createMemo(() => ids().flatMap((i) => shelves()[i]?.list ?? []));
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    const list = all().filter((w) => (!only() || w.instance === only()) && (!f || `${cleanName(w.name)} ${w.folder} ${w.version ?? ""} ${w.gameMode ? t(`worlds.mode_${w.gameMode}`) : ""}`.toLowerCase().includes(f)));
    const by = sort();
    if (by === "size") list.forEach(measure);
    return list.sort((a, b) => (by === "name" ? cleanName(a.name).localeCompare(cleanName(b.name)) : by === "size" ? (sizeOf(b) ?? 0) - (sizeOf(a) ?? 0) : (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0)));
  });
  const groups = createMemo(() => {
    const map = new Map<string, WorldInfo[]>();
    for (const w of shown()) map.set(w.instance, [...(map.get(w.instance) ?? []), w]);
    return [...map.keys()];
  });
  const inGroup = (id: string) => shown().filter((w) => w.instance === id);
  const failed = () => ids().filter((i) => shelves()[i]?.error);
  const over = useFileDrop((paths) => importWorld({ instance: only(), source: paths[0] }));

  return (
    <div class="wl" data-part="world-list" data-over={over() ? "" : undefined}>
      <div class="wl-tools">
        <SearchField
          value={text()}
          onInput={(v) => {
            setText(v);
            if (!one()) setQuery({ q: v });
          }}
          placeholder={t("worlds.search")}
          fieldClass="wl-search"
        />
        <Show when={!one() && instances().length > 1}>
          <Select
            icon="box"
            label={t("worlds.instance")}
            value={only() ?? ""}
            onChange={(v) => setQuery({ in: v })}
            options={[{ value: "", label: t("worlds.allInstances") }, ...instances().map((i) => ({ value: i.id, label: i.name, hint: i.mcVersion }))]}
          />
        </Show>
        <Select
          icon="arrow-down-up"
          label={t("worlds.sort")}
          value={sort()}
          onChange={(v) => {
            setSort(v);
            if (!one()) setQuery({ sort: v === "played" ? null : v });
          }}
          options={(["played", "name", "size"] as const).map((v) => ({ value: v, label: t(`worlds.sort_${v}`) }))}
        />
        <Button icon="folder-input" onClick={() => importWorld({ instance: only() })}>
          {t("worlds.import")}
        </Button>
      </div>

      <For each={failed()}>{(i) => <ErrorNote error={shelves()[i]!.error} retry={() => load(i)} />}</For>

      <Show
        when={ready() && (instancesLoaded() || one())}
        fallback={
          <div class="wl-grid">
            <For each={[1, 2, 3, 4, 5, 6]}>{() => <Skeleton h="106px" r="var(--p-radius-l)" />}</For>
          </div>
        }
      >
        <Show
          when={shown().length}
          fallback={
            <Show when={!all().length || !text()} fallback={<Empty icon="search" title={t("common.noResults")}>{t("worlds.noMatch", { text: text() })}</Empty>}>
              <Empty
                icon="globe"
                title={t("worlds.emptyTitle")}
                actions={
                  <Show when={instances().length} fallback={<Button tone="primary" icon="plus" onClick={() => openCreate()}>{t("shell.newInstance")}</Button>}>
                    <Button tone="primary" icon="folder-input" onClick={() => importWorld({ instance: only() })}>
                      {t("worlds.import")}
                    </Button>
                    <Button icon="compass" onClick={() => navigate(`/discover?kind=world${only() ? `&instance=${encodeURIComponent(only()!)}` : ""}`)}>
                      {t("worlds.findMaps")}
                    </Button>
                  </Show>
                }
              >
                {t("worlds.emptyBody")}
              </Empty>
            </Show>
          }
        >
          <Show
            when={!one()}
            fallback={
              <div class="wl-grid">
                <For each={shown()}>{(w) => <WorldCard world={w} played={played(w)} />}</For>
              </div>
            }
          >
            <For each={groups()}>
              {(id) => (
                <section class="wl-group">
                  <Show when={instanceById(id)}>{(i) => <GroupHead inst={i()} count={inGroup(id).length} />}</Show>
                  <div class="wl-grid">
                    <For each={inGroup(id)}>{(w) => <WorldCard world={w} played={played(w)} />}</For>
                  </div>
                </section>
              )}
            </For>
          </Show>
        </Show>
        <Show when={!text()}>
          <Lost ids={only() ? [only()!] : ids()} known={all()} />
        </Show>
      </Show>
    </div>
  );
}

const GroupHead = (props: { inst: Instance; count: number }) => (
  <header>
    <button type="button" class="wl-inst" onClick={() => navigate(`/instance/${encodeURIComponent(props.inst.id)}/worlds`)}>
      <InstanceIcon instance={props.inst} size={26} />
      <b>{props.inst.name}</b>
      <span class="muted">
        {loaderName(props.inst.loader?.kind)} {props.inst.mcVersion}
      </span>
    </button>
    <span class="muted num">{props.count}</span>
  </header>
);

function WorldCard(props: { world: WorldInfo; played?: number }) {
  const w = () => props.world;
  const game = () => gameOf(w().instance);
  // World tasks name their folder in the title; the subject is only the instance.
  const task = () => activeTasks().find((x) => x.subject === w().instance && x.kind.startsWith("worlds.") && x.title.args?.name === w().folder);
  return (
    <article
      class="wl-card"
      data-part="world-card"
      data-problem={w().problem ? "" : undefined}
      ref={(el) => onVisible(el, () => measure(w()))}
      onContextMenu={(e) => openMenu(e, worldMenu(w()))}
    >
      <button type="button" class="wl-open" aria-label={cleanName(w().name)} onClick={() => navigate(worldPath(w(), w().problem ? "health" : ""))} />
      <WorldIcon world={w()} size={74} />
      <div class="wl-text">
        <b class="truncate">{cleanName(w().name)}</b>
        <Show
          when={!w().problem}
          fallback={
            <span class="wl-problem">
              <Icon name="triangle-alert" size={15} />
              {t("worlds.cannotRead")}
            </span>
          }
        >
          <span class="wl-line truncate">
            {[w().hardcore ? t("worlds.hardcore") : w().gameMode && t(`worlds.mode_${w().gameMode}`), !w().hardcore && w().difficulty && t(`worlds.diff_${w().difficulty}`), w().version ?? t("worlds.oldVersion")].filter(Boolean).join(" · ")}
          </span>
        </Show>
        <span class="wl-line muted truncate">
          {[w().lastPlayed ? ago(w().lastPlayed) : t("worlds.neverPlayed"), props.played ? t("worlds.playedFor", { time: duration(props.played) }) : "", sizeOf(w()) === undefined ? "" : bytes(sizeOf(w())!)].filter(Boolean).join(" · ")}
        </span>
        <Show when={w().open || w().hardcore || w().cheats || w().snapshot}>
          <span class="wl-badges">
            <Show when={w().open}>
              <Badge tone="ok">{t("worlds.openNow")}</Badge>
            </Show>
            <Show when={w().hardcore}>
              <Badge tone="danger" icon="heart">
                {t("worlds.oneLife")}
              </Badge>
            </Show>
            <Show when={w().cheats}>
              <Badge icon="terminal">{t("worlds.cheats")}</Badge>
            </Show>
            <Show when={w().snapshot}>
              <Badge icon="flask-conical">{t("worlds.snapshot")}</Badge>
            </Show>
          </span>
        </Show>
      </div>
      <div class="wl-act">
        <Show
          when={!w().problem}
          fallback={
            <Button size="s" tone="soft" icon="heart-pulse" onClick={() => navigate(worldPath(w(), "health"))}>
              {t("worlds.fix")}
            </Button>
          }
        >
          <Button tone="soft" icon="play" tip={game() ? t("worlds.alreadyRunning") : t("shell.cmdPlay", { name: cleanName(w().name) })} disabled={!!game()} onClick={() => playWorld(w())} />
        </Show>
        <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={() => worldMenu(w())} />
      </div>
      <Show when={task()}>
        {(x) => (
          <div class="wl-busy">
            <span class="muted truncate">{tx(x().stage) || tx(x().title)}</span>
            <Progress value={x().progress} />
          </div>
        )}
      </Show>
    </article>
  );
}

/** Deleted worlds that still have a backup. */
function Lost(props: { ids: string[]; known: WorldInfo[] }) {
  const [found, setFound] = createSignal<WorldBackup[]>([]);
  createEffect(() => {
    const here = new Set(props.known.map((w) => `${w.instance}/${w.folder}`.toLowerCase()));
    const ids = props.ids;
    void Promise.all(ids.map((instance) => call("worlds.backups", { instance }).catch(() => [] as WorldBackup[]))).then((lists) => {
      const newest = new Map<string, WorldBackup>();
      for (const b of lists.flat()) {
        const k = `${b.instance}/${b.world}`.toLowerCase();
        if (!here.has(k) && !newest.has(k)) newest.set(k, b);
      }
      setFound([...newest.values()]);
    });
  });
  const show = () =>
    openDialog((close) => (
      <Dialog open title={t("worlds.lostTitle")} onClose={close}>
        <div class="col">
          <p class="soft">{t("worlds.lostBody")}</p>
          <div class="list">
            <For each={found()}>
              {(b) => (
                <div class="list-row">
                  <Icon name="archive-restore" class="muted" />
                  <span class="grow">
                    <b class="truncate" style={{ display: "block" }}>
                      {cleanName(b.name)}
                    </b>
                    <span class="muted wl-small">
                      {instanceById(b.instance)?.name} · {ago(b.createdAt)} · {bytes(b.size)}
                    </span>
                  </span>
                  <Button size="s" tone="soft" onClick={async () => (await restore(b), close())}>
                    {t("worlds.bringBack")}
                  </Button>
                </div>
              )}
            </For>
          </div>
        </div>
      </Dialog>
    ));
  return (
    <Show when={found().length}>
      <button type="button" class="wl-lost" onClick={show}>
        <Icon name="archive-restore" size={17} />
        {t("worlds.lost", { count: found().length })}
      </button>
    </Show>
  );
}
