// Native file dialogs, drag and drop, and the clipboard. In a normal browser the dialogs fall
// back to asking for a path, which is enough for development.
import { createSignal, onCleanup } from "solid-js";
import { call, inApp } from "../api/client";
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

/**
 * Hand something the interface made to the user: a save dialog in the app, a download in a browser.
 * False when the user changed their mind.
 */
export async function saveAs(data: string | Uint8Array | Blob, name: string, type: string): Promise<boolean> {
  const blob = data instanceof Blob ? data : new Blob([data as BlobPart], { type });
  if (!inApp) {
    const url = URL.createObjectURL(blob);
    Object.assign(document.createElement("a"), { href: url, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    return true;
  }
  const extension = name.slice(name.lastIndexOf(".") + 1);
  const path = await saveFile({ title: t("common.save"), name, extension });
  if (!path) return false;
  const text = await new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve((r.result as string).split(",")[1] ?? "");
    r.onerror = () => reject(r.error);
    r.readAsDataURL(blob);
  });
  await call("app.saveFile", { path, data: text });
  return true;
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

const [over, setOver] = createSignal(false);
const handlers: ((paths: string[]) => void)[] = [];
let listening = false;

function listen() {
  if (listening || !inApp) return;
  listening = true;
  void import("@tauri-apps/api/webview").then((m) =>
    m.getCurrentWebview().onDragDropEvent((e) => {
      const { type } = e.payload;
      setOver(type === "enter" || type === "over");
      if (type === "drop" && e.payload.paths.length) handlers.at(-1)?.(e.payload.paths);
    }),
  );
}

/**
 * Files dragged onto the window. The webview hides real paths, so the native side reports them.
 * The handler mounted last wins, so a page or dialog takes over from the general one in the shell.
 * Returns whether something is being dragged right now and this handler would get it.
 */
export function useFileDrop(onDrop: (paths: string[]) => void) {
  handlers.push(onDrop);
  listen();
  onCleanup(() => void handlers.splice(handlers.indexOf(onDrop), 1));
  return () => over() && handlers.at(-1) === onDrop;
}

/** Hand files to whatever is listening, as if they had been dropped. For tests and the browser. */
export const dropFiles = (paths: string[]) => handlers.at(-1)?.(paths);
