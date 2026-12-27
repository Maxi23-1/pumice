// State shared by every page: settings, instances, accounts, running games and tasks. Loaded once,
// kept fresh by events.
import { batch, createMemo, createRoot, createSignal } from "solid-js";
import { createStore, produce, reconcile } from "solid-js/store";
import { ApiError, assetUrl, call, callRaw, type Method, onEvent, type Params, type Yields } from "../api/client";
import type { GameState, Instance, LogLine, Settings, TaskInfo } from "../api/types";
import { applyLook, type Look, onSystemMode } from "../theme/apply";
import { BUILTIN, type Theme } from "../theme/themes";
import { mark } from "./marks";
import { language, resolveLanguage, setLanguage } from "./i18n";

// ---- settings ------------------------------------------------------------------------------

export const NAV = ["home", "discover", "worlds", "servers", "wardrobe", "gallery", "insights", "tools"] as const;
export type NavId = (typeof NAV)[number];
export const HOME_SECTIONS = ["hero", "jump", "library"] as const;
export type HomeSection = (typeof HOME_SECTIONS)[number];

/** The part of the settings owned by the UI. Every field has a default, so old files keep working. */
export interface UiSettings {
  theme: string;
  mode: "auto" | "dark" | "light";
  accent: string | null;
  density: "compact" | "cozy" | "roomy";
  motion: "full" | "off";
  scale: number;
  dock: { side: "left" | "right" | "bottom" | "top"; names: boolean; order: NavId[]; hidden: NavId[]; pins: boolean };
  home: { sections: HomeSection[]; view: "grid" | "list" | "covers"; sort: "played" | "name" | "created" | "time"; group: "none" | "group" | "loader" | "version" };
  /** Use button and background textures read from the user's own copy of the game. */
  gameTextures: boolean;
  filterPresets: { id: string; name: string; kind: string; filters: Record<string, unknown> }[];
}

export const UI_DEFAULTS: UiSettings = {
  theme: "pumice",
  mode: "auto",
  accent: null,
  density: "cozy",
  motion: "full",
  scale: 1,
  dock: { side: "left", names: false, order: [...NAV], hidden: [], pins: true },
  home: { sections: ["hero", "jump", "library"], view: "grid", sort: "played", group: "none" },
  gameTextures: false,
  filterPresets: [],
};

const [settings, setSettingsStore] = createStore<{ value?: Settings }>({});
export const appSettings = () => settings.value;

const merged = createRoot(() =>
  createMemo<UiSettings>(() => {
    const saved = (settings.value?.ui ?? {}) as Partial<UiSettings>;
    const dock = { ...UI_DEFAULTS.dock, ...saved.dock };
    // Destinations added in a newer version appear at the end instead of going missing.
    dock.order = [...dock.order.filter((n) => NAV.includes(n)), ...NAV.filter((n) => !dock.order.includes(n))];
    return { ...UI_DEFAULTS, ...saved, dock, home: { ...UI_DEFAULTS.home, ...saved.home } };
  }),
);
export const ui = merged;

/** Change UI settings. Applies at once and saves in the background. */
export async function setUi(patch: { [K in keyof UiSettings]?: UiSettings[K] extends object ? Partial<UiSettings[K]> | null : UiSettings[K] }) {
  const next: Record<string, unknown> = { ...(settings.value?.ui as object) };
  for (const [k, v] of Object.entries(patch)) {
    next[k] = v && typeof v === "object" && !Array.isArray(v) ? { ...(ui()[k as keyof UiSettings] as object), ...v } : v;
  }
  setSettingsStore("value", (s) => (s ? { ...s, ui: next } : s));
  refreshLook();
  await call("settings.update", { patch: { ui: next } });
}

export async function setSettings(patch: Record<string, unknown>) {
  const v = await call("settings.update", { patch });
  setSettingsStore("value", reconcile(v));
}

// ---- themes --------------------------------------------------------------------------------

const [userThemes, setUserThemes] = createSignal<Theme[]>([]);
export const themes = () => [...BUILTIN, ...userThemes()];
export const themeById = (id: string) => themes().find((x) => x.id === id) ?? BUILTIN[0]!;

export const look = (): Look => ({ theme: themeById(ui().theme), mode: ui().mode, accent: ui().accent, gameTextures: ui().gameTextures });

/** Preview a look without saving it. Call `refreshLook()` to go back. */
export function previewLook(patch: Partial<Look>) {
  applyLook({ ...look(), ...patch });
}

export function refreshLook() {
  const root = document.documentElement;
  const u = ui();
  root.dataset.density = u.density;
  root.dataset.motion = u.motion;
  root.style.setProperty("--p-scale", String(u.scale));
  return applyLook(look());
}

/** Read the user's themes, and the CSS of the active one, which the list leaves out. */
export async function loadThemes() {
  try {
    const { themes: list } = await call("themes.list");
    const active = ui().theme;
    const full = await Promise.all(
      list.map(async (x): Promise<Theme> => {
        const css = x.id === active && x.hasCss ? (await call("themes.get", { id: x.id, assetTemplate: assetUrl("{path}") })).css : undefined;
        return { ...x, plugin: x.plugin ?? undefined, pumiceTheme: 1, css } as Theme;
      }),
    );
    setUserThemes(full);
  } catch {
    setUserThemes([]);
  }
}

/** Switch theme, taking the layout it suggests only when asked to. */
export async function chooseTheme(id: string) {
  await setUi({ theme: id });
  if (!BUILTIN.some((b) => b.id === id)) {
    await loadThemes();
    refreshLook();
  }
}

// ---- instances, games, tasks ---------------------------------------------------------------

const [instanceStore, setInstanceStore] = createStore<{ list: Instance[]; loaded: boolean }>({ list: [], loaded: false });
export const instances = () => instanceStore.list;
export const instancesLoaded = () => instanceStore.loaded;
export const instanceById = (id: string | undefined | null) => instanceStore.list.find((i) => i.id === id);

export async function loadInstances(asked = call("instances.list")) {
  const list = await asked;
  // `reconcile` keeps untouched cards mounted, so a change to one instance redraws only that one.
  batch(() => {
    setInstanceStore("list", reconcile(list, { key: "id" }));
    setInstanceStore("loaded", true);
  });
}

const [games, setGames] = createStore<Record<string, GameState>>({});
export const runningGames = () => Object.values(games).filter((g) => g && !["exited", "crashed"].includes(g.phase));
export const gameOf = (instance: string) => runningGames().find((g) => g.instance === instance);

const [taskMap, setTaskMap] = createStore<Record<string, TaskInfo>>({});
export const tasks = () => Object.values(taskMap).filter(Boolean).sort((a, b) => b.startedAt - a.startedAt);
export const activeTasks = () => tasks().filter((x) => x.state === "running");
export const taskFor = (subject: string, kind = "") => activeTasks().find((x) => x.subject === subject && x.kind.startsWith(kind));

export async function clearTasks() {
  await call("tasks.clear");
  setTaskMap(produce((m) => Object.keys(m).forEach((k) => m[k]!.state !== "running" && delete m[k])));
}

const waiters = new Map<string, ((x: TaskInfo) => void)[]>();

/** Resolve when a task finishes; reject when it fails. */
export function waitTask(info: TaskInfo): Promise<TaskInfo> {
  return new Promise((resolve, reject) => {
    const settle = (x: TaskInfo) => (x.state === "done" ? resolve(x) : reject(new ApiError(x.error ?? { code: "cancelled", message: "Cancelled" })));
    const now: TaskInfo = taskMap[info.id] ?? info;
    if (now.state !== "running") return settle(now);
    waiters.set(info.id, [...(waiters.get(info.id) ?? []), settle]);
  });
}

/** Start a background method, wait for it and return what it produced. */
export async function runTask<M extends Method>(method: M, params: Params<M>): Promise<Yields<M>> {
  const info = (await callRaw(method, params)) as TaskInfo;
  return (await waitTask(info)).result as Yields<M>;
}

// Live log lines are kept only for sessions somebody is looking at.
const logListeners = new Map<string, Set<(lines: LogLine[]) => void>>();
export function onGameLog(session: string, fn: (lines: LogLine[]) => void): () => void {
  const set = logListeners.get(session) ?? new Set();
  set.add(fn);
  logListeners.set(session, set);
  return () => set.delete(fn);
}

export interface Sample {
  t: number;
  cpu: number;
  rss: number;
  heap: number | null;
}
const [metrics, setMetrics] = createStore<Record<string, Sample[]>>({});
export const samples = (session: string) => metrics[session] ?? [];

// ---- start-up ------------------------------------------------------------------------------

/** Games started by another window or by the command line are found this way; events follow from then on. */
async function readGames() {
  const running = (await callRaw("game.running").catch(() => [])) as GameState[];
  batch(() => {
    for (const g of running) setGames(g.session, reconcile(g));
  });
}

export async function boot() {
  // Asked at once: what needs an answer does not wait for what does not need it.
  const list = call("instances.list");
  list.catch(() => {});
  const s = (window.__PUMICE__?.settings as Settings | undefined) ?? (await call("settings.get"));
  // Only good for the first look: a second try asks.
  delete window.__PUMICE__?.settings;
  mark("settings");
  setSettingsStore("value", s);
  onSystemMode(() => void refreshLook());
  const lang = resolveLanguage(s.language ?? "");
  await Promise.all([refreshLook(), lang !== "en" && setLanguage(lang)]);
  mark("language");

  onEvent((e) => {
    switch (e.type) {
      case "settingsChanged":
        void call("settings.get").then((v) => {
          setSettingsStore("value", reconcile(v));
          refreshLook();
          const lang = resolveLanguage(v.language ?? "");
          if (lang !== language()) void setLanguage(lang);
        });
        break;
      case "themesChanged":
        void loadThemes().then(refreshLook);
        break;
      case "instancesChanged":
        void loadInstances();
        break;
      case "task": {
        setTaskMap(e.task.id, reconcile(e.task));
        if (e.task.state !== "running") {
          waiters.get(e.task.id)?.forEach((f) => f(e.task));
          waiters.delete(e.task.id);
        }
        break;
      }
      case "game":
        batch(() => {
          setGames(e.state.session, reconcile(e.state));
          if (e.state.phase === "exited" || e.state.phase === "crashed") setMetrics(produce((m) => delete m[e.state.session]));
        });
        break;
      case "gameLog":
        logListeners.get(e.session)?.forEach((f) => f(e.lines));
        break;
      case "gameMetrics":
        setMetrics(e.session, (old = []) => [...old.slice(-119), { t: Date.now(), cpu: e.cpu, rss: e.rss, heap: e.heap_used ?? null }]);
        break;
    }
  });

  await loadInstances(list);
  mark("instances");
  // The command line may have changed things meanwhile. The core answers with events, if at all.
  let looked = 0;
  addEventListener("focus", () => {
    if (Date.now() - looked < 2000) return;
    looked = Date.now();
    void call("instances.reload").catch(() => {});
    void readGames();
  });
  // Not needed for the first paint.
  queueMicrotask(async () => {
    if (!BUILTIN.some((b) => b.id === ui().theme)) await loadThemes().then(refreshLook);
    else void loadThemes();
    const [list] = await Promise.all([call("tasks.list"), readGames()]);
    batch(() => {
      for (const x of list) setTaskMap(x.id, x);
    });
  });
}
