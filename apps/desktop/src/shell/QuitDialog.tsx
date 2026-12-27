// Closing Pumice while friends are playing on a server that runs in it. The native side calls
// `__PUMICE_QUIT__` instead of closing the window, and does what is answered here.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { call, inApp } from "../api/client";
import type { QuittingView } from "../api/types";
import { language, t } from "../lib/i18n";
import { Button, Checkbox, Dialog, Icon, toast, toastError } from "../ui/kit";

declare global {
  interface Window {
    __PUMICE_QUIT__?: () => void;
  }
}

const native = async <T,>(command: string, args: Record<string, unknown>) => (await import("@tauri-apps/api/core")).invoke<T>(command, args);

export function QuitDialog() {
  const [hosted, setHosted] = createSignal<QuittingView["hosted"]>();
  const [remember, setRemember] = createSignal(false);
  onMount(() => {
    window.__PUMICE_QUIT__ = () => {
      setRemember(false);
      // Even without the list the question is worth asking.
      void call("hosting.quitting").then(
        (v) => setHosted(v.hosted),
        () => setHosted([]),
      );
    };
    onCleanup(() => delete window.__PUMICE_QUIT__);
  });
  // The tray outlives this page, so it gets its words now.
  createEffect(
    on(language, () => {
      if (!inApp) return;
      const words = { open: t("shell.tray_open"), quit: t("shell.tray_quit"), stopAndQuit: t("shell.tray_stopAndQuit"), stop: t("shell.tray_stop", { name: "{name}" }), world: t("shell.tray_world"), finishing: t("shell.tray_finishing") };
      void native("tray_words", { words }).catch(() => undefined);
    }),
  );
  const answer = async (choice: "background" | "stop") => {
    try {
      const tray = await native<boolean>("quit_choice", { choice, remember: remember() });
      setHosted();
      if (choice === "background" && !tray) toast({ tone: "info", title: t("shell.quit_noTray"), body: t("shell.quit_noTrayBody") });
    } catch (e) {
      toastError(e);
    }
  };
  const close = () => void setHosted();
  return (
    <Show when={hosted()}>
      {(list) => (
        <Dialog
          open
          width={720}
          title={t("shell.quit_title", { count: list().length })}
          onClose={close}
          footer={
            <>
              <Button onClick={close}>{t("common.cancel")}</Button>
              <Button tone="danger" icon="power" onClick={() => answer("stop")}>
                {t("shell.quit_stop", { count: list().length })}
              </Button>
              <Button tone="primary" icon="moon" autofocus onClick={() => answer("background")}>
                {t("shell.quit_background")}
              </Button>
            </>
          }
        >
          <div class="col gap-l" data-part="quit-dialog">
            <div class="list" hidden={!list().length}>
              <For each={list()}>
                {(h) => (
                  <div class="list-row">
                    <Icon name={h.server ? "server" : "globe"} />
                    <b class="grow truncate">{h.name}</b>
                    <span class="muted">{h.server ? t("shell.quit_players", { count: h.players }) : t("shell.quit_shared")}</span>
                  </div>
                )}
              </For>
            </div>
            <p>{t("shell.quit_body")}</p>
            <p class="muted">{t("shell.quit_off")}</p>
            <label class="row gap-s">
              <Checkbox checked={remember()} onChange={setRemember} label={t("shell.quit_remember")} />
              <span>
                {t("shell.quit_remember")} <span class="muted">{t("shell.quit_rememberHint")}</span>
              </span>
            </label>
          </div>
        </Dialog>
      )}
    </Show>
  );
}
