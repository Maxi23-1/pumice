// State of one merge project: the packs, the rules, and the plan page by page.
import { createEffect, createMemo, createSignal, on } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { call } from "../../../api/client";
import type { PackCategory, RespackAsset, RespackAssetState, RespackOutput, RespackPlan, RespackPlanFilter, RespackProject, RespackRule } from "../../../api/types";
import { hasKey, t } from "../../../lib/i18n";
import { useEvent } from "../../../lib/query";
import { type IconName, toastError } from "../../../ui/kit";

export const PAGE = 200;

/** The kinds of files, in the order a player cares about them. */
export const CATEGORIES: { id: PackCategory; icon: IconName; patterns: string[] }[] = [
  { id: "block", icon: "box", patterns: ["assets/*/textures/block/", "assets/*/textures/blocks/"] },
  { id: "item", icon: "sword", patterns: ["assets/*/textures/item/", "assets/*/textures/items/"] },
  { id: "entity", icon: "user-round", patterns: ["assets/*/textures/entity/", "assets/*/textures/models/", "assets/*/textures/trims/"] },
  { id: "gui", icon: "layout-template", patterns: ["assets/*/textures/gui/", "assets/*/textures/mob_effect/", "assets/*/textures/map/"] },
  { id: "environment", icon: "sun", patterns: ["assets/*/textures/environment/", "assets/*/textures/colormap/", "assets/*/textures/misc/", "assets/*/textures/effect/"] },
  { id: "particle", icon: "sparkles", patterns: ["assets/*/textures/particle/", "assets/*/particles/"] },
  { id: "painting", icon: "image", patterns: ["assets/*/textures/painting/"] },
  { id: "sounds", icon: "volume-2", patterns: ["assets/*/sounds/"] },
  { id: "font", icon: "type", patterns: ["assets/*/textures/font/", "assets/*/font/"] },
  { id: "lang", icon: "languages", patterns: ["assets/*/lang/"] },
  { id: "models", icon: "shapes", patterns: ["assets/*/models/", "assets/*/items/", "assets/*/equipment/"] },
  { id: "blockstates", icon: "blocks", patterns: ["assets/*/blockstates/"] },
  { id: "optifine", icon: "puzzle", patterns: ["assets/*/optifine/", "assets/*/mcpatcher/", "assets/*/citresewn/", "assets/*/continuity/"] },
  { id: "shaders", icon: "wand", patterns: ["assets/*/shaders/", "assets/*/post_effect/"] },
  { id: "other", icon: "file", patterns: [] },
];
export const categoryIcon = (id: PackCategory) => CATEGORIES.find((c) => c.id === id)?.icon ?? "file";

/** `assets/minecraft/textures/block/oak_log_top.png` reads "Oak log top". */
export function assetName(path: string): string {
  const base = path.slice(path.lastIndexOf("/") + 1);
  const known = `tools.merge.file_${base.replace(/\W/g, "_")}`;
  if (hasKey(known)) return t(known);
  const stem = base.replace(/\.mcmeta$/, "").replace(/\.\w+$/, "").replace(/[_-]+/g, " ").trim();
  return stem ? stem[0]!.toUpperCase() + stem.slice(1) : base;
}

/** Where a file lives, in words: "Blocks", "Blocks, chest folder", with the mod when it is not the game. */
export function assetPlace(a: Pick<RespackAsset, "path" | "category">): string {
  const parts = a.path.split("/");
  const mod = parts[0] === "assets" && parts[1] !== "minecraft" ? parts[1] : undefined;
  const folder = parts.slice(4, -1).join(" ").replace(/_/g, " ");
  return [t(`tools.merge.cat_${a.category}`), mod, folder].filter(Boolean).join(" · ");
}
export const folderOf = (path: string) => path.slice(0, path.lastIndexOf("/") + 1);
export const folderName = (path: string) => {
  const parts = folderOf(path).split("/").filter(Boolean);
  return (parts[parts.length - 1] ?? "").replace(/_/g, " ");
};

/** Pack names are file names, often with colour codes, versions and underscores. */
export const packName = (name: string) => name.replace(/§./g, "").replace(/_/g, " ").replace(/\s+/g, " ").trim() || name;

const isPattern = (p: string) => p.endsWith("/") || /[*?]/.test(p);
const regexOf = (p: string) =>
  new RegExp(`^${p.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*\*/g, "\0").replace(/\*/g, "[^/]*").replace(/\?/g, "[^/]").replace(/\0/g, ".*")}${p.endsWith("/") ? ".*" : ""}$`);

export type View = "conflict" | "merged" | "all" | "left_out";

interface Past {
  sources: string[];
  overrides: RespackRule[];
  excluded: string[];
}

export function createMerge(id: () => string) {
  const [store, setStore] = createStore<{ project?: RespackProject; missing: boolean; pages: Record<number, RespackAsset[]> }>({ missing: false, pages: {} });
  const [plan, setPlan] = createSignal<RespackPlan>();
  const [error, setError] = createSignal<unknown>();
  const [busy, setBusy] = createSignal(0);
  const [rev, setRev] = createSignal(0);
  const [filter, setFilterSignal] = createSignal<{ view: View; category?: PackCategory; text: string; source?: number }>({ view: "conflict", text: "" });
  const [past, setPast] = createSignal<Past[]>([]);
  const stamps = new Map<number, number>();

  const project = () => store.project;
  const setProject = (p: RespackProject) => setStore("project", reconcile(p, { key: "id" }));

  const load = async () => {
    try {
      const p = (await call("respack.projects")).find((x) => x.id === id());
      if (!p) return setStore("missing", true);
      setProject(p);
      setRev((n) => n + 1);
    } catch (e) {
      setError(e);
    }
  };
  createEffect(
    on(id, () => {
      setStore({ project: undefined, missing: false, pages: {} });
      setPlan();
      setPast([]);
      stamps.clear();
      void load();
    }),
  );

  // Writes go out one after the other: each one carries the complete list of rules.
  let chain: Promise<unknown> = Promise.resolve();
  let mine = 0;
  const send = (patch: Partial<Omit<Parameters<typeof call<"respack.update">>[1], "id">>) => {
    mine++;
    setBusy((n) => n + 1);
    const run = chain.then(async () => {
      const p = await call("respack.update", { id: id(), ...patch });
      if (mine === 1) setProject(p);
    });
    chain = run
      .catch((e) => {
        toastError(e);
        return load();
      })
      .finally(() => {
        mine--;
        setBusy((n) => n - 1);
        setRev((n) => n + 1);
      });
    return run;
  };
  useEvent((e) => {
    if (e.type === "custom" && e.topic === "respack.projects" && (e.payload as { id: string }).id === id() && !mine) void load();
  });

  const params = (offset: number): RespackPlanFilter => {
    const f = filter();
    const state: RespackAssetState | undefined = f.view === "all" ? undefined : f.view;
    return { state, category: f.category, text: f.text, source: f.source, offset, limit: PAGE };
  };
  let ticket = 0;
  const fetchPage = async (page: number) => {
    const at = rev();
    if (stamps.get(page) === at || !store.project) return;
    stamps.set(page, at);
    const mineNow = ticket;
    try {
      const r = await call("respack.plan", { id: id(), filter: params(page * PAGE) });
      if (mineNow !== ticket) return;
      setStore("pages", page, reconcile(r.assets, { key: "path" }));
      if (at === rev()) setPlan(r);
      setError(undefined);
    } catch (e) {
      stamps.delete(page);
      if (mineNow === ticket) setError(e);
    }
  };
  // The first page also carries the totals, so it is always kept fresh.
  createEffect(on([rev, () => !!store.project], () => void fetchPage(0)));
  createEffect(
    on(
      filter,
      () => {
        ticket++;
        stamps.clear();
        setStore("pages", reconcile({}));
        void fetchPage(0);
      },
      { defer: true },
    ),
  );

  const remember = () => {
    const p = store.project!;
    setPast((l) => [...l.slice(-49), { sources: (p.sources ?? []).map((s) => s.path), overrides: [...(p.overrides ?? [])], excluded: [...(p.excluded ?? [])] }]);
  };
  const setRules = (overrides: RespackRule[]) => {
    remember();
    setStore("project", "overrides", overrides);
    return send({ overrides });
  };
  const rules = () => store.project?.overrides ?? [];
  const sourceId = (i: number) => store.project!.sources![i]!.id;

  return {
    project,
    missing: () => store.missing,
    plan,
    error,
    rev,
    working: () => busy() > 0,
    filter,
    setFilter: (p: Partial<ReturnType<typeof filter>>) => setFilterSignal((f) => ({ ...f, ...p })),
    /** Row number `i` of the current list. Asks for its page when it is not there yet. */
    row(i: number): RespackAsset | undefined {
      const page = Math.floor(i / PAGE);
      return store.pages[page]?.[i % PAGE];
    },
    need(i: number) {
      rev();
      void fetchPage(Math.floor(i / PAGE));
    },
    retry: () => {
      setError(undefined);
      stamps.clear();
      void load();
    },

    /** Take one file from a pack. Goes back to "the top pack wins" when that gives the same. */
    pick(a: RespackAsset, index: number, source: number) {
      const others = rules().filter((r) => r.pattern !== a.path);
      const natural = a.candidates.find((c) => !c.hidden)?.source === source && !others.some((r) => isPattern(r.pattern) && regexOf(r.pattern).test(a.path));
      if (a.winners.length === 1 && a.winners[0] === source && natural === (others.length === rules().length)) return;
      if (a.state === "conflict") setStore("pages", Math.floor(index / PAGE), index % PAGE, { winners: [source], rule: natural ? null : others.length });
      void setRules(natural ? others : [...others, { pattern: a.path, source: sourceId(source) }]);
    },
    /** Take a folder or a whole kind of files from a pack, dropping older choices inside it. */
    pickMany(patterns: string[], source: number) {
      const tests = patterns.map(regexOf);
      const kept = rules().filter((r) => !patterns.includes(r.pattern) && !tests.some((x) => x.test(r.pattern)));
      return setRules([...kept, ...patterns.map((pattern) => ({ pattern, source: sourceId(source) }))]);
    },
    dropRules: (list: RespackRule[]) => setRules(rules().filter((r) => !list.some((x) => x.pattern === r.pattern))),
    exclude(pattern: string, on: boolean) {
      remember();
      const next = (store.project?.excluded ?? []).filter((x) => x !== pattern);
      if (on) next.push(pattern);
      setStore("project", "excluded", next);
      return send({ excluded: next });
    },
    move(from: number, to: number) {
      remember();
      const list = [...store.project!.sources!];
      list.splice(to, 0, ...list.splice(from, 1));
      setStore("project", "sources", reconcile(list, { key: "id" }));
      return send({ sources: list.map((s) => s.path) });
    },
    addSources(paths: string[]) {
      const have = (store.project!.sources ?? []).map((s) => s.path);
      const fresh = paths.filter((p) => !have.some((h) => h.toLowerCase() === p.toLowerCase()));
      if (!fresh.length) return Promise.resolve();
      remember();
      return send({ sources: [...fresh, ...have] });
    },
    removeSource(i: number) {
      remember();
      const gone = sourceId(i);
      const list = store.project!.sources!.filter((_, n) => n !== i);
      const overrides = rules().filter((r) => r.source !== gone);
      if (filter().source !== undefined) setFilterSignal((f) => ({ ...f, source: undefined }));
      setStore("project", { sources: list, overrides });
      const output = store.project!.output?.icon === gone ? { ...store.project!.output, icon: null } : undefined;
      return send({ sources: list.map((s) => s.path), overrides, ...(output ? { output } : {}) });
    },
    setOutput(patch: Partial<RespackOutput>) {
      const output = { ...store.project!.output, ...patch };
      setStore("project", "output", output);
      return send({ output });
    },
    rename: (name: string) => send({ name }),
    retarget: (mcVersion: string) => send({ target: { mcVersion } }),
    canUndo: () => past().length > 0,
    undo() {
      const last = past().at(-1);
      if (!last) return;
      setPast((l) => l.slice(0, -1));
      setStore("project", { overrides: last.overrides, excluded: last.excluded });
      return send(last);
    },
    /** How the rules read to a person, one line per choice. */
    choices: createMemo(() => {
      const list: { key: string; label: string; place: string; source: string; rules: RespackRule[]; many: boolean }[] = [];
      for (const r of rules()) {
        const cat = CATEGORIES.find((c) => c.patterns.includes(r.pattern));
        const last = list.at(-1);
        if (cat && last?.key === `cat:${cat.id}` && last.source === r.source) last.rules.push(r);
        else if (cat) list.push({ key: `cat:${cat.id}`, label: t("tools.merge.allOf", { what: t(`tools.merge.cat_${cat.id}`) }), place: "", source: r.source, rules: [r], many: true });
        else if (isPattern(r.pattern)) list.push({ key: r.pattern, label: t("tools.merge.folderOf", { name: folderName(r.pattern) }), place: r.pattern, source: r.source, rules: [r], many: true });
        else list.push({ key: r.pattern, label: assetName(r.pattern), place: r.pattern, source: r.source, rules: [r], many: false });
      }
      return list;
    }),
  };
}
export type Merge = ReturnType<typeof createMerge>;
