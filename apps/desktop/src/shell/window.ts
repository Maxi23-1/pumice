// Window controls. Outside the app these do nothing.
import { createSignal } from "solid-js";
import { inApp } from "../api/client";
import { marks } from "../lib/marks";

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
  await invoke("ui_ready", { marks });
  const w = await current();
  setMaximized(await w.isMaximized());
  await w.onResized(async () => setMaximized(await w.isMaximized()));
}

const REST = 40_000;
/** Say when nobody has touched the window for a while, once per pause, so that memory can be tidied up. */
export function watchRest() {
  if (!inApp) return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last = 0;
  const busy = () => {
    const now = Date.now();
    // Moving the mouse fires all the time; one timer every few seconds is enough.
    if (timer && now - last < 5000) return;
    last = now;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      timer = undefined;
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("ui_rest").catch(() => {});
    }, REST);
  };
  for (const e of ["pointermove", "pointerdown", "keydown", "wheel"]) addEventListener(e, busy, { passive: true, capture: true });
  busy();
}

export const minimize = async () => inApp && (await current()).minimize();
export const toggleMaximize = async () => inApp && (await current()).toggleMaximize();
export const closeWindow = async () => inApp && (await current()).close();
