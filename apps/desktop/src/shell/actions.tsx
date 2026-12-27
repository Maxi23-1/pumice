// Things that can be done to an instance from several places.
import { call, callRaw } from "../api/client";
import type { Instance } from "../api/types";
import { t } from "../lib/i18n";
import { navigate, segments } from "../lib/router";
import { gameOf, setSettings, waitTask } from "../lib/state";
import { toTrash } from "../lib/trash";
import { changeCover, changeIcon } from "./looks";
import { mayPlay } from "../pages/instance/compat/gate";
import { confirm, type MenuEntry, prompt, toast, toastError } from "../ui/kit";

export type Target = { type: "world"; folder: string } | { type: "server"; address: string };

/** Start the game. Installs or repairs first when needed. */
export async function play(id: string, target?: Target) {
  try {
    if (!(await mayPlay(id))) return;
    await callRaw("game.launch", { instance: id, ...(target ? { target } : {}) });
  } catch (e) {
    toastError(e);
  }
}

export async function stop(id: string) {
  const g = gameOf(id);
  if (!g) return;
  const yes = await confirm({ title: t("shell.stopTitle"), body: t("shell.stopBody"), confirm: t("common.stop"), tone: "danger", icon: "circle-stop" });
  if (yes) await callRaw("game.kill", { session: g.session });
}

export async function duplicate(i: Instance) {
  const name = await prompt({ title: t("shell.duplicateTitle"), label: t("shell.name"), value: `${i.name} 2`, confirm: t("common.duplicate") });
  if (!name) return;
  await waitTask(await call("instances.duplicate", { id: i.id, name, withoutPersonalData: false }));
  toast({ tone: "ok", title: t("shell.duplicated", { name }) });
}

export async function rename(i: Instance) {
  const name = await prompt({ title: t("shell.renameTitle"), label: t("shell.name"), value: i.name, confirm: t("common.rename") });
  if (name) await call("instances.update", { id: i.id, name });
}

export async function remove(i: Instance) {
  let forGood = false;
  const yes = await confirm({
    title: t("shell.deleteTitle", { name: i.name }),
    body: t("shell.deleteBody"),
    confirm: t("shell.moveToTrash"),
    icon: "trash-2",
    other: { label: t("shell.deleteForGood"), icon: "x", run: () => (forGood = true) },
  });
  if (forGood) await removeForGood(i);
  else if (yes) await toBin(i);
}

/** Can be taken back from the trash of the system, so there is no question. */
export async function toBin(i: Instance) {
  if (!(await toTrash("instances.delete", { id: i.id }))) return;
  leave(i);
  toast({ tone: "ok", title: t("shell.trashed", { name: i.name }) });
}

/** Without the trash, which people with full disks want to skip. */
export async function removeForGood(i: Instance) {
  const yes = await confirm({
    title: t("shell.deleteForGoodTitle", { name: i.name }),
    body: t("shell.deleteForGoodBody"),
    confirm: t("shell.deleteForGood"),
    tone: "danger",
    icon: "trash-2",
  });
  if (!yes) return;
  await callRaw("instances.delete", { id: i.id, permanent: true });
  leave(i);
  toast({ tone: "ok", title: t("shell.deletedForGood", { name: i.name }) });
}

/** The page of something that is gone. */
function leave(i: Instance) {
  if (segments()[0] === "instance" && segments()[1] === i.id) navigate("/", { replace: true });
}

export const openFolder = (id: string, sub = "") => call("instances.openFolder", { id, sub }).catch(toastError);

export function instanceMenu(i: Instance): MenuEntry[] {
  const at = `/instance/${encodeURIComponent(i.id)}`;
  const running = !!gameOf(i.id);
  return [
    running
      ? { label: t("common.stop"), icon: "circle-stop", onSelect: () => stop(i.id) }
      : { label: t("common.play"), icon: "play", onSelect: () => play(i.id) },
    { label: t("common.open"), icon: "arrow-right", onSelect: () => navigate(at) },
    { label: t("shell.instanceSettings"), icon: "settings-2", onSelect: () => navigate(`${at}/settings`) },
    { separator: true },
    { label: i.pinned ? t("shell.unpin") : t("shell.pin"), icon: i.pinned ? "pin-off" : "pin", onSelect: () => call("instances.update", { id: i.id, pinned: !i.pinned }) },
    { label: t("common.rename"), icon: "pencil", onSelect: () => rename(i) },
    { label: t("shell.changeIcon"), icon: "smile", onSelect: () => changeIcon(i.id) },
    { label: t("shell.changeCover"), icon: "image", onSelect: () => changeCover(i.id) },
    { label: t("shell.changeVersion"), icon: "arrow-up-down", disabled: running, onSelect: () => navigate(`${at}/settings/version`) },
    { label: t("common.duplicate"), icon: "copy", onSelect: () => duplicate(i) },
    // What friends would get is a list of Java mods.
    i.game !== "horizon" && { label: t("shell.share"), icon: "share-2", onSelect: () => navigate(`${at}/share`) },
    { label: t("common.openFolder"), icon: "folder-open", onSelect: () => openFolder(i.id) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: running, onSelect: () => remove(i) },
  ];
}

/** The same menu, opened from the picture on top: what people want there is another picture. */
export const coverMenu = (i: Instance, items = instanceMenu(i)): MenuEntry[] => [{ label: t("shell.changeCover"), icon: "image", onSelect: () => changeCover(i.id) }, { separator: true }, ...items.filter((x) => !(x && "icon" in x && x.icon === "image"))];

/** Record the statement of ownership that unlocks offline accounts in builds without sign-in. */
export const declareOwnership = () => setSettings({ ownsGame: true });
