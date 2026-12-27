// What the pages of the texture pack editor share.
import { ApiError, call } from "../../../api/client";
import type { PackCategory, StudioBuilt, StudioDraftInfo } from "../../../api/types";
import { t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instanceById, waitTask } from "../../../lib/state";
import { toast, toastError } from "../../../ui/kit";
import { assetName } from "../merge/model";

export const base = "/tools/textures";
export const draftPath = (id: string, edit?: string) => `${base}/${encodeURIComponent(id)}${edit ? `?edit=${encodeURIComponent(edit)}` : ""}`;
export const open = (id: string, edit?: string) => navigate(draftPath(id, edit));
export const touched = (e: { type: string }) => e.type === "custom" && (e as { topic?: string }).topic === "studio";

/** Kinds of pictures, in the order people look for them. */
export const KINDS: PackCategory[] = ["block", "item", "entity", "gui", "environment", "particle", "painting", "font", "optifine", "other"];

export const fileUrl = (id: string, side: "now" | "was", path: string, query: string) => `/studio/${encodeURIComponent(id)}/${side}/${path.split("/").map(encodeURIComponent).join("/")}?${query}`;
export const full = (path: string) => (path.startsWith("assets/") || path === "pack.png" ? path : `assets/${path}`);
export const nameOf = (path: string) => (path === "pack.png" ? t("tools.tex.icon") : assetName(full(path)));

/** Copy a pack into the editor and go there. The pack itself stays as it is. */
export async function editCopy(path: string, from: { instance?: string; name?: string; mcVersion?: string }) {
  const d = await call("studio.open", { path, instance: from.instance, name: from.name, mcVersion: from.mcVersion });
  toast({ tone: "ok", title: t("tools.tex.copied"), body: t("tools.tex.copiedBody") });
  open(d.id);
}

/** Put the pack into an instance, in the place of the one it was made from. */
export async function install(d: StudioDraftInfo, instance: string, enable: boolean): Promise<StudioBuilt> {
  const done = (await waitTask(await call("studio.install", { id: d.id, instance, enable }))).result as StudioBuilt;
  const original = enable && d.original && d.instance === instance && d.original !== done.file ? `resourcepacks/${d.original}` : undefined;
  let off = false;
  if (original)
    try {
      const list = await call("content.list", { instance });
      if (list.some((i) => i.entry.path === original && i.entry.enabled)) {
        await call("content.toggle", { instance, paths: [original], enabled: false });
        off = true;
      }
    } catch (e) {
      // Without this the original only stays in the list; the game uses the new one.
      if (!(e instanceof ApiError)) throw e;
    }
  toast({
    tone: "ok",
    title: t(enable ? "tools.tex.installedOn" : "tools.tex.installed", { name: d.name, instance: instanceById(instance)?.name ?? "" }),
    body: done.wrongVersion ? t("tools.tex.otherVersion") : off ? t("tools.tex.originalOff") : undefined,
    ms: 9000,
    action: {
      label: t("common.undo"),
      run: async () => {
        try {
          if (off) await call("content.toggle", { instance, paths: [original!], enabled: true });
          await call("respack.undo", { token: done.undo! });
          toast({ tone: "ok", title: t("tools.tex.undone") });
        } catch (e) {
          toastError(e);
        }
      },
    },
  });
  return done;
}
