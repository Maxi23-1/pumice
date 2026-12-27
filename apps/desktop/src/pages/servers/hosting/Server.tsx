// The page of one server.
import { createEffect, createMemo, createSignal, lazy, Match, on, Show, Suspense, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { HostStatus, ServerView } from "../../../api/types";
import { num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, segments } from "../../../lib/router";
import { useCommands } from "../../../shell/CommandPalette";
import { Button, Empty, ErrorNote, Icon, type IconName, MenuButton, openMenu, Progress, Skeleton, Tabs, tooltip } from "../../../ui/kit";
import { Landscape } from "../../../ui/landscape";
import { LoaderIcon } from "../../../ui/loader-icon";
import { Crash } from "./Crash";
import { TakenOut } from "./mods";
import { NextSteps, Setup, WhatCame } from "./notes";
import { changeVersion } from "./version";
import {
  blockOf,
  clock,
  copyAddress,
  fileTask,
  HOME,
  HostIcon,
  isActive,
  isRunning,
  joinServer,
  memory,
  memoryOf,
  PowerButton,
  serverMenu,
  serverPath,
  softwareIcon,
  startServer,
  startTask,
  stateOf,
  stopServer,
  type Tab,
  TAB_ICON,
  TABS,
  takes,
  versionName,
} from "./shared";

const Console = lazy(() => import("./Console"));
const Players = lazy(() => import("./Players"));
const Settings = lazy(() => import("./Settings"));
const Content = lazy(() => import("./Content"));
const Backups = lazy(() => import("./Backups"));
const Friends = lazy(() => import("./Friends"));

export interface TabProps {
  server: ServerView;
  refresh: () => Promise<void>;
}

export default function Server(props: { id: string }) {
  const server = useQuery("hosting.get", () => ({ server: props.id }), { on: (e) => e.type === "hostingChanged" && e.server === props.id });
  const tab = (): Tab => (TABS.includes(segments()[3] as Tab) ? (segments()[3] as Tab) : "console");
  const go = (v: Tab) => navigate(serverPath(props.id, v), { replace: true });
  const label = (v: Tab) => t(v === "content" && server() && takes(server()!.software) === "both" ? "hosting.tab_both" : v === "content" && server() && takes(server()!.software) === "mods" ? "hosting.tab_mods" : `hosting.tab_${v}`);
  const [checking, setChecking] = createSignal(false);
  const gone = () => server.error()?.code === "not_found";
  useCommands(() => {
    const s = server();
    if (!s) return [];
    return [
      isActive(s)
        ? { id: "hosting:stop", title: t("hosting.cmdStop", { name: s.name }), group: s.name, icon: "circle-stop", run: () => stopServer(s) }
        : { id: "hosting:start", title: t("hosting.cmdStart", { name: s.name }), group: s.name, icon: "power", run: () => startServer(s) },
      ...TABS.map((v) => ({ id: `hosting:${v}`, title: label(v), group: s.name, icon: TAB_ICON[v], run: () => go(v) })),
    ];
  });
  // In a narrow window the row of tabs can be longer than the page.
  let page!: HTMLDivElement;
  createEffect(() => {
    if (tab() && server()) queueMicrotask(() => page.querySelector(".tabs > [aria-selected='true']")?.scrollIntoView({ block: "nearest", inline: "nearest" }));
  });
  return (
    <div class="hst hst-server" ref={page}>
      <Show
        when={!gone() && server()}
        fallback={
          <Switch fallback={<Skeleton h="190px" r="var(--p-radius-l)" />}>
            <Match when={gone()}>
              <Empty icon="server-off" title={t("hosting.goneTitle")} actions={<Button tone="primary" onClick={() => navigate(HOME)}>{t("hosting.title")}</Button>}>
                {t("hosting.goneBody")}
              </Empty>
            </Match>
            <Match when={server.error()}>{(e) => <ErrorNote error={e()} retry={server.refetch} />}</Match>
          </Switch>
        }
      >
        {(s) => (
          <>
            <Hero server={s()} />
            <Show when={isActive(s())}>
              <Facts server={s()} onPlayers={() => go("players")} onFriends={() => go("friends")} />
            </Show>
            <Tabs
              value={tab()}
              label={s().name}
              onChange={go}
              tabs={TABS.map((v) => ({
                value: v,
                label: label(v),
                icon: TAB_ICON[v],
                badge: v === "players" && s().status.players.length ? <span class="hst-count num">{num(s().status.players.length)}</span> : undefined,
              }))}
            />
            <div class="hst-body">
              <WhatCame server={s()} />
              <Show when={tab() === "console" || tab() === "content"}>
                <TakenOut server={s()} />
              </Show>
              <Show when={tab() === "console" && ((s().status.phase === "crashed" && s().status.failure) || checking())}>
                <Crash server={s()} onClose={checking() ? () => setChecking(false) : undefined} />
              </Show>
              <Show when={tab() === "console" && isRunning(s()) && !checking()}>
                <Button size="s" tone="ghost" icon="scan-search" style={{ "align-self": "flex-end" }} onClick={() => void setChecking(true)}>
                  {t("hosting.checkUp")}
                </Button>
              </Show>
              <Suspense fallback={<Skeleton h="320px" r="var(--p-radius-l)" />}>
                <Switch>
                  <Match when={tab() === "console" && s().status.phase === "not_installed"}>
                    <Setup server={s()} />
                  </Match>
                  <Match when={tab() === "console" && s().status.phase === "stopped" && !s().lastStarted && !fileTask(s().id)}>
                    <NextSteps server={s()} go={go} />
                  </Match>
                  <Match when={tab() === "console"}>
                    <Console server={s()} refresh={server.refetch} />
                  </Match>
                  <Match when={tab() === "players"}>
                    <Players server={s()} refresh={server.refetch} />
                  </Match>
                  <Match when={tab() === "settings"}>
                    <Settings server={s()} refresh={server.refetch} />
                  </Match>
                  <Match when={tab() === "content"}>
                    <Content server={s()} refresh={server.refetch} />
                  </Match>
                  <Match when={tab() === "backups"}>
                    <Backups server={s()} refresh={server.refetch} />
                  </Match>
                  <Match when={tab() === "friends"}>
                    <Friends target={{ server: s().id }} server={s()} />
                  </Match>
                </Switch>
              </Suspense>
            </div>
          </>
        )}
      </Show>
    </div>
  );
}

function Hero(props: { server: ServerView }) {
  const s = () => props.server;
  const state = createMemo(() => stateOf(s()));
  const work = () => fileTask(s().id) ?? startTask(s().id);
  const phase = () => s().status.phase;
  return (
    <section class="hst-hero" data-part="hosting-hero" onContextMenu={(e) => openMenu(e, serverMenu(s(), { open: false }))}>
      <Landscape class="hst-art" seed={s().id} block={blockOf(s())} night={!isActive(s())} />
      <Button class="hst-back" size="s" icon="arrow-left" onClick={() => navigate(HOME)}>
        {t("hosting.title")}
      </Button>
      <div class="hst-hero-in">
        <HostIcon server={s()} size={62} />
        <div class="grow">
          <h1 class="truncate">{s().name}</h1>
          <div class="hst-meta">
            <span>
              <span class="dot" data-tone={state().tone} data-live={state().live ? "" : undefined} />
              {state().text}
              <Show when={work()}>{(x) => <span class="hst-dim truncate">{tx(x().stage)}</span>}</Show>
              <Show when={!work() && isRunning(s()) && s().status.startedAt}>{(at) => <span class="hst-dim">{t("hosting.since", { time: clock(at()) })}</span>}</Show>
            </span>
            <button type="button" onClick={() => changeVersion(s())} ref={(el) => tooltip(el, () => t("hosting.changeTitle"))}>
              <LoaderIcon name={softwareIcon(s().software)} size={16} plain />
              {versionName(s())}
            </button>
            <Show when={!isActive(s())}>
              <span>
                <Icon name="memory-stick" size={15} />
                {memory(s().memoryMb)}
              </span>
            </Show>
          </div>
        </div>
        <div class="row gap-s">
          <Show when={isRunning(s())}>
            <Button icon="play" onClick={() => joinServer(s())}>
              {t("hosting.join")}
            </Button>
          </Show>
          <Show when={phase() !== "not_installed"}>
            <PowerButton class="hst-power" server={s()} />
          </Show>
          <MenuButton icon="ellipsis" tip={t("common.more")} items={() => serverMenu(s(), { open: false })} />
        </div>
      </div>
      <Show when={work()}>{(x) => <Progress value={x().progress} label={tx(x().title)} />}</Show>
    </section>
  );
}

/** Address, people, speed and memory. Speed and memory are measured when the server comes up and when asked. */
function Facts(props: { server: ServerView; onPlayers: () => void; onFriends: () => void }) {
  const s = () => props.server;
  const [m, setM] = createSignal<HostStatus>();
  const measure = async () => {
    const id = s().id;
    const read = (ask: boolean) => call("hosting.status", { server: id, measure: ask });
    // The server answers through its log, so what it says is in the second look. Two looks are also
    // what it takes to know how busy the processor is.
    setM(await read(true));
    await new Promise((r) => setTimeout(r, 900));
    setM(await read(false));
  };
  createEffect(
    on(
      createMemo(() => (isRunning(s()) ? s().status.startedAt : undefined)),
      (at) => {
        setM();
        if (at) void measure().catch(() => {});
      },
    ),
  );
  const address = () => s().status.publicAddress ?? s().status.lanAddress;
  const tps = () => m()?.ticks?.tps;
  const speed = () => (tps() == null ? "–" : t(tps()! >= 19 ? "hosting.speedGood" : tps()! >= 15 ? "hosting.speedOk" : "hosting.speedBad"));
  return (
    <div class="hst-facts" data-part="hosting-facts">
      <div class="hst-fact">
        <Icon name={s().status.publicAddress ? "globe" : "house"} />
        <span class="grow">
          <span class="muted">{t(s().status.publicAddress ? "hosting.addressEveryone" : "hosting.addressHome")}</span>
          <b class="truncate selectable">{address() ?? t("hosting.noNetwork")}</b>
        </span>
        <Show when={isRunning(s()) && address()}>{(a) => <Button size="s" tone="soft" icon="copy" tip={t("hosting.copyAddress")} onClick={() => copyAddress(a())} />}</Show>
        <Show when={!s().status.publicAddress}>
          <Button size="s" tone="ghost" icon="user-plus" tip={t("hosting.inviteFriends")} onClick={props.onFriends} />
        </Show>
      </div>
      <Fact icon="users" label={t("hosting.tab_players")} value={t("hosting.playersOf", { n: s().status.players.length, max: s().status.maxPlayers ?? 20 })} onClick={props.onPlayers} />
      <Fact
        icon="gauge"
        label={t("hosting.speed")}
        value={speed()}
        tip={tps() == null ? t("hosting.speedUnknown") : t("hosting.speedTip", { tps: num(tps()!, 1), ms: num(m()!.ticks!.mspt ?? 0, 1), cpu: num((m()!.cpu ?? 0) / 100, 1) })}
        onClick={isRunning(s()) ? measure : undefined}
      />
      <Fact icon="memory-stick" label={t("hosting.memory")} value={m()?.memory ? t("hosting.inUse", { size: memoryOf(m()!.memory!) }) : memory(s().memoryMb)} tip={t("hosting.memoryTip", { max: memory(s().memoryMb) })} />
    </div>
  );
}

function Fact(props: { icon: IconName; label: string; value: string; tip?: string; onClick?: () => unknown }) {
  const [busy, setBusy] = createSignal(false);
  const inner = () => (
    <>
      <Icon name={busy() ? "loader-circle" : props.icon} spin={busy()} />
      <span class="grow">
        <span class="muted">{props.label}</span>
        <b class="truncate num">{props.value}</b>
      </span>
    </>
  );
  return (
    <Show when={props.onClick} fallback={<div class="hst-fact" ref={(el) => tooltip(el, () => props.tip)}>{inner()}</div>}>
      <button
        type="button"
        class="hst-fact"
        ref={(el) => tooltip(el, () => props.tip)}
        onClick={async () => {
          const r = props.onClick!();
          if (!(r instanceof Promise)) return;
          setBusy(true);
          await r.catch(() => {}).finally(() => setBusy(false));
        }}
      >
        {inner()}
      </button>
    </Show>
  );
}
