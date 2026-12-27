// The page of one world.
import { createMemo, lazy, Match, Show, Suspense, Switch } from "solid-js";
import { ago, bytes, dateTime, num, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { back, canBack, navigate, segments } from "../../lib/router";
import { gameOf, instanceById } from "../../lib/state";
import { useCommands } from "../../shell/CommandPalette";
import { stop } from "../../shell/actions";
import { defaultBlock, InstanceIcon } from "../../ui/art";
import { Landscape } from "../../ui/landscape";
import { Button, Callout, Empty, ErrorNote, Icon, type IconName, MenuButton, Skeleton, Tabs, toast } from "../../ui/kit";
import type { WorldDetails, WorldInfo } from "../../api/types";
import { copyText } from "../../lib/files";
import { backupWorld, playWorld, worldMenu } from "./actions";
import { cleanName, dimensionName, measure, sizeOf, WorldIcon, worldPath } from "./shared";
import "./world.css";

const Overview = lazy(() => import("./Overview"));
const Players = lazy(() => import("./Players"));
const WorldMap = lazy(() => import("./WorldMap"));
const Packs = lazy(() => import("./Packs"));
const Backups = lazy(() => import("./Backups"));
const Health = lazy(() => import("./Health"));
const Data = lazy(() => import("./Data"));

const TABS = ["overview", "players", "map", "packs", "backups", "health", "data"] as const;
type Tab = (typeof TABS)[number];
const ICONS: Record<Tab, IconName> = { overview: "layout-dashboard", players: "users", map: "map", packs: "package", backups: "history", health: "heart-pulse", data: "braces" };

export interface TabProps {
  world: WorldInfo;
  details: WorldDetails;
  refresh: () => Promise<void>;
}

export default function World(props: { instance: string; folder: string }) {
  const mine = (e: { type: string; instance?: string | null }) => e.type === "worldsChanged" && e.instance === props.instance;
  const list = useQuery("worlds.list", () => ({ instance: props.instance }), { on: mine });
  const world = createMemo(() => list()?.find((w) => w.folder === props.folder));
  const details = useQuery("worlds.get", () => (world() && !world()!.problem ? { instance: props.instance, world: props.folder } : undefined), { on: mine });
  const inst = () => instanceById(props.instance);
  const usable = (): readonly Tab[] => (world()?.problem ? ["health", "backups"] : TABS);
  const tab = (): Tab => {
    const want = segments()[3] as Tab;
    return usable().includes(want) ? want : usable()[0]!;
  };
  const go = (v: Tab) => navigate(worldPath({ instance: props.instance, folder: props.folder }, v === "overview" ? "" : v), { replace: true });
  const refresh = async () => void (await Promise.all([list.refetch(), details.refetch()]));
  useCommands(() => {
    const w = world();
    if (!w) return [];
    const group = cleanName(w.name);
    return [
      { id: "world:backup", title: t("worlds.backUp"), group, icon: "archive", run: () => backupWorld(w) },
      ...usable().map((v) => ({ id: `world:${v}`, title: t(`worlds.tab_${v}`), group, icon: ICONS[v], run: () => go(v) })),
    ];
  });
  const block = () => (inst()?.look?.icon?.startsWith("block:") ? inst()!.look!.icon!.slice(6) : defaultBlock(props.instance));
  const night = () => document.documentElement.dataset.mode === "dark";
  const copySeed = async () => {
    await copyText(details()!.seed!);
    toast({ tone: "ok", title: t("worlds.seedCopied") });
  };

  return (
    <div class="page">
      <Show
        when={world()}
        fallback={
          <Show when={list() || list.error()} fallback={<Skeleton h="230px" r="var(--p-radius-l)" />}>
            <Show when={!list.error()} fallback={<ErrorNote error={list.error()} retry={list.refetch} />}>
              <Empty icon="globe" title={t("worlds.goneTitle")} actions={<Button tone="primary" onClick={() => navigate("/worlds")}>{t("worlds.title")}</Button>}>
                {t("worlds.goneBody")}
              </Empty>
            </Show>
          </Show>
        }
      >
        {(w) => {
          measure(w());
          return (
            <>
              <section class="wd-hero" data-part="world-hero" data-small={tab() === "overview" ? undefined : ""}>
                <Landscape class="wd-art" seed={details()?.seed ?? w().folder} block={block()} night={night()} />
                <Button class="wd-back" icon="arrow-left" size="s" onClick={() => (canBack() ? back() : navigate("/worlds"))}>
                  {t("common.back")}
                </Button>
                <div class="wd-inner">
                  <WorldIcon world={w()} size={tab() === "overview" ? 92 : 60} />
                  <div class="grow">
                    <h1 class="truncate">{cleanName(w().name)}</h1>
                    <div class="wd-meta">
                      <Show when={inst()}>
                        {(i) => (
                          <button type="button" onClick={() => navigate(`/instance/${encodeURIComponent(i().id)}`)}>
                            <InstanceIcon instance={i()} size={18} />
                            {i().name}
                          </button>
                        )}
                      </Show>
                      <Show when={!w().problem}>
                        <span>
                          <Icon name="box" size={15} />
                          {w().version ?? t("worlds.oldVersion")}
                        </span>
                      </Show>
                      <span title={w().lastPlayed ? dateTime(w().lastPlayed!) : undefined}>
                        <Icon name="clock" size={15} />
                        {w().lastPlayed ? ago(w().lastPlayed) : t("worlds.neverPlayed")}
                      </span>
                      <Show when={sizeOf(w()) !== undefined}>
                        <span>
                          <Icon name="hard-drive" size={15} />
                          {bytes(sizeOf(w())!)}
                        </span>
                      </Show>
                    </div>
                  </div>
                  <div class="row gap-s">
                    <Button size="l" icon="archive" tip={t("worlds.backUp")} disabled={w().open} onClick={() => backupWorld(w())} />
                    <MenuButton size="l" icon="ellipsis" tip={t("common.more")} items={() => worldMenu(w(), { open: false })} />
                    <Show when={!w().problem}>
                      <Show
                        when={gameOf(w().instance)}
                        fallback={
                          <Button class="wd-play" size="l" tone="primary" icon="play" onClick={() => playWorld(w())}>
                            {t("common.play")}
                          </Button>
                        }
                      >
                        <Button class="wd-play" size="l" icon="circle-stop" onClick={() => stop(w().instance)}>
                          {t("common.stop")}
                        </Button>
                      </Show>
                    </Show>
                  </div>
                </div>
              </section>

              <Show when={tab() === "overview" && details()}>
                {(d) => (
                  <div class="wd-facts">
                    <Fact icon="leaf" label={t("worlds.seed")} value={d().seed ?? t("common.unknown")} mono action={d().seed ? { icon: "copy", tip: t("worlds.copySeed"), run: copySeed } : undefined} />
                    <Show when={d().spawn}>
                      {(s) => (
                        <Fact
                          icon="map-pin"
                          label={t("worlds.spawn")}
                          value={`${s().x}, ${s().y}, ${s().z}${s().dimension === "minecraft:overworld" ? "" : ` · ${dimensionName(s().dimension)}`}`}
                          action={{ icon: "map", tip: t("worlds.showOnMap"), run: () => go("map") }}
                        />
                      )}
                    </Show>
                    <Fact icon={isNight(d().dayTime) ? "moon" : "sun"} label={t("worlds.dayN", { n: num(Math.floor((d().dayTime ?? 0) / 24000) + 1) })} value={clock(d().dayTime)} />
                    <Fact icon={d().thundering ? "zap" : d().raining ? "droplet" : "sun"} label={t("worlds.weather")} value={t(`worlds.weather_${d().thundering ? "thunder" : d().raining ? "rain" : "clear"}`)} />
                    <Fact icon="users" label={t("worlds.tab_players")} value={num(d().players.length)} action={{ icon: "arrow-right", tip: t("worlds.tab_players"), run: () => go("players") }} />
                  </div>
                )}
              </Show>

              <Tabs value={tab()} label={cleanName(w().name)} onChange={go} tabs={usable().map((v) => ({ value: v, label: t(`worlds.tab_${v}`), icon: ICONS[v] }))} />
              <div class="wd-body">
                <Show when={w().open}>
                  <Callout tone="info" icon="lock" title={t("worlds.lockedTitle")}>
                    {t("worlds.lockedBody")}
                  </Callout>
                </Show>
                <Suspense fallback={<Skeleton h="320px" r="var(--p-radius-l)" />}>
                  <Switch>
                    <Match when={tab() === "health"}>
                      <Health world={w()} />
                    </Match>
                    <Match when={tab() === "backups"}>
                      <Backups world={w()} />
                    </Match>
                    <Match when={details.error() && !details()}>
                      <ErrorNote error={details.error()} retry={details.refetch} />
                    </Match>
                    <Match when={!details()}>
                      <Skeleton h="320px" r="var(--p-radius-l)" />
                    </Match>
                    <Match when={tab() === "overview"}>
                      <Overview world={w()} details={details()!} refresh={refresh} />
                    </Match>
                    <Match when={tab() === "players"}>
                      <Players world={w()} details={details()!} refresh={refresh} />
                    </Match>
                    <Match when={tab() === "map"}>
                      <WorldMap world={w()} details={details()!} refresh={refresh} />
                    </Match>
                    <Match when={tab() === "packs"}>
                      <Packs world={w()} details={details()!} refresh={refresh} />
                    </Match>
                    <Match when={tab() === "data"}>
                      <Data world={w()} details={details()!} refresh={refresh} />
                    </Match>
                  </Switch>
                </Suspense>
              </div>
            </>
          );
        }}
      </Show>
    </div>
  );
}

/** The sun rises at 0, which players know as six in the morning. */
export function clock(ticks: number | null | undefined): string {
  const minutes = Math.floor(((((ticks ?? 0) + 6000) % 24000) / 1000) * 60);
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}
export const isNight = (ticks: number | null | undefined) => (ticks ?? 0) % 24000 >= 13000 && (ticks ?? 0) % 24000 < 23000;

const Fact = (props: { icon: IconName; label: string; value: string; mono?: boolean; action?: { icon: IconName; tip: string; run: () => unknown } }) => (
  <div class="wd-fact">
    <Icon name={props.icon} size={18} />
    <div class="grow">
      <span class="muted wl-small">{props.label}</span>
      <b class="truncate selectable num">{props.value}</b>
    </div>
    <Show when={props.action}>{(a) => <Button tone="ghost" size="s" icon={a().icon} tip={a().tip} onClick={() => a().run()} />}</Show>
  </div>
);
