// New versions of Pumice. The app looks for them once per start, unless the setting says no, and
// installs nothing without a click.
import { createSignal, onCleanup } from "solid-js";
import { inApp } from "../api/client";
import { toast } from "../ui/kit";
import { t } from "./i18n";
import { navigate } from "./router";
import { appSettings } from "./state";

export interface Update {
  version: string;
  /** Usually the address of the release page. */
  notes: string;
  /** False for packages that the system updates, such as a .deb. */
  canInstall: boolean;
}

/** `undefined` until somebody looked, `null` when this is the newest version. */
const [update, setUpdate] = createSignal<Update | null>();
export { update };

const invoke = async <T>(cmd: string, args?: Record<string, unknown>) => (await import("@tauri-apps/api/core")).invoke<T>(cmd, args);

export async function checkForUpdate() {
  setUpdate(await invoke<Update | null>("update_check", { auto: false }));
}

export const installUpdate = () => invoke<void>("update_install");

export function useUpdateCheck() {
  if (!inApp) return;
  // The first pages come first.
  const timer = setTimeout(async () => {
    if (!appSettings()?.checkUpdates) return;
    // Without a connection there is nothing to say. The core answers only the first time, because
    // the window is made again after every game.
    const u = await invoke<Update | null>("update_check", { auto: true }).catch(() => null);
    if (!u) return;
    setUpdate(u);
    toast({ tone: "accent", title: t("settings.updateReady", { version: u.version }), ms: 15000, action: { label: t("common.show"), run: () => navigate("/settings/about") } });
  }, 8000);
  onCleanup(() => clearTimeout(timer));
}
