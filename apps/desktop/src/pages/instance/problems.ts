// What is wrong with an instance, in the words of its owner, each with something to do about it.
import { call } from "../../api/client";
import type { ContentEntry, Finding, GraphProblem } from "../../api/types";
import { t, tx } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { runTask, waitTask } from "../../lib/state";
import { type IconName, type MenuEntry, toast, toastError } from "../../ui/kit";
import { loaderName } from "../../shell/loaders";
import { apply, fixMenu, mute } from "./compat/act";
import { ICONS, TONES } from "./compat/tones";
import type { InstData } from "./data";
import * as ops from "./ops";
import { limits, newer, range, shortVersion } from "./parts";
import { openVersions } from "./content/versions-state";

export interface Problem {
  id: string;
  tone: "danger" | "warn" | "info";
  icon: IconName;
  text: string;
  /** Files it is about. */
  paths: string[];
  fix?: { label: string; run: () => unknown };
  /** Other ways out. */
  more?: MenuEntry[];
}

/** Search page with this instance as the target. */
export const discover = (id: string, kind = "mod", q = "") => navigate(`/discover?${new URLSearchParams({ kind, instance: id, ...(q ? { q } : {}) })}`);

/** Install what a mod needs, as its own page declares it. Falls back to a search. */
async function installMissing(d: InstData, by: ContentEntry | undefined, wanted: string) {
  const o = by?.origin;
  if (o) {
    const v = await call("content.versions", { provider: o.provider, projectId: o.projectId, instance: d.id });
    const have = new Set((d.content() ?? []).map((i) => i.entry.origin?.projectId));
    const deps = v.versions.find((x) => x.id === o.versionId)?.dependencies.filter((x) => x.kind === "required" && x.projectId && !have.has(x.projectId)) ?? [];
    if (deps.length) {
      const r = await call("content.install", { instance: d.id, items: deps.map((x) => ({ provider: o.provider, projectId: x.projectId! })) });
      if (r.task) await waitTask(r.task);
      return void toast({ tone: "ok", title: t("instance.fixed") });
    }
  }
  discover(d.id, "mod", wanted);
}

function fromGraph(d: InstData, p: GraphProblem): Problem {
  const args = (p.message.args ?? {}) as Record<string, string>;
  const entries = p.paths.map((x) => d.item(x)?.entry).filter((e): e is ContentEntry => !!e);
  const [first, second] = entries;
  const name = args.name ?? first?.name ?? "";
  const other = args.other ?? second?.name ?? "";
  const wanted = p.wanted.length ? range(p.kind === "wrong_minecraft" ? p.wanted : p.wanted.map((v) => shortVersion(v, d.inst().mcVersion))) : "";
  const base: Omit<Problem, "text"> = {
    id: `${p.kind}:${p.mods.join()}:${p.paths.join()}`,
    tone: p.severity === "error" ? "danger" : "warn",
    icon: p.severity === "error" ? "circle-alert" : "triangle-alert",
    paths: p.paths,
  };
  const off = (e: ContentEntry | undefined) => e && { label: t("instance.switchOff", { name: e.name }), icon: "power" as const, onSelect: () => ops.toggle(d, [e], false) };
  const versions = (e: ContentEntry | undefined) => !!e?.origin && { label: t("instance.pickVersionOf", { name: e.name }), icon: "replace" as const, onSelect: () => openVersions(e.path) };
  const updates = p.paths.filter((x) => d.updateFor(x));
  const updateFix = updates.length ? { label: t("instance.updateName", { name: updates.length === 1 ? (d.item(updates[0]!)?.entry.name ?? "") : t("instance.both") }), run: () => ops.update(d, updates) } : undefined;
  const offFix = first && { label: t("instance.switchOff", { name: first.name }), run: () => ops.toggle(d, [first], false) };
  const pickFix = (e: ContentEntry | undefined) => (e?.origin ? { label: t("instance.pickVersion"), run: () => openVersions(e.path) } : undefined);

  switch (p.kind) {
    case "missing": {
      const what = args.other ?? p.mods[1] ?? "";
      return {
        ...base,
        text: t("instance.p_missing", { name, other: what }),
        fix: { label: first?.origin ? t("instance.installIt") : t("instance.findIt"), run: () => installMissing(d, first, what) },
        more: [off(first)],
      };
    }
    case "disabled": {
      const target = d.content()?.find((i) => !i.entry.enabled && (i.entry.name === args.other || i.entry.modIds?.some((m) => p.mods.includes(m))))?.entry;
      return { ...base, text: t("instance.p_disabled", { name, other }), fix: target ? { label: t("instance.switchOn", { name: target.name }), run: () => ops.toggle(d, [target], true) } : offFix, more: [off(first)] };
    }
    case "out_of_range":
      return { ...base, text: t("instance.p_range", { name, other, wanted, have: shortVersion(args.have ?? "", d.inst().mcVersion) }), fix: updateFix ?? pickFix(second) ?? pickFix(first) ?? offFix, more: [versions(second), versions(first), off(first)] };
    case "wrong_minecraft":
      return { ...base, text: t("instance.p_minecraft", { name, wanted, have: d.inst().mcVersion }), fix: updateFix ?? offFix, more: [versions(first), off(first)] };
    case "wrong_loader":
      return { ...base, text: t("instance.p_loader", { name, made: args.made ?? "" }), fix: offFix, more: [versions(first), { label: t("instance.findOther"), icon: "search", onSelect: () => discover(d.id, "mod", name) }] };
    case "duplicate": {
      const sorted = [...entries].sort((a, b) => newer(b.version ?? "", a.version ?? "") || (b.addedAt ?? 0) - (a.addedAt ?? 0));
      return { ...base, text: t("instance.p_duplicate", { name, count: entries.length }), fix: { label: t("instance.keepNewest"), run: () => ops.remove(d, sorted.slice(1)) } };
    }
    case "breaks":
    case "known_incompatible":
      return {
        ...base,
        text: `${t("instance.p_breaks", { name: args.name ?? args.a ?? name, other: args.other ?? args.b ?? other })} ${args.reason ?? args.why ?? ""}`.trim(),
        fix: offFix,
        more: [off(second), versions(first), versions(second)],
      };
    case "damaged":
      return {
        ...base,
        text: t("instance.p_damaged", { name: first?.name ?? name }),
        fix: first && {
          label: first.origin ? t("instance.downloadAgain") : t("common.remove"),
          run: async () => {
            if (!first.origin) return ops.remove(d, [first]);
            await runTask("content.switchVersion", { instance: d.id, path: first.path, versionId: first.origin.versionId });
          },
        },
      };
    default:
      return { ...base, text: tx(p.message) };
  }
}

/** What a finding means, with version limits in words where the mods state them. */
export const sentence = (d: InstData, f: Finding) => (f.problem ? fromGraph(d, f.problem).text : tx(f.message));

function fromFinding(d: InstData, f: Finding): Problem {
  const tone = TONES[f.certainty];
  const first = f.fixes[0];
  return {
    id: f.id,
    tone: tone === "danger" || tone === "warn" ? tone : "info",
    icon: ICONS[f.certainty],
    text: sentence(d, f),
    paths: f.mods.map((m) => m.path),
    fix: first && { label: tx(first.label), run: () => apply(first) },
    more: [
      ...fixMenu(f.fixes.slice(1)),
      { label: t("check.whyShort"), icon: "circle-help", onSelect: () => navigate(d.at("compat")) },
      { label: t("check.mute"), icon: "check", onSelect: () => void mute(d.id, f, true) },
    ],
  };
}

const LOADER_IDS = ["neoforge", "forge", "fabricloader", "fabric-loader", "quilt_loader"];

/** Many mods asking for a newer loader are one problem with one answer. */
function oldLoader(d: InstData, list: GraphProblem[]): Problem {
  const kind = d.inst().loader?.kind;
  const lowest = list.flatMap((p) => p.wanted).map((v) => /\d[\w.+-]*/.exec(v)?.[0] ?? "").sort(newer).at(-1) ?? "";
  const paths = [...new Set(list.flatMap((p) => p.paths))];
  return {
    id: "loader",
    tone: "danger",
    icon: "circle-alert",
    text: t("instance.p_oldLoader", { count: paths.length, loader: loaderName(kind), wanted: limits.newer(lowest), have: d.inst().loader?.version ?? "" }),
    paths,
    fix: { label: t("instance.pickVersion"), run: () => navigate(d.at("settings/version")) },
  };
}

export function problemsOf(d: InstData): Problem[] {
  const out: Problem[] = [];
  const i = d.inst();
  if (i.state === "broken")
    out.push({
      id: "broken",
      tone: "danger",
      icon: "wrench",
      text: t("instance.p_broken"),
      paths: [],
      fix: { label: t("instance.repair"), run: () => runTask("game.install" as never, { instance: d.id, repair: true } as never).catch(toastError) },
    });
  const isOld = (p: GraphProblem | null | undefined): p is GraphProblem => p?.kind === "out_of_range" && LOADER_IDS.includes(p.mods[1] ?? "");
  const report = d.compat();
  // The dependency graph is there a moment earlier, and is all there is when the check cannot run.
  const all = report ? report.findings.flatMap((f) => f.problem ?? []) : (d.graph()?.problems ?? []);
  const old = all.filter(isOld);
  if (old.length) out.push(oldLoader(d, old));
  if (report) out.push(...report.findings.filter((f) => f.certainty !== "information" && !isOld(f.problem)).map((f) => fromFinding(d, f)));
  else out.push(...all.filter((p) => !old.includes(p)).map((p) => fromGraph(d, p)));

  const memory = i.overrides?.memory;
  const warning = d.advice()?.warnings[0];
  if (memory?.mode === "fixed" && warning)
    out.push({
      id: "memory",
      tone: "warn",
      icon: "memory-stick",
      text: tx(warning),
      paths: [],
      fix: { label: t("instance.memoryAuto"), run: () => call("instances.update", { id: d.id, overrides: { ...i.overrides, memory: null } }) },
    });

  const items = d.content() ?? [];
  const shaders = items.some((x) => x.entry.kind === "shaderpack" && x.entry.enabled);
  const loader = items.find((x) => x.entry.kind === "mod" && x.entry.modIds?.some((m) => ["iris", "oculus", "optifine", "canvas"].includes(m)));
  if (shaders && i.loader?.kind !== "optifine" && !loader?.entry.enabled)
    out.push({
      id: "shaders",
      tone: "warn",
      icon: "sun",
      text: t(loader ? "instance.p_shadersOff" : "instance.p_shaders", { name: loader?.entry.name ?? "" }),
      paths: [],
      fix: loader
        ? { label: t("instance.switchOn", { name: loader.entry.name }), run: () => ops.toggle(d, [loader.entry], true) }
        : {
            label: t("instance.p_shadersFix"),
            run: async () => {
              const s = await call("content.shaderSupport", { instance: d.id });
              if (!s.suggestions.length) return void toast({ tone: "info", title: tx(s.message) });
              const r = await call("content.install", { instance: d.id, items: s.suggestions.map((x) => ({ provider: x.provider, projectId: x.projectId, versionId: x.versionId })) });
              if (r.task) await waitTask(r.task);
            },
          },
    });
  return out;
}
