// What Discover searches for, and how that lives in the address of the page.
import type { ContentKind, Instance, SearchHit, SearchParams, SourceInfo } from "../../api/types";
import { hasKey, t } from "../../lib/i18n";
import { setUi, ui, type UiSettings } from "../../lib/state";
import type { IconName } from "../../ui/kit";

export const KINDS = ["mod", "modpack", "resourcepack", "shaderpack", "datapack", "plugin", "world"] as const satisfies readonly ContentKind[];
export type Kind = (typeof KINDS)[number];
export const KIND_ICON: Record<Kind, IconName> = {
  mod: "puzzle",
  modpack: "package",
  resourcepack: "paintbrush",
  shaderpack: "sun",
  datapack: "scroll-text",
  plugin: "server-cog",
  world: "globe",
};
export const asKind = (v: string | null | undefined): Kind => (KINDS.includes(v as Kind) ? (v as Kind) : "mod");
/** Kinds that go inside an instance. A modpack becomes one, a plugin runs on a server. */
export const goesInside = (k: ContentKind) => k !== "modpack" && k !== "plugin";
/** Kinds people choose with their eyes. */
export const isVisual = (k: ContentKind) => k === "shaderpack" || k === "resourcepack" || k === "modpack" || k === "world";

export const SORTS = ["relevance", "downloads", "follows", "updated", "newest"] as const;
export type Sort = (typeof SORTS)[number];

export interface Filters {
  include: string[];
  exclude: string[];
  versions: string[];
  loaders: string[];
  shaderLoaders: string[];
  env: "" | "client" | "server" | "both";
  licenses: string[];
  open: boolean;
  min: number;
  max: number;
  updated: number;
  created: number;
  size: number;
  alone: boolean;
  hide: boolean;
  providers: string[];
  author: string;
  needs: string;
  sort: Sort;
}

const LISTS = { include: "c", exclude: "x", versions: "v", loaders: "l", shaderLoaders: "sl", licenses: "lic", providers: "p" } as const;
const NUMBERS = { min: "min", max: "max", updated: "up", created: "new", size: "size" } as const;
const FLAGS = { open: "os", alone: "alone", hide: "hide" } as const;
const WORDS = { author: "by", needs: "needs" } as const;
export const FILTER_KEYS = [...Object.values(LISTS), ...Object.values(NUMBERS), ...Object.values(FLAGS), ...Object.values(WORDS), "env", "sort"];

export function readFilters(q: URLSearchParams): Filters {
  const list = (k: string) => (q.get(k) ?? "").split(",").filter(Boolean);
  const n = (k: string) => Math.max(0, Number(q.get(k)) || 0);
  const sort = q.get("sort") as Sort;
  const env = q.get("env") ?? "";
  return {
    include: list("c"),
    exclude: list("x"),
    versions: list("v"),
    loaders: list("l"),
    shaderLoaders: list("sl"),
    licenses: list("lic"),
    providers: list("p"),
    min: n("min"),
    max: n("max"),
    updated: n("up"),
    created: n("new"),
    size: n("size"),
    open: q.has("os"),
    alone: q.has("alone"),
    hide: q.has("hide"),
    author: q.get("by") ?? "",
    needs: q.get("needs") ?? "",
    env: env === "client" || env === "server" || env === "both" ? env : "",
    sort: SORTS.includes(sort) ? sort : "relevance",
  };
}

/** Changes to the address for changes to the filters. */
export function writeFilters(patch: Partial<Filters>): Record<string, string | null> {
  const out: Record<string, string | null> = {};
  for (const [k, v] of Object.entries(patch)) {
    if (k in LISTS) out[LISTS[k as keyof typeof LISTS]] = (v as string[]).join(",") || null;
    else if (k in NUMBERS) out[NUMBERS[k as keyof typeof NUMBERS]] = v ? String(v) : null;
    else if (k in FLAGS) out[FLAGS[k as keyof typeof FLAGS]] = v ? "1" : null;
    else if (k in WORDS) out[WORDS[k as keyof typeof WORDS]] = (v as string) || null;
    else if (k === "env") out.env = (v as string) || null;
    else if (k === "sort") out.sort = v === "relevance" ? null : (v as string);
  }
  return out;
}

export const clearAll = () => Object.fromEntries(FILTER_KEYS.map((k) => [k, null])) as Record<string, null>;

/** How many separate choices are active. The order is not one of them. */
export const countFilters = (f: Filters) =>
  f.include.length +
  f.exclude.length +
  f.versions.length +
  f.loaders.length +
  f.shaderLoaders.length +
  f.licenses.length +
  f.providers.length +
  [f.env, f.open, f.min, f.max, f.updated, f.created, f.size, f.alone, f.hide, f.author, f.needs].filter(Boolean).length;

export function toParams(kind: Kind, text: string, f: Filters, inst: Instance | undefined, match: boolean): SearchParams {
  const inside = !!inst && goesInside(kind);
  return {
    query: text,
    kind,
    ...(inside ? { instance: inst.id, matchInstance: match, hideInstalled: f.hide } : {}),
    gameVersions: f.versions,
    loaders: kind === "mod" || kind === "modpack" || kind === "plugin" ? f.loaders : [],
    categories: f.include,
    excludeCategories: f.exclude,
    licenses: f.licenses,
    openSource: f.open,
    environment: f.env || null,
    author: f.author || null,
    minDownloads: f.min,
    maxDownloads: f.max || null,
    updatedWithinDays: f.updated || null,
    createdWithinDays: f.created || null,
    maxSize: f.size || null,
    shaderLoaders: kind === "shaderpack" ? f.shaderLoaders : [],
    dependsOn: f.needs || null,
    noDependencies: f.alone,
    sort: f.sort,
  };
}

// ---- saved filters -------------------------------------------------------------------------

export type Preset = UiSettings["filterPresets"][number];
export const presetsFor = (kind: Kind) => ui().filterPresets.filter((p) => p.kind === kind);

export function savePreset(name: string, kind: Kind, q: URLSearchParams) {
  const filters = Object.fromEntries(FILTER_KEYS.filter((k) => q.get(k)).map((k) => [k, q.get(k)!]));
  const rest = ui().filterPresets.filter((p) => !(p.kind === kind && p.name === name));
  return setUi({ filterPresets: [...rest, { id: crypto.randomUUID(), name, kind, filters }] });
}
export const removePreset = (id: string) => setUi({ filterPresets: ui().filterPresets.filter((p) => p.id !== id) });
export const presetQuery = (p: Preset): Record<string, string | null> => ({ ...clearAll(), ...(p.filters as Record<string, string>) });
export const isActivePreset = (p: Preset, q: URLSearchParams) => FILTER_KEYS.every((k) => (q.get(k) ?? "") === String((p.filters as Record<string, unknown>)[k] ?? ""));

/** Grid or list, kept with the rest of the look of the launcher. */
export type View = "list" | "grid";
interface Extra {
  discover?: { view?: Partial<Record<Kind, View>> };
}
export const viewOf = (kind: Kind): View => (ui() as Extra).discover?.view?.[kind] ?? (isVisual(kind) ? "grid" : "list");
export const setView = (kind: Kind, v: View) =>
  setUi({ discover: { view: { ...(ui() as Extra).discover?.view, [kind]: v } } } as unknown as Parameters<typeof setUi>[0]);

/** Fixed heights, which is what lets thousands of results scroll without measuring any. */
export function rowHeight(view: "list" | "grid", pictures: boolean) {
  const u = ui();
  const d = u.density === "compact" ? 0.88 : u.density === "roomy" ? 1.1 : 1;
  return Math.round((view === "list" ? 74 * d : pictures ? 296 : 166 * d) * (u.scale || 1));
}

// ---- names ---------------------------------------------------------------------------------

const slug = (s: string) => s.toLowerCase().replace(/\+/g, "plus").replace(/-$/, "minus").replace(/[^a-z0-9]+/g, "_");
export function categoryName(id: string, fallback?: string): string {
  const key = `discover.cat_${slug(id)}`;
  if (hasKey(key)) return t(key);
  const s = (fallback ?? id).replace(/[-_]/g, " ").trim();
  return s.charAt(0).toUpperCase() + s.slice(1);
}

const LOADER_NAMES: Record<string, string> = {
  fabric: "Fabric", neoforge: "NeoForge", forge: "Forge", quilt: "Quilt", iris: "Iris", optifine: "OptiFine", canvas: "Canvas", paper: "Paper", spigot: "Spigot",
  bukkit: "Bukkit", purpur: "Purpur", folia: "Folia", velocity: "Velocity", bungeecord: "BungeeCord", waterfall: "Waterfall", sponge: "Sponge", liteloader: "LiteLoader",
  modloader: "ModLoader", rift: "Rift", "legacy-fabric": "Legacy Fabric", babric: "Babric", ornithe: "Ornithe", geyser: "Geyser", horizon: "Rust Edition",
};
/** Tags that every project of a kind carries and that tell nobody anything. */
const PLAIN = new Set(["minecraft", "datapack", "mrpack"]);
export const loaderNames = (l: string[]) => l.filter((x) => !PLAIN.has(x)).map((x) => (x === "vanilla" ? t("discover.vanillaShader") : (LOADER_NAMES[x] ?? categoryName(x))));

const isRelease = (v: string) => /^\d+(\.\d+)+$/.test(v);
export function compareVersions(a: string, b: string): number {
  const [x, y] = [a, b].map((v) => v.split(/[.-]/).map((p) => Number.parseInt(p, 10) || 0));
  for (let i = 0; i < Math.max(x!.length, y!.length); i++) {
    const d = (x![i] ?? 0) - (y![i] ?? 0);
    if (d) return d;
  }
  return 0;
}
/** `1.21, 1.21.1` or `1.16.5 to 26.4`. */
export function versionRange(list: string[], short = 2): string {
  const rel = list.filter(isRelease).sort(compareVersions);
  const all = rel.length ? rel : list;
  if (!all.length) return "";
  return all.length <= short ? all.join(", ") : t("discover.range", { from: all[0]!, to: all[all.length - 1]! });
}

// ---- does it fit ---------------------------------------------------------------------------

export function modLoaders(i: Instance): string[] {
  if (i.game === "horizon") return [RUST];
  const k = i.loader?.kind;
  if (!k || k === "optifine") return [];
  if (k === "quilt") return ["quilt", "fabric"];
  // NeoForge for 1.20.1 is Forge under another name.
  if (k === "neoforge" && i.mcVersion === "1.20.1") return ["neoforge", "forge"];
  return [k];
}
/** The source of the things made for Rust Edition, and the word for them among the loaders. */
export const RUST = "horizon";

/** Whether a source has things of a kind for an instance. The core searches by the same rule. */
export function serves(s: Pick<SourceInfo, "kinds" | "game">, kind: Kind, i: Pick<Instance, "game"> | undefined): boolean {
  if (!s.kinds.includes(kind)) return false;
  if (kind === "modpack") return true;
  const game = i?.game ?? "java";
  return s.game ? s.game === game : game === "java" || (kind !== "mod" && kind !== "plugin");
}

export type Fit = "yes" | "rust" | "rustOnly" | "loader" | "noLoader" | "version";
export function fits(h: Pick<SearchHit, "kind" | "gameVersions" | "loaders">, i: Instance): Fit {
  const rust = i.game === "horizon";
  if (h.loaders.includes(RUST)) return rust ? "yes" : "rustOnly";
  if (rust && (h.kind === "mod" || h.kind === "plugin")) return "rust";
  // A world opens in its own version and in newer ones.
  if (h.kind === "world") return !h.gameVersions.length || h.gameVersions.some((v) => compareVersions(v, i.mcVersion) <= 0) ? "yes" : "version";
  if (h.kind === "mod") {
    const have = modLoaders(i);
    if (!have.length) return "noLoader";
    if (h.loaders.length && !h.loaders.some((l) => have.includes(l))) return "loader";
  }
  return !h.gameVersions.length || h.gameVersions.includes(i.mcVersion) ? "yes" : "version";
}

export const keyOf = (h: { provider: string; projectId: string }) => `${h.provider}:${h.projectId}`;

export const SHADER_WEIGHT = ["potato", "low", "medium", "high", "screenshot"] as const;
/** Lightest and heaviest setting a shader pack says it has. */
export function shaderWeight(categories: string[]): string | undefined {
  const w = SHADER_WEIGHT.filter((x) => categories.includes(x));
  if (!w.length) return undefined;
  const [a, b] = [w[0]!, w[w.length - 1]!];
  return a === b ? t(`discover.cat_${a}`) : t("discover.range", { from: t(`discover.cat_${a}`), to: b === "screenshot" ? t("discover.veryHeavy") : t(`discover.cat_${b}`) });
}
export const tagsOf = (h: SearchHit) => h.categories.filter((c) => !(h.kind === "shaderpack" && SHADER_WEIGHT.includes(c as never)));
