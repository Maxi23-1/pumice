import { createEffect, createMemo, createSignal, onCleanup, onMount, Show, Suspense } from "solid-js";
import { Dynamic } from "solid-js/web";
import { call } from "../../api/client";
import type { Instance } from "../../api/types";
import { ago, bytes, duration, num, t, tx } from "../../lib/i18n";
import { navigate, segments } from "../../lib/router";
import { gameOf, instanceById, instancesLoaded, look, samples, taskFor } from "../../lib/state";
import { coverMenu, instanceMenu } from "../../shell/actions";
import { useCommands } from "../../shell/CommandPalette";
import { changeCover, changeIcon } from "../../shell/looks";
import { editionName } from "../../shell/loaders";
import { variablesOf } from "../../theme/apply";
import { InstanceIcon } from "../../ui/art";
import { Spark } from "../../ui/charts";
import { LoaderIcon } from "../../ui/loader-icon";
import { Button, Empty, Icon, MenuButton, openMenu, Progress, Skeleton, Tabs, tooltip } from "../../ui/kit";
import { Cover } from "../../ui/landscape";
import { AskHost } from "./ask";
import { VersionsHost } from "./content/Versions";
import { createInstData, InstProvider, type InstData } from "./data";
import { PlayButton, useElapsed } from "./PlayButton";
import { tabOf, tabsOf } from "./rust/tabs";
import "./instance.css";

export default function InstancePage() {
  // While an instance is being deleted the page is still here for a moment: keep the last one.
  const inst = createMemo<Instance | undefined>((prev) => {
    const id = segments()[0] === "instance" ? segments()[1] : prev?.id;
    return instanceById(id) ?? (prev?.id === id && segments()[0] !== "instance" ? prev : undefined);
  });
  return (
    <Show
      when={instancesLoaded()}
      fallback={
        <div class="page">
          <Skeleton h="210px" r="18px" />
        </div>
      }
    >
      <Show
        when={inst()?.id}
        keyed
        fallback={
          <div class="page">
            <Empty icon="box" title={t("instance.gone")} actions={<Button tone="primary" onClick={() => navigate("/")}>{t("instance.goHome")}</Button>}>
              {t("instance.goneBody")}
            </Empty>
          </div>
        }
      >
        {(id) => <Frame first={instanceById(id)!} inst={inst} />}
      </Show>
    </Show>
  );
}

function Frame(props: { first: Instance; inst: () => Instance | undefined }) {
  let last = props.first;
  const inst = createMemo(() => (last = props.inst() ?? last));
  const d = createInstData(inst);
  const tab = createMemo(() => tabOf(d, segments()[2]));
  const [stuck, setStuck] = createSignal(false);
  let sentinel!: HTMLDivElement;
  onMount(() => {
    const io = new IntersectionObserver(([e]) => setStuck(!e!.isIntersecting && e!.boundingClientRect.top < 200));
    io.observe(sentinel);
    onCleanup(() => io.disconnect());
  });
  // The colour of the instance replaces only the accent of the theme.
  const accent = createMemo(() => {
    const color = inst().look?.color;
    if (!color) return undefined;
    const vars = variablesOf({ ...look(), accent: color });
    return Object.fromEntries(Object.entries(vars).filter(([k]) => k.startsWith("--p-accent") || k.startsWith("--b-accent")));
  });
  const counts = useCounts(d);
  useCommands(() => tabsOf(d).map((x) => ({ id: `inst:${x.id}`, title: `${inst().name}: ${t(`instance.tab_${x.id}`)}`, group: t("shell.goTo"), icon: x.icon, run: () => navigate(d.at(x.id)) })));
  return (
    <InstProvider value={d}>
      <div class="page ins" data-tab={tab().id} data-part="instance" style={accent()}>
        <Hero d={d} small={tab().id !== "overview"} />
        <div ref={sentinel} />
        <div class="ins-bar" data-stuck={stuck() ? "" : undefined}>
          <Tabs
            label={t("instance.tabs")}
            value={tab().id}
            onChange={(id) => navigate(d.at(id === "overview" ? "" : id))}
            tabs={tabsOf(d).map((x) => ({
              value: x.id,
              label: t(`instance.tab_${x.id}`),
              icon: x.icon,
              badge: (
                <Show when={counts()[x.id]}>
                  {(n) => (
                    <span class="ins-count" data-tone={x.tone ?? "accent"}>
                      {num(n())}
                    </span>
                  )}
                </Show>
              ),
            }))}
          />
          <div class="ins-bar-end" aria-hidden={!stuck()} inert={!stuck()}>
            <InstanceIcon instance={inst()} size={26} />
            <PlayButton d={d} size="s" />
          </div>
        </div>
        <Suspense fallback={<TabSkeleton />}>
          <Dynamic component={tab().component} />
        </Suspense>
      </div>
      <AskHost />
      <VersionsHost />
    </InstProvider>
  );
}

/** The numbers on the tabs. Those of the last visit are there at once, also after a restart; the new ones replace them. */
function useCounts(d: InstData): () => Record<string, number> {
  const key = `pumice.counts.${d.id}`;
  let known: Record<string, number> = {};
  try {
    known = JSON.parse(localStorage.getItem(key) ?? "{}") as typeof known;
  } catch {
    /* storage can be unavailable */
  }
  const counts = createMemo(() => Object.fromEntries(tabsOf(d).map((x) => [x.id, x.badge?.(d) ?? known[x.id] ?? 0])));
  createEffect(() => {
    known = counts();
    try {
      localStorage.setItem(key, JSON.stringify(Object.fromEntries(Object.entries(known).filter(([, n]) => n))));
    } catch {
      /* storage can be unavailable */
    }
  });
  return counts;
}

const TabSkeleton = () => (
  <div class="col" style={{ "margin-top": "20px" }}>
    <Skeleton h="38px" w="60%" r="12px" />
    <Skeleton h="240px" r="18px" />
  </div>
);

function Hero(props: { d: InstData; small: boolean }) {
  const d = props.d;
  const i = d.inst;
  const work = () => taskFor(d.id);
  const menu = () => instanceMenu(i()).filter((e) => !(e && "label" in e && (e.label === t("common.open") || e.label === t("common.play") || e.label === t("common.stop"))));
  return (
    <>
      <section class="hero ins-hero" data-small={props.small ? "" : undefined} data-part="hero" onContextMenu={(e) => openMenu(e, coverMenu(i(), menu()))}>
        <Cover class="art" instance={i()} />
        <div class="inner">
          <button type="button" class="ins-icon" ref={(el) => tooltip(el, () => t("instance.changeLook"))} aria-label={t("instance.changeLook")} onClick={() => changeIcon(d.id)}>
            <InstanceIcon instance={i()} size={props.small ? 46 : 76} />
            <span>
              <Icon name="pencil" size={props.small ? 16 : 22} />
            </span>
          </button>
          <div class="grow">
            <NameField d={d} />
            <div class="meta">
              <button type="button" class="ins-kind" ref={(el) => tooltip(el, () => t("shell.changeVersion"))} onClick={() => navigate(d.at("settings/version"))}>
                <LoaderIcon name={i().game === "horizon" ? "horizon" : (i().loader?.kind ?? "vanilla")} size={16} plain />
                {editionName(i())} {i().mcVersion}
                <Icon name="chevron-down" size={14} />
              </button>
              <Show when={!props.small}>
                <span>
                  <Icon name="clock" size={16} />
                  {i().lastPlayed ? t("instance.lastPlayed", { when: ago(i().lastPlayed) }) : t("instance.neverPlayed")}
                </span>
                <Show when={i().playTimeSecs}>
                  <span>
                    <Icon name="timer" size={16} />
                    {t("instance.played", { time: duration(i().playTimeSecs!) })}
                  </span>
                </Show>
              </Show>
              <Show when={i().pack}>
                {(p) => (
                  <span>
                    <Icon name="package" size={16} />
                    {p().name} {p().version ?? ""}
                  </span>
                )}
              </Show>
              <Show when={i().group}>
                <span>
                  <Icon name="folder" size={16} />
                  {i().group}
                </span>
              </Show>
              <Show when={i().tags?.length}>
                <span>
                  <Icon name="tag" size={16} />
                  {i().tags!.join(", ")}
                </span>
              </Show>
            </div>
          </div>
          <Show when={!props.small}>
            <Button size="l" icon="image" class="ins-cover-btn" tip={t("shell.changeCover")} onClick={() => changeCover(d.id)} />
          </Show>
          <MenuButton size={props.small ? "m" : "l"} icon="ellipsis" tip={t("common.more")} items={menu} />
          <PlayButton d={d} size="l" />
        </div>
      </section>
      <Show when={work()}>
        {(w) => (
          <div class="ins-strip" role="status">
            <div class="row between gap-s">
              <b class="truncate">{tx(w().title)}</b>
              <span class="muted num">
                {w().unit === "bytes" && w().total ? `${bytes(w().done)} / ${bytes(w().total)}` : w().unit === "items" && w().total ? `${num(w().done)} / ${num(w().total)}` : ""}
                {w().bytesPerSec > 0 ? ` · ${bytes(w().bytesPerSec)}/s` : ""}
              </span>
            </div>
            <Progress value={w().progress} label={tx(w().title)} />
            <div class="row between gap-s">
              <span class="muted truncate">{tx(w().stage) || t("instance.preparing")}</span>
              <button type="button" class="ins-link" onClick={() => void call("tasks.cancel", { id: w().id })}>
                {t("common.cancel")}
              </button>
            </div>
          </div>
        )}
      </Show>
      <Live d={d} />
      <Show when={segments()[2] !== "logs" && !gameOf(d.id) && d.crash()}>
        {(c) => (
          <div class="callout ins-crash" data-tone="danger" role="alert">
            <Icon name="bug" />
            <div class="grow">
              <b>{t("instance.crashed", { when: ago(c().endedAt ?? c().startedAt) })}</b>
              <div class="soft">{t("instance.crashedBody")}</div>
            </div>
            <Button tone="primary" onClick={() => navigate(`${d.at("logs")}?crash=${encodeURIComponent(c().session ?? "")}`)}>
              {t("instance.seeWhat")}
            </Button>
            <Button tone="ghost" icon="x" tip={t("common.close")} onClick={d.dismissCrash} />
          </div>
        )}
      </Show>
    </>
  );
}

/** The name is its own editor: click, type, Enter. */
function NameField(props: { d: InstData }) {
  let el!: HTMLInputElement;
  const save = () => {
    const name = el.value.trim();
    if (!name || name === props.d.inst().name) return void (el.value = props.d.inst().name);
    void call("instances.update", { id: props.d.id, name });
  };
  return (
    <h1 class="ins-name" onClick={() => el.focus()}>
      <input
        ref={el}
        value={props.d.inst().name}
        aria-label={t("shell.name")}
        maxLength={64}
        spellcheck={false}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === "Enter") el.blur();
          if (e.key === "Escape") {
            el.value = props.d.inst().name;
            el.blur();
          }
        }}
      />
      <Icon name="pencil" size={15} />
    </h1>
  );
}

function Live(props: { d: InstData }) {
  const game = () => gameOf(props.d.id);
  return (
    <Show when={game()?.phase === "running" || game()?.phase === "starting" ? game()!.session : undefined} keyed>
      {(session) => {
        const list = () => samples(session);
        const now = () => list().at(-1);
        const secs = useElapsed(() => game()?.spawnedAt ?? game()?.startedAt);
        return (
          <div class="ins-strip ins-live" role="status">
            <div class="ins-live-main">
              <span class="dot" data-tone="ok" data-live="" />
              <div>
                <b>{t(game()?.phase === "running" ? "instance.running" : "instance.starting")}</b>
                <div class="muted num">{duration(secs())}</div>
              </div>
            </div>
            <Show when={now()} fallback={<span class="muted grow">{t("instance.waitingData")}</span>}>
              <div class="ins-meter">
                <Spark values={list().map((s) => s.rss)} height={34} />
                <span>
                  <span class="muted">{t("shell.memory")}</span> <b class="num">{bytes(now()!.rss)}</b>
                </span>
              </div>
              <div class="ins-meter">
                <Spark values={list().map((s) => s.cpu)} height={34} color="var(--p-info)" />
                <span>
                  <span class="muted">{t("shell.cpu")}</span> <b class="num">{num(now()!.cpu)}%</b>
                </span>
              </div>
            </Show>
            <Show when={segments()[2] !== "logs"}>
              <Button size="s" tone="ghost" icon="scroll-text" onClick={() => navigate(props.d.at("logs"))}>
                {t("instance.openLog")}
              </Button>
            </Show>
          </div>
        );
      }}
    </Show>
  );
}

