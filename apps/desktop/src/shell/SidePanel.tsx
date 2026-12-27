import { createMemo, For, type JSX, Match, Show, Switch } from "solid-js";
import { assetUrl, call } from "../api/client";
import { bytes, duration, num, t } from "../lib/i18n";
import { useQuery } from "../lib/query";
import { navigate } from "../lib/router";
import { instanceById, runningGames, samples, ui, type WidgetId } from "../lib/state";
import { Head, InstanceIcon } from "../ui/art";
import { Spark } from "../ui/charts";
import { Button, Icon, type MenuEntry, openMenu } from "../ui/kit";
import { instanceMenu, play, stop } from "./actions";
import { openCreate } from "./create";
import { serverMenuOf, shotMenu } from "./menus";
import { PluginSlot } from "./PluginSlots";

export function SidePanel() {
  return (
    <aside class="panel" data-part="panel" onContextMenu={(e) => openMenu(e, [{ label: t("shell.editPanel"), icon: "sliders-horizontal", onSelect: () => navigate("/settings/layout") }])}>
      <For each={ui().panel.widgets}>{(w) => <Widget id={w} />}</For>
      <PluginSlot location="sidebar" />
    </aside>
  );
}

const Slot = (props: { title: string; end?: JSX.Element; children: JSX.Element }) => (
  <section data-part="widget">
    <h3>
      {props.title}
      {props.end}
    </h3>
    {props.children}
  </section>
);

function Widget(props: { id: WidgetId }) {
  return (
    <Switch>
      <Match when={props.id === "account"}>
        <AccountWidget />
      </Match>
      <Match when={props.id === "running"}>
        <RunningWidget />
      </Match>
      <Match when={props.id === "servers"}>
        <ServersWidget />
      </Match>
      <Match when={props.id === "stats"}>
        <StatsWidget />
      </Match>
      <Match when={props.id === "screenshot"}>
        <ShotWidget />
      </Match>
      <Match when={props.id === "shortcuts"}>
        <Slot title={t("shell.shortcuts")}>
          <div class="col gap-s">
            <Button icon="plus" onClick={() => openCreate()}>
              {t("shell.newInstance")}
            </Button>
            <Button icon="folder-input" onClick={() => navigate("/tools/import")}>
              {t("common.import")}
            </Button>
          </div>
        </Slot>
      </Match>
    </Switch>
  );
}

function AccountWidget() {
  const list = useQuery("accounts.list", () => ({}), { on: ["accountsChanged"] });
  const active = () => list()?.find((a) => a.active) ?? list()?.[0];
  const items = (): MenuEntry[] => [
    ...(list() ?? []).map((a) => ({
      label: a.name,
      checked: a.id === active()?.id,
      end: a.kind === "offline" ? t("shell.offline") : undefined,
      onSelect: () => call("accounts.setActive", { account: a.id }),
    })),
    { separator: true },
    { label: t("shell.addAccount"), icon: "user-plus", onSelect: () => navigate("/settings/accounts") },
    { label: t("shell.manageAccounts"), icon: "users", onSelect: () => navigate("/settings/accounts") },
  ];
  return (
    <Slot title={t("shell.playingAs")}>
      <Show
        when={active()}
        fallback={
          <button type="button" class="account-btn" onClick={() => navigate("/settings/accounts")}>
            <Icon name="user-plus" size={22} />
            <span class="grow">
              <b>{t("shell.addAccount")}</b>
              <span class="muted">{t("shell.addAccountHint")}</span>
            </span>
          </button>
        }
      >
        {(a) => (
          <button type="button" class="account-btn" onClick={(e) => openMenu(e, items())}>
            <Head account={a().id} size={36} />
            <span class="grow">
              <b class="truncate">{a().name}</b>
              <span class="muted" style={{ "font-size": "var(--p-text-s)" }}>
                {a().kind === "offline" ? t("shell.offline") : "Microsoft"}
              </span>
            </span>
            <Show when={["expired", "needsAttention"].includes(a().status)}>
              <Icon name="triangle-alert" style={{ color: "var(--p-warn)" }} />
            </Show>
            <Icon name="chevrons-up-down" size={16} class="muted" />
          </button>
        )}
      </Show>
    </Slot>
  );
}

function RunningWidget() {
  return (
    <Show when={runningGames().length}>
      <Slot title={t("shell.nowRunning")}>
        <For each={runningGames()}>
          {(g) => {
            const inst = () => instanceById(g.instance);
            const last = () => samples(g.session).at(-1);
            return (
              <div class="slot col" style={{ gap: "10px" }} onContextMenu={(e) => inst() && openMenu(e, instanceMenu(inst()!))}>
                <div class="row gap-s">
                  <Show when={inst()}>{(i) => <InstanceIcon instance={i()} size={32} />}</Show>
                  <b class="truncate grow">{inst()?.name}</b>
                  <Button size="s" tone="ghost" icon="scroll-text" tip="Log" onClick={() => navigate(`/instance/${encodeURIComponent(g.instance)}/logs`)} />
                  <Button size="s" tone="danger" icon="circle-stop" tip={t("common.stop")} onClick={() => stop(g.instance)} />
                </div>
                <Show when={last()} fallback={<span class="muted">{t("shell.loadingGame")}</span>}>
                  <Spark values={samples(g.session).map((s) => s.rss)} height={38} />
                  <div class="row between num" style={{ "font-size": "var(--p-text-s)" }}>
                    <span class="soft">
                      {t("shell.memory")} {bytes(last()!.rss)}
                    </span>
                    <span class="soft">
                      {t("shell.cpu")} {num(last()!.cpu)}%
                    </span>
                  </div>
                </Show>
              </div>
            );
          }}
        </For>
      </Slot>
    </Show>
  );
}

function ServersWidget() {
  const list = useQuery("servers.overview", () => ({}), { on: ["serversChanged"] });
  const top = createMemo(() => (list() ?? []).slice(0, 5));
  const status = useQuery("servers.pingMany", () => (top().length ? { addresses: top().map((s) => s.address) } : undefined), { every: 90_000 });
  return (
    <Slot title={t("shell.yourServers")}>
      <div class="slot" style={{ padding: "5px" }}>
        <For each={top()} fallback={<div class="muted" style={{ padding: "8px" }}>{t("shell.noServers")}</div>}>
          {(s, i) => {
            const live = () => status()?.[i()];
            return (
              <button type="button" class="menu-item" onClick={() => play(s.instances[0]!, { type: "server", address: s.address })} onContextMenu={(e) => openMenu(e, serverMenuOf(s.address))}>
                <span class="dot" data-tone={live() ? (live()!.online ? "ok" : "danger") : undefined} />
                <span class="truncate">{s.name}</span>
                <span class="end num">{live()?.online ? t("shell.playersOnline", { n: live()!.players?.online ?? 0, max: live()!.players?.max ?? 0 }) : live() ? t("shell.offline") : ""}</span>
              </button>
            );
          }}
        </For>
      </div>
    </Slot>
  );
}

function StatsWidget() {
  const stats = useQuery("stats.overview", () => ({ days: 7 }), { on: ["instancesChanged"] });
  // The core leaves out days without play.
  const days = createMemo(() => {
    const secs = new Map(stats()?.days.map((d) => [d.date, d.secs]));
    return Array.from({ length: 7 }, (_, i) => {
      const d = new Date();
      d.setDate(d.getDate() - 6 + i);
      const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
      return { day, seconds: secs.get(day) ?? 0 };
    });
  });
  const max = () => Math.max(3600, ...days().map((d) => d.seconds));
  return (
    <Show when={days().some((d) => d.seconds > 0)}>
      <Slot title={t("shell.thisWeek")} end={<span class="muted">{duration(days().reduce((n, d) => n + d.seconds, 0))}</span>}>
        <button type="button" class="slot" style={{ display: "flex", gap: "6px", width: "100%", height: "78px", "align-items": "flex-end" }} onClick={() => navigate("/insights")}>
          <For each={days()}>
            {(d) => (
              <span
                class="grow"
                title={`${d.day}: ${duration(d.seconds)}`}
                style={{ height: `${Math.max(6, (d.seconds / max()) * 100)}%`, "border-radius": "5px", background: d.seconds ? "var(--p-accent)" : "var(--p-line)" }}
              />
            )}
          </For>
        </button>
      </Slot>
    </Show>
  );
}

function ShotWidget() {
  const shots = useQuery("screenshots.list", () => ({ limit: 1 }), { on: ["screenshotsChanged"] });
  return (
    <Show when={shots()?.items?.[0]}>
      {(s) => (
        <Slot title={t("shell.latestShot")}>
          <button type="button" style={{ display: "block", width: "100%" }} onClick={() => navigate(`/gallery?open=${encodeURIComponent(s().file)}`)} onContextMenu={(e) => openMenu(e, shotMenu(s()))}>
            <img src={assetUrl(`${s().url}&w=560`)} alt="" style={{ width: "100%", "aspect-ratio": "16/9", "object-fit": "cover", "border-radius": "var(--p-radius-m)" }} />
          </button>
        </Slot>
      )}
    </Show>
  );
}

