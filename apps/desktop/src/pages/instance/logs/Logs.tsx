import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import type { SessionItem } from "../../../api/types";
import { ago, dateTime, duration, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, query, segments, setQuery } from "../../../lib/router";
import { gameOf } from "../../../lib/state";
import { play } from "../../../shell/actions";
import { Button, Empty, Icon, type MenuEntry, MenuButton } from "../../../ui/kit";
import { useInst } from "../data";
import { RustCrash } from "../rust/Crash";
import { isRust } from "../rust/tabs";
import { Bisect } from "./Bisect";
import { CrashView } from "./Crash";
import { LogView } from "./LogView";

export default function Logs() {
  const d = useInst();
  const crash = () => query().get("crash");
  const file = () => query().get("report");
  return (
    <Show when={segments()[3] !== "search"} fallback={<Bisect />}>
      <Show when={crash() ?? file()} keyed fallback={<Runs />}>
        <Dynamic component={isRust(d) ? RustCrash : CrashView} session={crash() ?? undefined} file={file() ?? undefined} onClose={() => navigate(d.at("logs"))} />
      </Show>
    </Show>
  );
}

function Runs() {
  const d = useInst();
  const runs = useQuery("stats.sessions", () => ({ instance: d.id, limit: 30 }), { on: (e) => e.type === "game" && e.state.instance === d.id });
  const reports = useQuery("crash.list", () => ({ instance: d.id }), { on: (e) => e.type === "game" && e.state.instance === d.id && e.state.phase === "crashed" });
  const live = () => gameOf(d.id)?.session;
  // The run on screen stays when the game ends, so that its last lines can be read.
  const [current, setCurrent] = createSignal<string>();
  createEffect(on(live, (s) => s && setCurrent(s)));
  const session = () => query().get("run") ?? current() ?? runs()?.items[0]?.session;
  const run = createMemo<SessionItem | undefined>(() => runs()?.items.find((r) => r.session === session()));
  const nameOf = (r: SessionItem) => `${dateTime(r.startedAt ?? 0)}  ·  ${duration(r.activeSecs ?? 0)}`;
  const menu = (): MenuEntry[] => [
    ...(live() ? [{ label: t("instance.runningNow"), icon: "radio" as const, checked: session() === live(), onSelect: () => setQuery({ run: null }) }] : []),
    ...(runs()?.items.length ? [{ title: t("instance.earlier") }] : []),
    ...(runs()?.items ?? [])
      .filter((r) => r.session !== live())
      .slice(0, 12)
      .map((r) => ({ label: nameOf(r), icon: r.crashed ? ("bug" as const) : ("history" as const), checked: r.session === session(), onSelect: () => setQuery({ run: r.session ?? null }) })),
    ...(reports()?.length ? [{ separator: true as const }, { title: t("instance.reports") }] : []),
    ...(reports() ?? []).slice(0, 8).map((f) => ({ label: `${dateTime(f.time)}  ·  ${f.title}`, icon: "file-text" as const, onSelect: () => navigate(`${d.at("logs")}?report=${encodeURIComponent(f.file)}`) })),
  ];
  return (
    <div class="ins-logs">
      <div class="ins-tools">
        <div class="grow">
          <b>
            <Show when={session()} fallback={t("instance.tab_logs")}>
              {session() === live() ? t("instance.runningNow") : run() ? t("instance.runOf", { when: ago(run()!.startedAt) }) : t("instance.lastRun")}
            </Show>
          </b>
          <Show when={run()}>
            <span class="muted">
              {" "}
              · {duration(run()!.activeSecs ?? 0)}
              {run()!.crashed ? ` · ${t("instance.endedCrash")}` : ""}
            </span>
          </Show>
        </div>
        <Show when={run()?.crashed}>
          <Button size="s" tone="danger" icon="bug" onClick={() => navigate(`${d.at("logs")}?crash=${encodeURIComponent(run()!.session ?? "")}`)}>
            {t("instance.seeWhat")}
          </Button>
        </Show>
        <Show when={menu().length}>
          <MenuButton size="s" icon="history" iconEnd="chevron-down" items={menu}>
            {t("instance.otherRuns")}
          </MenuButton>
        </Show>
        <Show when={!isRust(d)}>
          <Button size="s" tone="ghost" icon="scan-search" onClick={() => navigate(d.at("logs/search"))}>
            {t("instance.findMod")}
          </Button>
        </Show>
      </div>
      <Show
        when={session()}
        keyed
        fallback={
          <Show when={runs() || runs.error()}>
            <Empty icon="scroll-text" title={t("instance.noRuns")} actions={<Button tone="soft" icon="play" onClick={() => play(d.id)}>{t("common.play")}</Button>}>
              {t("instance.noRunsBody")}
            </Empty>
            <Show when={reports()?.length}>
              <section class="ins-section">
                <header>
                  <h2>{t("instance.reports")}</h2>
                </header>
                <div class="list">
                  <For each={reports()}>
                    {(f) => (
                      <button type="button" class="ins-report" onClick={() => navigate(`${d.at("logs")}?report=${encodeURIComponent(f.file)}`)}>
                        <Icon name="bug" />
                        <span class="grow">
                          <b class="truncate">{f.title || t("instance.aCrash")}</b>
                          <span class="muted">{ago(f.time)}</span>
                        </span>
                        <Icon name="chevron-right" class="muted" />
                      </button>
                    )}
                  </For>
                </div>
              </section>
            </Show>
          </Show>
        }
      >
        {(s) => <LogView d={d} session={s} live={s === live()} />}
      </Show>
    </div>
  );
}
