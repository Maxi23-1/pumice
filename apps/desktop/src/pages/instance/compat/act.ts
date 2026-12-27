// What the buttons of a finding do. Every fix is a method of the core with its parameters.
import { call, callRaw } from "../../../api/client";
import type { CompatReport, Finding, CompatFix, CompatFixed, TaskInfo } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { waitTask } from "../../../lib/state";
import { type IconName, type MenuEntry, type Status, toast, toastError } from "../../../ui/kit";

export const TONES: Record<Finding["certainty"], Status> = { will_crash: "danger", probably: "warn", may_misbehave: "warn", information: "info" };
export const ICONS: Record<Finding["certainty"], IconName> = { will_crash: "circle-alert", probably: "triangle-alert", may_misbehave: "circle-help", information: "info" };
export const FIX_ICONS: Record<CompatFix["kind"], IconName> = { fit: "wand-sparkles", install: "download", enable: "power", disable: "power", setting: "settings-2", download: "refresh-cw" };

/** Do it, and say what was done. */
export async function apply(f: CompatFix): Promise<boolean> {
  try {
    const r = await callRaw(f.method, f.params);
    if (f.kind === "fit" || f.kind === "install" || f.kind === "download") {
      const done = (await waitTask(r as TaskInfo)).result as Partial<CompatFixed> | undefined;
      toast({ tone: "ok", title: done?.done?.length ? done.done.map(tx).join(" ") : t("instance.fixed") });
    }
    return true;
  } catch (e) {
    toastError(e);
    return false;
  }
}

/** Solve these findings, or everything that stops the game from starting. */
export async function applyAll(instance: string, findings: string[] = []): Promise<CompatReport | undefined> {
  try {
    const r = (await waitTask(await call("compat.fix", { instance, findings }))).result as CompatFixed;
    if (r.done.length) toast({ tone: "ok", title: t("check.done", { count: r.done.length }), body: r.done.map(tx).join(" ") });
    return r.report;
  } catch (e) {
    toastError(e);
  }
}

export async function mute(instance: string, f: Finding, muted: boolean) {
  try {
    const r = await call("compat.mute", { instance, finding: f.id, muted });
    if (muted) toast({ tone: "ok", title: t("check.mutedToast"), action: { label: t("common.undo"), run: () => void mute(instance, f, false) } });
    return r;
  } catch (e) {
    toastError(e);
  }
}

export const fixMenu = (list: CompatFix[]): MenuEntry[] => list.map((x) => ({ label: tx(x.label), icon: FIX_ICONS[x.kind], onSelect: () => void apply(x) }));
