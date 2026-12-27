// The list of servers as living cards: the land wakes up with the server.
import { createEffect, createMemo, createSignal, For, Match, on, Show, Switch } from "solid-js";
import { call } from "../../../api/client";
import type { ServerView } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { ago, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { Badge, Button, ErrorNote, Icon, MenuButton, openMenu, Progress, Skeleton, tooltip } from "../../../ui/kit";
import { Landscape } from "../../../ui/landscape";
import { createServer } from "./create";
import { shareWorld, WorldShared } from "./Lan";
import { blockOf, clock, copyAddress, Face, fileTask, HostIcon, isActive, isRunning, memory, memoryOf, PowerButton, serverMenu, serverPath, startTask, stateOf, versionName, worldTunnels } from "./shared";

export function HostList() {
  const list = useQuery("hosting.list", undefined, { on: ["hostingChanged"] });
  // Answers are new objects each time; cards are keyed by id so that they stay in place.
  const ids = createMemo(() => list()?.map((s) => s.id), undefined, { equals: (a, b) => a?.join("\n") === b?.join("\n") });
  return (
    <div class="hst" data-part="hosting">
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show
        when={ids()}
        fallback={
          <Show when={!list.error()}>
            <div class="hst-grid">
              <For each={[1, 2]}>{() => <Skeleton h="248px" r="var(--p-radius-l)" />}</For>
            </div>
          </Show>
        }
      >
        <Show when={ids()!.length} fallback={<Welcome />}>
          <div class="hst-tools">
            <Button icon="globe" onClick={() => createServer("world")}>
              {t("hosting.playWorld")}
            </Button>
            <Button tone="primary" icon="plus" onClick={() => createServer()}>
              {t("hosting.create")}
            </Button>
          </div>
          <div class="hst-grid">
            <For each={ids()}>
              {(id) => {
                const server = createMemo((old: ServerView | undefined) => list()?.find((s) => s.id === id) ?? old, undefined);
                return <Show when={server()}>{(s) => <Card server={s()} />}</Show>;
              }}
            </For>
          </div>
        </Show>
        <OpenWorld />
        <Companies />
      </Show>
    </div>
  );
}

function Welcome() {
  return (
    <section class="hst-welcome" data-part="hosting-welcome">
      <Landscape class="hst-art" seed="your own server" block="meadow" night={document.documentElement.dataset.mode === "dark"} />
      <div class="hst-welcome-text">
        <h2>{t("hosting.welcomeTitle")}</h2>
        <p>{t("hosting.welcomeBody")}</p>
        <div class="row wrap">
          <Button size="l" tone="primary" icon="plus" onClick={() => createServer()}>
            {t("hosting.create")}
          </Button>
          <Button size="l" icon="globe" onClick={() => createServer("world")}>
            {t("hosting.playWorld")}
          </Button>
        </div>
      </div>
    </section>
  );
}

function Card(props: { server: ServerView }) {
  const s = () => props.server;
  const st = () => s().status;
  const state = createMemo(() => stateOf(s()));
  const task = () => fileTask(s().id);
  // Memory in use is only measured when somebody asks, so the card asks once for every start.
  const [used, setUsed] = createSignal<number>();
  createEffect(
    on(
      createMemo(() => (isRunning(s()) ? st().startedAt : undefined)),
      (at) => {
        setUsed();
        if (at) call("hosting.status", { server: s().id }).then((x) => setUsed(x.memory ?? undefined), () => {});
      },
    ),
  );
  const address = () => st().publicAddress ?? st().lanAddress;
  const line = () => {
    if (st().phase === "crashed") return tx(st().failure?.reason);
    if (st().phase === "running" && st().startedAt) return t("hosting.openSince", { time: clock(st().startedAt!) });
    if (st().phase === "stopped") return s().lastStarted ? t("hosting.lastStarted", { when: ago(s().lastStarted) }) : t("hosting.neverStarted");
    if (st().phase === "starting") return startTask(s().id)?.progress != null ? tx(startTask(s().id)!.stage) : t(s().startups?.length ? "hosting.startingSoon" : "hosting.startingFirst");
    if (st().phase === "not_installed" && !task()) return t("hosting.notInstalledHint");
    return tx(task()?.stage);
  };
  return (
    <article class="hst-card" data-part="hosting-card" data-phase={st().phase} onContextMenu={(e) => openMenu(e, serverMenu(s()))}>
      <button type="button" class="hst-open" aria-label={s().name} onClick={() => navigate(serverPath(s().id))} />
      <div class="hst-scene" aria-hidden="true">
        <Landscape seed={s().id} block={blockOf(s())} night={!isActive(s())} />
      </div>
      <span class="hst-state" data-tone={state().tone}>
        <span class="dot" data-tone={state().tone} data-live={state().live ? "" : undefined} />
        {state().text}
      </span>
      <div class="hst-card-body">
        <div class="hst-card-icon">
          <HostIcon server={s()} size={58} />
        </div>
        <div class="hst-card-name">
          <b class="truncate">{s().name}</b>
          <span class="muted truncate">{versionName(s())}</span>
        </div>
        <p class="hst-card-line clamp-2" data-tone={st().phase === "crashed" ? "danger" : undefined}>
          {line()}
        </p>
        <Show when={isActive(s())}>
          <div class="hst-card-people">
            <Show when={st().players.length} fallback={<span class="muted">{t("hosting.nobody")}</span>}>
              <span class="hst-faces">
                <For each={st().players.slice(0, 6)}>
                  {(p) => (
                    <span ref={(el) => tooltip(el, () => p.name)}>
                      <Face name={p.name} uuid={p.uuid} size={26} />
                    </span>
                  )}
                </For>
              </span>
              <span class="num">{t("hosting.playersOf", { n: st().players.length, max: st().maxPlayers ?? 20 })}</span>
            </Show>
          </div>
        </Show>
        <div class="hst-card-foot">
          <span class="hst-mem num" ref={(el) => tooltip(el, () => (used() ? t("hosting.memoryUsed", { used: memoryOf(used()!), max: memory(s().memoryMb) }) : t("hosting.memoryLimit", { max: memory(s().memoryMb) })))}>
            <Icon name="memory-stick" size={16} />
            {used() ? memoryOf(used()!) : memory(s().memoryMb)}
          </span>
          <span class="grow" />
          <Show when={isRunning(s()) && address()}>
            {(a) => (
              <Button size="s" tone="soft" icon={st().publicAddress ? "globe" : "copy"} tip={t("hosting.copyTip", { address: a() })} onClick={() => copyAddress(a())}>
                {t("hosting.copyAddress")}
              </Button>
            )}
          </Show>
          <Switch fallback={<PowerButton size="s" server={s()} />}>
            <Match when={st().phase === "not_installed"}>
              <Show when={!task()}>
                <Button size="s" tone="primary" icon="wrench" onClick={async () => void (await call("hosting.changeVersion", { server: s().id }))}>
                  {t("hosting.finish")}
                </Button>
              </Show>
            </Match>
            <Match when={st().phase === "crashed" && !st().restartAt}>
              <Button size="s" tone="primary" icon="life-buoy" onClick={() => navigate(serverPath(s().id))}>
                {t("hosting.seeWhy")}
              </Button>
            </Match>
          </Switch>
          <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => serverMenu(s())} />
        </div>
      </div>
      <Show when={task() ?? startTask(s().id)}>{(x) => <Progress value={x().progress} label={tx(x().title)} />}</Show>
    </article>
  );
}

/** Sharing a world that is already open in the game, without making a server. */
function OpenWorld() {
  return (
    <section class="section">
      <header>
        <h2>{t("hosting.lanTitle")}</h2>
      </header>
      <For each={worldTunnels()}>{(x) => <WorldShared tunnel={x} />}</For>
      <div class="card hst-lan">
        <Icon name="gamepad-2" size={26} />
        <p class="grow">{t("hosting.lanBody")}</p>
        <Button icon="radar" onClick={() => shareWorld()}>
          {t("hosting.lanFind")}
        </Button>
      </div>
    </section>
  );
}

function Companies() {
  const hosts = useQuery("hosting.externalHosts");
  return (
    <Show when={hosts()?.length}>
      <section class="section">
        <header class="hst-head">
          <h2>{t("hosting.companies")}</h2>
          <p class="muted">{t("hosting.companiesHint")}</p>
        </header>
        <div class="hst-hosts">
          <For each={hosts()}>
            {(h) => (
              <article class="card hst-host">
                <div class="row between">
                  <b>{h.name}</b>
                  <Badge tone={h.free ? "ok" : undefined}>{t(h.free ? "hosting.free" : "hosting.paid")}</Badge>
                </div>
                <p>{tx(h.about)}</p>
                <ul>
                  <For each={h.notes}>{(n) => <li>{tx(n)}</li>}</For>
                </ul>
                <Button size="s" iconEnd="external-link" onClick={() => openExternal(h.url)}>
                  {t("hosting.website")}
                </Button>
              </article>
            )}
          </For>
        </div>
      </section>
    </Show>
  );
}
