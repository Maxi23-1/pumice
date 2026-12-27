// Right-click menus for things that are shown outside their own page. Their code is only fetched when
// somebody asks for it, so the start page stays small.
import { call } from "../api/client";
import type { RecentTarget, Screenshot } from "../api/types";
import { t } from "../lib/i18n";
import { navigate } from "../lib/router";
import { instanceById } from "../lib/state";
import type { MenuEntry } from "../ui/kit";
import { play } from "./actions";

export async function shotMenu(s: Screenshot): Promise<MenuEntry[]> {
  const g = await import("../pages/gallery/shots");
  const owner = instanceById(s.instance);
  const favorite = (on: boolean) => call("screenshots.favorite", { items: [{ instance: s.instance, file: s.file }], favorite: on });
  return [
    { label: t("common.open"), icon: "maximize-2", onSelect: () => navigate(`/gallery?instance=${encodeURIComponent(s.instance)}&open=${encodeURIComponent(s.file)}`) },
    { label: t("gallery.copy"), icon: "copy", onSelect: () => g.copyShot(s) },
    g.canShare() && { label: t("gallery.share"), icon: "share-2", onSelect: () => g.shareShot(s) },
    { label: t(s.favorite ? "gallery.unfavourite" : "gallery.favourite"), icon: "heart", onSelect: () => favorite(!s.favorite) },
    { separator: true },
    { label: t("gallery.export"), icon: "folder-output", onSelect: () => g.exportShots([s]) },
    { label: t("common.openFolder"), icon: "folder-open", onSelect: () => g.showFolder(s) },
    !!owner && { label: t("gallery.banner", { name: owner.name }), icon: "image-plus", onSelect: () => g.setBanner(s, s.instance) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => void g.removeShots([s]) },
  ];
}

export async function worldMenuOf(instance: string, folder: string): Promise<MenuEntry[]> {
  const [{ worldMenu }, list] = await Promise.all([import("../pages/worlds/actions"), call("worlds.list", { instance })]);
  const w = list.find((x) => x.folder === folder);
  return w ? [...worldMenu(w), ...openInstance(instance)] : openInstance(instance);
}

export async function serverMenuOf(address: string, preferred?: string): Promise<MenuEntry[]> {
  const [a, list] = await Promise.all([import("../pages/servers/dialogs"), call("servers.overview", {})]);
  const s = list.find((x) => x.address === address);
  const id = preferred ?? s?.instances[0];
  return [
    !!id && { label: t("common.play"), icon: "play", onSelect: () => play(id, { type: "server", address }) },
    !!s && { label: t("servers.playWithOther"), icon: "gamepad-2", onSelect: () => a.chooseInstance(s) },
    { label: t("servers.copyAddress"), icon: "clipboard", onSelect: () => a.copyAddress(address) },
    { separator: true },
    !!s && { label: t("common.edit"), icon: "pencil", onSelect: () => a.editServer(s) },
    !!s && { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => a.removeServer(s, s.instances) },
    ...(preferred ? openInstance(preferred) : []),
  ];
}

export const recentMenu = (r: RecentTarget) => (r.kind === "world" ? worldMenuOf(r.instance, r.target) : serverMenuOf(r.target, r.instance));

const openInstance = (id: string): MenuEntry[] => {
  const i = instanceById(id);
  return i ? [{ separator: true }, { label: t("shell.openInstance", { name: i.name }), icon: "box", onSelect: () => navigate(`/instance/${encodeURIComponent(id)}`) }] : [];
};
