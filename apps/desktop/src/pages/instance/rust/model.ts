// What the pages of a Rust Edition instance can do, in one place.
import { ApiError, call } from "../../../api/client";
import type { HorizonContent, HorizonKind, HorizonMod } from "../../../api/types";
import { openExternal } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { runTask, waitTask } from "../../../lib/state";
import { confirm, type IconName, toast } from "../../../ui/kit";
import type { InstData } from "../data";
import { reportUrl } from "./report";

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

/** An instance, and what is known about its mods where that is at hand. */
export interface Where {
  id: string;
  rust?: InstData["rust"];
}

/** Said once, before the first mod that can do anything a program can. */
async function trust(d: Where): Promise<boolean> {
  const now = d.rust?.() ?? (await call("horizon.mods", { instance: d.id }));
  if (now.trusted) return true;
  const yes = await confirm({ title: t("rust.trustTitle"), body: t("rust.trustBody"), confirm: t("rust.trustYes"), icon: "shield-alert" });
  if (yes) {
    await call("horizon.trust", { trusted: true });
    d.rust?.set({ ...now, trusted: true });
  }
  return yes;
}

/** Something it needs can have full access although it has not. The core refuses that until it was agreed. */
async function trusting(d: Where, work: () => Promise<HorizonContent>): Promise<HorizonContent | undefined> {
  try {
    return await work();
  } catch (e) {
    if (!(e instanceof ApiError && e.key === "error.horizon.trust")) throw e;
    if (await trust(d)) return runTask("horizon.rebuild", { instance: d.id });
  }
}

/** Put something of the catalogue in an instance, or bring it up to date. False when people changed their mind. */
export async function add(d: Where, id: string, started: (task: string) => void): Promise<boolean> {
  const [p, have] = await Promise.all([call("horizon.project", { id, instance: d.id }), call("horizon.mods", { instance: d.id })]);
  if (p.fullAccess && !(await trust(d))) return false;
  const old = have.items.some((m) => m.id === id);
  const now = await trusting(d, async () => {
    const task = await (old ? call("horizon.updateMods", { instance: d.id, ids: [id] }) : call("horizon.add", { instance: d.id, ids: [id] }));
    started(task.id);
    return (await waitTask(task)).result as HorizonContent;
  });
  if (!now) return false;
  const mods = `/instance/${encodeURIComponent(d.id)}/mods`;
  if (now.items.some((m) => m.id === id && m.state === "failed")) toast({ tone: "danger", title: t("rust.addedButFailed", { name: p.name }), action: { label: t("rust.see"), run: () => navigate(mods) } });
  else toast({ tone: "ok", title: t("rust.added", { name: p.name }), action: { label: t("rust.see"), run: () => navigate(mods) } });
  return true;
}

export async function createPack(id: string, name: string, started: (task: string) => void) {
  const task = await call("horizon.createFromPack", { id });
  started(task.id);
  if (task.subject) navigate(`/instance/${encodeURIComponent(task.subject)}`);
  await waitTask(task);
  toast({ tone: "ok", title: t("rust.packReady", { name }) });
}

export async function update(d: InstData, ids: string[] = []) {
  const now = await trusting(d, () => runTask("horizon.updateMods", { instance: d.id, ids }));
  if (now) d.rust.set(now);
}

export async function rebuild(d: InstData) {
  if (!(await trust(d))) return;
  d.rust.set(await runTask("horizon.rebuild", { instance: d.id }));
}

export async function toggle(d: Where, m: HorizonMod, enabled: boolean) {
  if (enabled && m.fullAccess && !(await trust(d))) return;
  d.rust?.set(await call("horizon.toggle", { instance: d.id, file: m.file, enabled }));
}

export async function remove(d: Where, m: HorizonMod) {
  const yes = await confirm({ title: t("rust.removeTitle", { name: m.name }), body: t("rust.removeBody"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" });
  if (!yes) return;
  const now = await runTask("horizon.remove", { instance: d.id, file: m.file });
  d.rust?.set(now);
}

/** Where to look for more: the same place as for every other instance. */
export const browse = (id: string) => navigate(`/discover?instance=${encodeURIComponent(id)}`);
export const aboutMod = (instance: string, id: string) => navigate(`/project/horizon/${encodeURIComponent(id)}?instance=${encodeURIComponent(instance)}`);

export const report = (m: HorizonMod, build: string) => {
  const url = reportUrl(m, build);
  if (url) void openExternal(url);
};
