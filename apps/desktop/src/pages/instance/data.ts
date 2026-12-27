// What the tabs of an instance share: its content, the health of its mods, updates and the last run.
import { type Accessor, createContext, createEffect, createMemo, createSignal, on, onCleanup, useContext } from "solid-js";
import { call, onEvent } from "../../api/client";
import type { CompatReport, ContentItem, ContentUpdate, Graph, HorizonContent, HorizonState, Instance, SessionItem, UpdateReport } from "../../api/types";
import { type Query, useQuery, useRaw } from "../../lib/query";
import { gameOf } from "../../lib/state";
import type { Recommendation } from "./api";
import { toastError } from "../../ui/kit";
import { type Problem, problemsOf } from "./problems";

export interface InstData {
  id: string;
  inst: Accessor<Instance>;
  /** Address of a tab: `at("content/graph")`. */
  at: (tab?: string) => string;
  content: Query<ContentItem[]>;
  item: (path: string) => ContentItem | undefined;
  graph: Query<Graph>;
  hasMods: Accessor<boolean>;
  /** Whether the mods work together, as far as that can be told without starting the game. */
  compat: Query<CompatReport>;
  /** Check again although nothing changed. */
  recheck: () => Promise<void>;
  updates: Query<UpdateReport>;
  /** Updates that "update all" would take. */
  updatable: Accessor<ContentUpdate[]>;
  updateFor: (path: string) => ContentUpdate | undefined;
  advice: Query<Recommendation>;
  problems: Accessor<Problem[]>;
  /** Mods and version of a Rust Edition instance. Empty for the others. */
  rust: Query<HorizonContent>;
  rustState: Query<HorizonState>;
  /** Newest recorded run. */
  last: Accessor<SessionItem | undefined>;
  /** The last run crashed and nobody has looked at it yet. */
  crash: Accessor<SessionItem | undefined>;
  dismissCrash: () => void;
}

const Ctx = createContext<InstData>();
export const InstProvider = Ctx.Provider;
export const useInst = () => useContext(Ctx)!;

export const isMod = (i: ContentItem) => i.entry.kind === "mod";

const seenKey = (id: string) => `pumice.crash.${id}`;
const recall = (k: string) => {
  try {
    return localStorage.getItem(k) ?? "";
  } catch {
    return "";
  }
};

export function createInstData(inst: Accessor<Instance>): InstData {
  const id = inst().id;
  const mine = (e: { type: string; instance?: string | null }) => e.type === "contentChanged" && e.instance === id;
  // The two editions share worlds and packs, but nothing about mods, Java and memory.
  const isRust = inst().game === "horizon";
  const rust = useQuery("horizon.mods", () => isRust && { instance: id }, { on: (e) => mine(e as never), remember: true });
  const rustState = useQuery("horizon.state", () => isRust && { instance: id }, { on: (e) => mine(e as never), remember: true });
  const content = useQuery("content.list", () => ({ instance: id }), { on: (e) => mine(e as never), remember: true });
  const byPath = createMemo(() => new Map(content()?.map((i) => [i.entry.path, i])));
  const hasMods = createMemo(() => !!content()?.some(isMod));
  const graph = useQuery("content.graph", () => hasMods() && { instance: id, nested: false }, { on: (e) => mine(e as never), remember: true });

  // Fast and remembered by the core, so it follows every change, also of files put there by hand.
  const compat = useQuery("compat.check", () => hasMods() && { instance: id }, {
    remember: true,
    on: (e) => mine(e as never) || (e.type === "instancesChanged" && (!e.ids.length || e.ids.includes(id))) || (e.type === "custom" && e.topic === "insight.session"),
  });
  createEffect(on([() => inst().mcVersion, () => inst().loader?.version, () => inst().state], () => void compat.refetch(), { defer: true }));

  // Looking for updates goes to the network, so it only repeats when a version changed, not when a
  // mod is switched off.
  const known = createMemo(() => {
    const list = content()?.filter((i) => i.entry.origin);
    return list && list.map((i) => i.entry.origin!.versionId).sort().join();
  });
  const updates = useQuery("content.checkUpdates", () => !isRust && !!known() && { instance: id }, { remember: true });
  createEffect(on([known, () => inst().mcVersion, () => inst().loader?.kind], ([now]) => now && void updates.refetch(), { defer: true }));
  const live = createMemo(() => (updates()?.updates ?? []).filter((u) => byPath().get(u.path)?.entry.origin?.versionId !== u.version.id && byPath().has(u.path)));
  const forPath = createMemo(() => new Map(live().map((u) => [u.path, u])));

  const advice = useRaw<Recommendation>("tuning.recommend", () => !isRust && { instance: id, _: JSON.stringify([inst().overrides, inst().mcVersion, inst().java]) }, {
    remember: true,
    on: (e) => mine(e as never),
  });
  const sessions = useQuery("stats.sessions", () => ({ instance: id, limit: 1 }), {
    on: (e) => e.type === "game" && e.state.instance === id && (e.state.phase === "exited" || e.state.phase === "crashed"),
  });
  const last = () => sessions()?.items[0];
  // The event comes before the run is in the history, and says enough for the banner.
  const [fresh, setFresh] = createSignal<SessionItem>();
  onCleanup(
    onEvent((e) => {
      if (e.type !== "game" || e.state.instance !== id) return;
      const s = e.state;
      setFresh(s.phase === "crashed" ? { session: s.session, startedAt: s.startedAt, endedAt: s.endedAt ?? Date.now(), crashed: true, visits: [] } : undefined);
    }),
  );
  const [seen, setSeen] = createSignal(recall(seenKey(id)));

  const d: InstData = {
    id,
    inst,
    at: (tab = "") => `/instance/${encodeURIComponent(id)}${tab ? `/${tab}` : ""}`,
    content,
    item: (p) => byPath().get(p),
    graph,
    hasMods,
    compat,
    recheck: async () => {
      await call("compat.check", { instance: id, fresh: true }).then(compat.set, toastError);
    },
    updates,
    updatable: createMemo(() => live().filter((u) => !u.pinned)),
    updateFor: (p) => forPath().get(p),
    advice,
    problems: () => problems(),
    rust,
    rustState,
    last,
    crash: () => {
      const s = fresh() ?? last();
      return s?.crashed && !s.killed && s.session !== seen() && !gameOf(id) ? s : undefined;
    },
    dismissCrash: () => {
      const s = (fresh() ?? last())?.session ?? "";
      setSeen(s);
      try {
        localStorage.setItem(seenKey(id), s);
      } catch {
        /* storage can be unavailable */
      }
    },
  };
  const problems = createMemo(() => (isRust ? [] : problemsOf(d)));
  return d;
}
