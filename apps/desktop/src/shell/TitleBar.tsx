import { For, Show } from "solid-js";
import { inApp } from "../api/client";
import { bytes, percent, t, tx } from "../lib/i18n";
import { useQuery } from "../lib/query";
import { back, canBack, canForward, forward, navigate } from "../lib/router";
import { activeTasks, clearTasks, instanceById, runningGames, tasks } from "../lib/state";
import { Head, Wordmark } from "../ui/art";
import { Button, Empty, errorText, Icon, Kbd, type MenuEntry, openMenu, Popover, Progress, Spinner } from "../ui/kit";
import { openPalette } from "./CommandPalette";
import { closeWindow, isMac, maximized, minimize, toggleMaximize } from "./window";
import { createSignal } from "solid-js";
import { call } from "../api/client";

export function TitleBar() {
  const games = runningGames;
  return (
    <header class="bar" data-part="titlebar" data-tauri-drag-region style={isMac && inApp ? { "padding-inline-start": "84px" } : undefined}>
      <div class="brand">
        <Wordmark height={28} />
      </div>
      <Button tone="ghost" size="s" icon="chevron-left" tip={t("shell.back")} disabled={!canBack()} onClick={back} />
      <Button tone="ghost" size="s" icon="chevron-right" tip={t("shell.forward")} disabled={!canForward()} onClick={forward} />
      <button type="button" class="omni" onClick={() => openPalette()}>
        <Icon name="search" size={15} />
        <span class="grow truncate">{t("shell.omni")}</span>
        <Kbd>{isMac ? "⌘ K" : "Ctrl K"}</Kbd>
      </button>
      <Show when={games().length}>
        <button type="button" class="status" onClick={() => navigate(`/instance/${encodeURIComponent(games()[0]!.instance)}/logs`)}>
          <span class="dot" data-tone="ok" data-live />
          <span class="truncate" style={{ "max-width": "180px" }}>
            {games().length === 1 ? (instanceById(games()[0]!.instance)?.name ?? "") : t("shell.running", { count: games().length })}
          </span>
        </button>
      </Show>
      <AccountButton />
      <TaskButton />
      <Show when={inApp && !isMac} fallback={<span style={{ width: "12px" }} />}>
        <div class="winctl">
          <button type="button" aria-label={t("shell.minimize")} onClick={minimize}>
            <Icon name="minus" />
          </button>
          <button type="button" aria-label={t("shell.maximize")} onClick={toggleMaximize}>
            <Icon name={maximized() ? "copy" : "square"} size={14} />
          </button>
          <button type="button" aria-label={t("common.close")} onClick={closeWindow}>
            <Icon name="x" />
          </button>
        </div>
      </Show>
    </header>
  );
}

/** Who is playing, and a menu to be somebody else. */
function AccountButton() {
  const list = useQuery("accounts.list", () => ({}), { on: ["accountsChanged"] });
  const active = () => list()?.find((a) => a.active) ?? list()?.[0];
  const manage = () => navigate("/settings/accounts");
  const items = (): MenuEntry[] => [
    { title: t("shell.playingAs") },
    ...(list() ?? []).map((a) => ({
      label: a.name,
      checked: a.id === active()?.id,
      end: a.kind === "offline" ? t("shell.offlineAccount") : undefined,
      onSelect: () => call("accounts.setActive", { account: a.id }),
    })),
    { separator: true },
    !!active() && { label: t("shell.changeSkin"), icon: "shirt", onSelect: () => navigate("/wardrobe") },
    { label: t("shell.addAccount"), icon: "user-plus", onSelect: manage },
    { label: t("shell.manageAccounts"), icon: "users", onSelect: manage },
  ];
  // Under the button, not under the mouse, also for the right button.
  const open = (e: MouseEvent) => {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openMenu(e, items(), { x: b.left, y: b.bottom + 6 });
  };
  return (
    <Show when={list()}>
      <Show
        when={active()}
        fallback={
          <button type="button" class="status account" onClick={manage}>
            <Icon name="user-plus" size={17} />
            <span class="truncate">{t("shell.addAccount")}</span>
          </button>
        }
      >
        {(a) => (
          <button type="button" class="status account" data-part="account" aria-haspopup="menu" aria-label={`${t("shell.playingAs")} ${a().name}`} onClick={open} onContextMenu={open}>
            <Head account={a().id} size={22} />
            <span class="truncate">{a().name}</span>
            <Show when={["expired", "needsAttention"].includes(a().status)}>
              <Icon name="triangle-alert" size={15} style={{ color: "var(--p-warn)" }} />
            </Show>
            <Icon name="chevron-down" size={14} />
          </button>
        )}
      </Show>
    </Show>
  );
}

function TaskButton() {
  const [open, setOpen] = createSignal(false);
  const [el, setEl] = createSignal<HTMLElement>();
  const overall = () => {
    const list = activeTasks();
    return list.length ? list.reduce((n, x) => n + (x.progress ?? 0), 0) / list.length : 0;
  };
  return (
    <>
      <button type="button" ref={setEl} class="status" aria-label={t("shell.activity")} aria-expanded={open()} onClick={() => setOpen(!open())}>
        <Show when={activeTasks().length} fallback={<Icon name="download" size={17} />}>
          <Spinner size={16} />
          <span class="num">{percent(overall())}</span>
        </Show>
      </button>
      <Popover open={open()} onClose={() => setOpen(false)} anchor={el()} align="end" style={{ width: "360px", padding: "14px" }}>
        <div class="row between" style={{ "margin-bottom": "8px" }}>
          <b>{t("shell.activity")}</b>
          <Show when={tasks().some((x) => x.state !== "running")}>
            <Button tone="ghost" size="s" onClick={clearTasks}>
              {t("common.clear")}
            </Button>
          </Show>
        </div>
        <div class="col" style={{ gap: "14px" }}>
          <For each={tasks()} fallback={<Empty icon="coffee" title={t("shell.idle")} />}>
            {(x) => (
              <div class="col" style={{ gap: "6px" }}>
                <div class="row gap-s">
                  <Icon
                    name={{ running: "loader-circle", done: "circle-check", failed: "circle-x", cancelled: "ban" }[x.state] as "ban"}
                    spin={x.state === "running"}
                    size={16}
                    style={{ color: { running: "var(--p-accent-text)", done: "var(--p-ok)", failed: "var(--p-danger)", cancelled: "var(--p-ink-3)" }[x.state] }}
                  />
                  <span class="truncate grow">{tx(x.title)}</span>
                  <Show when={x.state === "running"}>
                    <Button tone="ghost" size="s" icon="x" tip={t("common.cancel")} onClick={() => call("tasks.cancel", { id: x.id })} />
                  </Show>
                </div>
                <Show when={x.state === "running"}>
                  <Progress value={x.progress} />
                  <div class="row between muted num" style={{ "font-size": "var(--p-text-s)" }}>
                    <span class="truncate">{tx(x.stage)}</span>
                    <Show when={x.bytesPerSec > 0}>
                      <span style={{ "white-space": "nowrap" }}>{bytes(x.bytesPerSec)}/s</span>
                    </Show>
                  </div>
                </Show>
                <Show when={x.state === "failed" && x.error}>
                  {(e) => <span class="hint" data-tone="danger">{errorText(Object.assign(new Error(e().message), e())).title}</span>}
                </Show>
              </div>
            )}
          </For>
        </div>
      </Popover>
    </>
  );
}
