// What the pages of a Rust Edition instance can do, in one place.
import { createSignal } from "solid-js";
import { ApiError, call } from "../../../api/client";
import type { HorizonContent, HorizonHit, HorizonKind, HorizonMod } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { runTask, waitTask } from "../../../lib/state";
import { confirm, type IconName, toast, toastError } from "../../../ui/kit";
import type { InstData } from "../data";

export const KINDS: { id: HorizonKind; icon: IconName }[] = [
  { id: "mod", icon: "blocks" },
  { id: "resourcepack", icon: "palette" },
  { id: "shader", icon: "sun" },
  { id: "modpack", icon: "package" },
];
export const kindIcon = (k: HorizonKind) => KINDS.find((x) => x.id === k)!.icon;

export const updatable = (c: HorizonContent | undefined) => (c?.items ?? []).filter((m) => m.update);
export const failed = (c: HorizonContent | undefined) => (c?.items ?? []).filter((m) => m.state === "failed");

/** `2026-12-25` as a moment inside that day, wherever the person lives. */
export const dayOf = (day: string) => {
  const [y, m, d] = day.slice(0, 10).split("-").map(Number);
  return new Date(y!, m! - 1, d, 12).getTime();
};

/** Said once, before the first mod that can do anything a program can. */
async function trust(d: InstData): Promise<boolean> {
  const now = d.rust() ?? (await call("horizon.mods", { instance: d.id }));
  if (now.trusted) return true;
  const yes = await confirm({ title: t("rust.trustTitle"), body: t("rust.trustBody"), confirm: t("rust.trustYes"), icon: "shield-alert" });
  if (yes) {
    await call("horizon.trust", { trusted: true });
    d.rust.set({ ...now, trusted: true });
  }
  return yes;
}

const [adding, setAdding] = createSignal<ReadonlySet<string>>(new Set());
const key = (instance: string, id: string) => `${instance}/${id}`;
/** Whether something of the catalogue is on its way into an instance. */
export const isAdding = (instance: string, id: string) => adding().has(key(instance, id));

async function during<T>(instance: string, id: string, work: () => Promise<T>): Promise<T | undefined> {
  const k = key(instance, id);
  if (adding().has(k)) return;
  setAdding((s) => new Set(s).add(k));
  try {
    return await work();
  } catch (e) {
    if (!(e instanceof ApiError && e.code === "cancelled")) toastError(e);
  } finally {
    setAdding((s) => new Set([...s].filter((x) => x !== k)));
  }
}

/** Something it needs can have full access although it has not. The core refuses that until it was agreed. */
async function trusting(d: InstData, work: () => Promise<HorizonContent>): Promise<HorizonContent | undefined> {
  try {
    return await work();
  } catch (e) {
    if (!(e instanceof ApiError && e.key === "error.horizon.trust")) throw e;
    if (await trust(d)) return runTask("horizon.rebuild", { instance: d.id });
  }
}

export const add = (d: InstData, h: Pick<HorizonHit, "id" | "name" | "fullAccess">) =>
  during(d.id, h.id, async () => {
    if (h.fullAccess && !(await trust(d))) return;
    const now = await trusting(d, () => runTask("horizon.add", { instance: d.id, ids: [h.id] }));
    if (!now) return;
    d.rust.set(now);
    const bad = now.items.find((m) => m.id === h.id && m.state === "failed");
    if (bad) toast({ tone: "danger", title: t("rust.addedButFailed", { name: h.name }), action: { label: t("rust.see"), run: () => navigate(d.at("mods")) } });
    else toast({ tone: "ok", title: t("rust.added", { name: h.name }) });
  });

export const createPack = (h: Pick<HorizonHit, "id" | "name">) =>
  during("", h.id, async () => {
    const task = await call("horizon.createFromPack", { id: h.id });
    if (task.subject) navigate(`/instance/${encodeURIComponent(task.subject)}`);
    await waitTask(task);
    toast({ tone: "ok", title: t("rust.packReady", { name: h.name }) });
  });

export async function update(d: InstData, ids: string[] = []) {
  const now = await trusting(d, () => runTask("horizon.updateMods", { instance: d.id, ids }));
  if (now) d.rust.set(now);
}

export async function rebuild(d: InstData) {
  if (!(await trust(d))) return;
  d.rust.set(await runTask("horizon.rebuild", { instance: d.id }));
}

export async function toggle(d: InstData, m: HorizonMod, enabled: boolean) {
  if (enabled && m.fullAccess && !(await trust(d))) return;
  d.rust.set(await call("horizon.toggle", { instance: d.id, file: m.file, enabled }));
}

export async function remove(d: InstData, m: HorizonMod) {
  const yes = await confirm({ title: t("rust.removeTitle", { name: m.name }), body: t("rust.removeBody"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" });
  if (yes) d.rust.set(await runTask("horizon.remove", { instance: d.id, file: m.file }));
}

/** Folders of a person carry their name, which has no place in a public report. */
export const anonymous = (text: string) => text.replace(/([A-Z]:[\\/]+Users[\\/]+|\/(?:home|Users)\/)[^\\/\s"']+/gi, "$1…");

/** Where the author reads about problems, with the report already written. Nothing is sent by itself. */
export function reportUrl(m: Pick<HorizonMod, "name" | "version" | "source" | "details">, build: string): string | undefined {
  const repo = /^https:\/\/github\.com\/([\w.-]+)\/([\w.-]+)/.exec(m.source ?? "");
  if (!repo) return m.source ?? undefined;
  const body = [`${m.name} ${m.version} does not build for Horizon ${build}.`, "", "```", anonymous(m.details ?? "").slice(0, 1500), "```"].join("\n");
  return `https://github.com/${repo[1]}/${repo[2]!.replace(/\.git$/, "")}/issues/new?${new URLSearchParams({ title: `${m.name} ${m.version} does not build for Horizon ${build}`, body })}`;
}

export const report = (m: HorizonMod, build: string) => {
  const url = reportUrl(m, build);
  if (url) void openExternal(url);
};
