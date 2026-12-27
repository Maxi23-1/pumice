// Native file dialogs, drag and drop, and the clipboard. In a normal browser the dialogs fall
// back to asking for a path, which is enough for development.
import { createSignal, onCleanup } from "solid-js";
import { inApp } from "../api/client";
import { prompt } from "../ui/kit";
import { t } from "./i18n";

interface PickOptions {
  title: string;
  extensions?: string[];
}

export async function pickFile(o: PickOptions): Promise<string | undefined> {
  const r = await pickFiles(o, false);
  return r[0];
}

export async function pickFiles(o: PickOptions, multiple = true): Promise<string[]> {
  if (!inApp) {
    const p = await prompt({ title: o.title, label: "Path", confirm: t("common.open") });
    return p ? [p] : [];
  }
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title: o.title, multiple, filters: o.extensions ? [{ name: o.title, extensions: o.extensions }] : undefined });
  return r === null ? [] : Array.isArray(r) ? r : [r];
}

export async function pickFolder(title: string): Promise<string | undefined> {
  if (!inApp) return prompt({ title, label: "Path", confirm: t("common.open") });
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title, directory: true });
  return typeof r === "string" ? r : undefined;
}

export async function saveFile(o: { title: string; name: string; extension: string }): Promise<string | undefined> {
  if (!inApp) return prompt({ title: o.title, label: "Path", value: o.name, confirm: t("common.save") });
  const { save } = await import("@tauri-apps/plugin-dialog");
  return (await save({ title: o.title, defaultPath: o.name, filters: [{ name: o.extension, extensions: [o.extension] }] })) ?? undefined;
}

export async function openExternal(url: string) {
  if (!/^https:\/\//.test(url)) return;
  if (!inApp) {
    window.open(url, "_blank", "noopener");
    return;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("open_url", { url });
}

export const copyText = (text: string) => navigator.clipboard.writeText(text);

/**
 * Files dragged onto the window. The webview hides real paths, so the native side reports them.
 * Returns whether something is being dragged right now.
 */
export function useFileDrop(onDrop: (paths: string[]) => void) {
  const [over, setOver] = createSignal(false);
  if (inApp) {
    let off: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview").then(async (m) => {
      off = await m.getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "enter" || e.payload.type === "over") setOver(true);
        else {
          setOver(false);
          if (e.payload.type === "drop" && e.payload.paths.length) onDrop(e.payload.paths);
        }
      });
      if (gone) off();
    });
    onCleanup(() => {
      gone = true;
      off?.();
    });
  }
  return over;
}
