// Window controls. Outside the app these do nothing.
import { createSignal } from "solid-js";
import { inApp } from "../api/client";

type Win = import("@tauri-apps/api/window").Window;
let win: Promise<Win> | undefined;
const current = () => (win ??= import("@tauri-apps/api/window").then((m) => m.getCurrentWindow()));

const [maximized, setMaximized] = createSignal(false);
export { maximized };

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

/** Tell the native side that the first frame is on screen, so it can show the window. */
export async function ready() {
  if (!inApp) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("ui_ready");
  const w = await current();
  setMaximized(await w.isMaximized());
  await w.onResized(async () => setMaximized(await w.isMaximized()));
}

export const minimize = async () => inApp && (await current()).minimize();
export const toggleMaximize = async () => inApp && (await current()).toggleMaximize();
export const closeWindow = async () => inApp && (await current()).close();
