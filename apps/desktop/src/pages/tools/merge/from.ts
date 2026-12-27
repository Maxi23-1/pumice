// Ways into the merger from the resource packs of an instance.
import { call } from "../../../api/client";
import { t } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instanceById } from "../../../lib/state";
import { toast, toastError } from "../../../ui/kit";
import { packName } from "./model";

/** Open the merger with these packs in it. `path` is the one in the list of the instance. */
export async function mergePacks(instance: string, packs: { path: string; name: string }[]) {
  const name = packs.length === 2 ? packs.map((p) => packName(p.name)).join(" + ") : t("tools.merge.mixOf", { name: packs.length === 1 ? packName(packs[0]!.name) : (instanceById(instance)?.name ?? "") });
  try {
    const r = await call("respack.fromInstance", { instance, name: name.slice(0, 60), files: packs.map((p) => p.path) });
    if (r.skipped.length) toast({ tone: "warn", title: t("tools.merge.unreadableCount", { count: r.skipped.length }) });
    navigate(`/tools/merge/${encodeURIComponent(r.project.id)}${packs.length === 1 ? "?add=1" : ""}`);
  } catch (e) {
    toastError(e);
  }
}
