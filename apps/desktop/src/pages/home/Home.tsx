import { createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { assetUrl, callRaw } from "../../api/client";
import type { Instance } from "../../api/types";
import { ago, duration, t, tx } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { gameOf, instances, instancesLoaded, setUi, taskFor, ui } from "../../lib/state";
import { instanceMenu, play, stop, type Target } from "../../shell/actions";
import { openCreate } from "../../shell/create";
import { loaderName } from "../../shell/loaders";
import { defaultBlock, InstanceIcon } from "../../ui/art";
import { Landscape } from "../../ui/landscape";
import { Badge, Button, Empty, Icon, MenuButton, openMenu, Progress, SearchField, Segmented, Select } from "../../ui/kit";
import "./home.css";

const at = (i: Instance) => `/instance/${encodeURIComponent(i.id)}`;
const blockOf = (i: Instance) => (i.look?.icon?.startsWith("block:") ? i.look.icon.slice(6) : defaultBlock(i.id));
const night = () => document.documentElement.dataset.mode === "dark";

export default function Home() {
  return (
    <div class="page">
      <Show when={instancesLoaded() && !instances().length} fallback={<For each={ui().home.sections}>{(s) => <Section id={s} />}</For>}>
        <Welcome />
      </Show>
    </div>
  );
}

function Section(props: { id: string }) {
  return (
    <Switch>
      <Match when={props.id === "hero"}>
        <Hero />
      </Match>
      <Match when={props.id === "jump"}>
        <JumpBackIn />
      </Match>
      <Match when={props.id === "library"}>
        <Library />
      </Match>
    </Switch>
  );
}

function Welcome() {
  return (
    <div class="hero" style={{ "min-height": "min(64vh, 560px)" }}>
      <Landscape class="art" seed="welcome" block="meadow" night={night()} />
      <div class="inner">
        <div class="grow">
          <h1>{t("home.welcomeTitle")}</h1>
          <p class="meta">{t("home.welcomeBody")}</p>
          <div class="row wrap" style={{ "margin-top": "18px" }}>
            <Button tone="primary" size="l" icon="plus" onClick={() => openCreate()}>
              {t("shell.newInstance")}
            </Button>
            <Button size="l" icon="compass" onClick={() => navigate("/discover?kind=modpack")}>
              {t("home.browse")}
            </Button>
            <Button size="l" icon="folder-input" onClick={() => openCreate("import")}>
              {t("common.import")}
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/** The instance somebody most likely wants: running, else last played, else newest. */
function Hero() {
  const inst = createMemo(() => instances().find((i) => gameOf(i.id)) ?? instances()[0]);
  return (
    <Show when={inst()}>
      {(i) => {
        const game = () => gameOf(i().id);
        const task = () => taskFor(i().id);
        const banner = () => (i().look?.banner?.startsWith("file:") ? assetUrl(`/instance/${encodeURIComponent(i().id)}/${i().look!.banner!.slice(5)}`) : undefined);
        return (
          <section class="hero" data-part="hero" onContextMenu={(e) => openMenu(e, instanceMenu(i()))}>
            <Show when={banner()} fallback={<Landscape class="art" seed={i().id} block={blockOf(i())} night={night()} />}>
              {(b) => <img class="art" src={b()} alt="" />}
            </Show>
            <div class="inner">
              <InstanceIcon instance={i()} size={76} />
              <div class="grow">
                <h1 class="truncate">{i().name}</h1>
                <div class="meta">
                  <span>
                    <Icon name="box" size={16} />
                    {loaderName(i().loader?.kind)} {i().mcVersion}
                  </span>
                  <span>
                    <Icon name="clock" size={16} />
                    {i().lastPlayed ? t("home.lastPlayed", { when: ago(i().lastPlayed) }) : t("home.neverPlayed")}
                  </span>
                  <Show when={i().playTimeSecs}>
                    <span>
                      <Icon name="timer" size={16} />
                      {t("home.played", { time: duration(i().playTimeSecs ?? 0) })}
                    </span>
                  </Show>
                </div>
              </div>
              <Button size="l" icon="sliders-horizontal" tip={t("common.open")} onClick={() => navigate(at(i()))} />
              <Show
                when={game()}
                fallback={
                  <Button class="play" tone="primary" size="l" icon="play" busy={!!task()} onClick={() => play(i().id)}>
                    {task() ? tx(task()!.stage) || t("home.preparing") : t("common.play")}
                  </Button>
                }
              >
                <Button class="play" size="l" icon="circle-stop" onClick={() => stop(i().id)}>
                  {game()!.phase === "running" ? t("common.stop") : t("shell.loadingGame")}
                </Button>
              </Show>
            </div>
            <Show when={task()}>
              <Progress value={task()!.progress} />
            </Show>
          </section>
        );
      }}
    </Show>
  );
}

interface Recent {
  kind: "world" | "server";
  instance: string;
  /** World folder or server address. */
  target: string;
  name: string;
  lastPlayed: number;
  icon?: string | null;
}

/** Worlds and servers played lately, one click away. */
function JumpBackIn() {
  const [items, setItems] = createSignal<Recent[]>([]);
  void callRaw("stats.recentTargets", { limit: 6 })
    .then((r) => setItems(r as Recent[]))
    .catch(() => setItems([]));
  const target = (r: Recent): Target => (r.kind === "world" ? { type: "world", folder: r.target } : { type: "server", address: r.target });
  return (
    <Show when={items().length}>
      <section class="section">
        <header>
          <h2>{t("home.jump")}</h2>
        </header>
        <div class="jump">
          <For each={items()}>
            {(r) => {
              const inst = () => instances().find((i) => i.id === r.instance);
              return (
                <Show when={inst()}>
                  <button type="button" class="jump-item" onClick={() => play(r.instance, target(r))}>
                    <Show
                      when={r.icon}
                      fallback={
                        <span class="tile-icon" style={{ width: "40px", height: "40px", display: "grid", "place-items": "center", color: "var(--p-accent-text)", background: "var(--p-accent-soft)" }}>
                          <Icon name={r.kind === "world" ? "globe" : "server"} />
                        </span>
                      }
                    >
                      <img class="tile-icon pixelated" src={assetUrl(r.icon!)} width={40} height={40} alt="" />
                    </Show>
                    <span class="grow">
                      <b class="truncate">{r.name}</b>
                      <span class="muted truncate" style={{ display: "block", "font-size": "var(--p-text-s)" }}>
                        {inst()!.name} · {ago(r.lastPlayed)}
                      </span>
                    </span>
                    <Icon name="play" class="go" />
                  </button>
                </Show>
              );
            }}
          </For>
        </div>
      </section>
    </Show>
  );
}

function Library() {
  const [filter, setFilter] = createSignal("");
  const home = () => ui().home;
  const shown = createMemo(() => {
    const f = filter().trim().toLowerCase();
    const list = instances().filter((i) => !f || `${i.name} ${i.mcVersion} ${loaderName(i.loader?.kind)} ${(i.tags ?? []).join(" ")} ${i.group ?? ""}`.toLowerCase().includes(f));
    const by = home().sort;
    return [...list].sort((a, b) =>
      by === "name" ? a.name.localeCompare(b.name) : by === "created" ? b.createdAt - a.createdAt : by === "time" ? (b.playTimeSecs ?? 0) - (a.playTimeSecs ?? 0) : (b.lastPlayed ?? b.createdAt) - (a.lastPlayed ?? a.createdAt),
    );
  });
  const groups = createMemo(() => {
    const by = home().group;
    if (by === "none") return [{ name: "", items: shown() }];
    const map = new Map<string, Instance[]>();
    for (const i of shown()) {
      const k = by === "group" ? (i.group ?? t("home.ungrouped")) : by === "loader" ? loaderName(i.loader?.kind) : i.mcVersion;
      map.set(k, [...(map.get(k) ?? []), i]);
    }
    return [...map].map(([name, items]) => ({ name, items }));
  });
  const view = () => home().view;
  return (
    <section class="section">
      <div class="lib-tools">
        <h2>{t("home.library")}</h2>
        <Show when={instances().length > 5}>
          <SearchField size="s" value={filter()} onInput={setFilter} placeholder={t("home.filter")} fieldStyle={{ width: "200px" }} />
        </Show>
        <Select
          size="s"
          icon="arrow-down-up"
          label={t("home.sort")}
          value={home().sort}
          onChange={(sort) => setUi({ home: { sort } })}
          options={(["played", "name", "created", "time"] as const).map((v) => ({ value: v, label: t(`home.sort_${v}`) }))}
        />
        <Select
          size="s"
          icon="list-tree"
          label={t("home.group")}
          value={home().group}
          onChange={(group) => setUi({ home: { group } })}
          options={(["none", "group", "loader", "version"] as const).map((v) => ({ value: v, label: t(`home.group_${v}`) }))}
        />
        <Segmented
          label={t("home.view")}
          value={view()}
          onChange={(v) => setUi({ home: { view: v } })}
          options={[
            { value: "grid", label: "", icon: "layout-grid" },
            { value: "list", label: "", icon: "list" },
            { value: "covers", label: "", icon: "images" },
          ]}
        />
        <Button size="s" tone="soft" icon="plus" onClick={() => openCreate()}>
          {t("home.new")}
        </Button>
      </div>
      <For each={groups()} fallback={<Empty icon="search" title={t("common.noResults")} />}>
        {(g) => (
          <>
            <Show when={g.name}>
              <h3 class="lib-group">
                {g.name} · {g.items.length}
              </h3>
            </Show>
            <div class={view() === "grid" ? "lib-grid" : view() === "list" ? "list lib-list" : "lib-covers"}>
              <For each={g.items} fallback={<Empty icon="search" title={t("common.noResults")} />}>
                {(i) => <Card inst={i} view={view()} />}
              </For>
            </div>
          </>
        )}
      </For>
    </section>
  );
}

function Card(props: { inst: Instance; view: "grid" | "list" | "covers" }) {
  const i = () => props.inst;
  const game = () => gameOf(i().id);
  const task = () => taskFor(i().id);
  return (
    <div class="inst" data-part="instance-card" data-running={game() ? "" : undefined} data-busy={task() ? "" : undefined} onContextMenu={(e) => openMenu(e, instanceMenu(i()))}>
      <button type="button" class="open" aria-label={i().name} onClick={() => navigate(at(i()))} onDblClick={() => play(i().id)} />
      <Show
        when={props.view === "covers"}
        fallback={<InstanceIcon instance={i()} size={props.view === "list" ? 36 : 54} />}
      >
        <Landscape class="cover" seed={i().id} block={blockOf(i())} night={night()} />
        <span class="badge-icon">
          <InstanceIcon instance={i()} size={42} />
        </span>
      </Show>
      <div class="text">
        <b class="truncate">{i().name}</b>
        <span class="truncate" style={{ display: "block" }}>
          {loaderName(i().loader?.kind)} {i().mcVersion}
          <Show when={props.view !== "list" && i().state !== "ready" && !task()}> · {t(`home.state_${i().state}`)}</Show>
        </span>
      </div>
      <Show when={props.view === "list"}>
        <span class="col-meta">{ago(i().lastPlayed)}</span>
        <span class="col-meta num">{i().playTimeSecs ? duration(i().playTimeSecs!) : "—"}</span>
      </Show>
      <Show when={(i().tags ?? []).length && props.view === "list"}>
        <Badge>{i().tags![0]}</Badge>
      </Show>
      <div class="act btn-group">
        <Show
          when={game()}
          fallback={<Button tone="primary" icon="play" tip={t("shell.cmdPlay", { name: i().name })} busy={!!task()} onClick={() => play(i().id)} />}
        >
          <Button tone="danger" icon="circle-stop" tip={t("common.stop")} onClick={() => stop(i().id)} />
        </Show>
        <Show when={props.view === "list"}>
          <MenuButton tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => instanceMenu(i())} />
        </Show>
      </div>
      <Show when={task()}>
        <div class="bar-under">
          <Progress value={task()!.progress} />
        </div>
      </Show>
    </div>
  );
}
