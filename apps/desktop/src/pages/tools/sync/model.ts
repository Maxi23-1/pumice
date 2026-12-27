// What the player ticked, and how it maps to the items of the core.
import { bytes, t } from "../../../lib/i18n";
import type { IconName } from "../../../ui/kit";
import { degrees } from "../../instance/timeline/model";
import type { CatalogItem, SyncItem } from "../api";

type Packs = "resourcePacks" | "shaderPacks" | "config";
type Whole = "servers" | "datapacks" | "screenshots" | "schematics";

export interface Picks {
  categories: string[];
  keys: string[];
  except: string[];
  /** `true` takes all of them, now and later. */
  packs: Partial<Record<Packs, true | string[]>>;
  whole: Whole[];
  /** All mods when `[]`. */
  mods?: string[];
  paths: string[];
}

export const noPicks = (): Picks => ({ categories: [], keys: [], except: [], packs: {}, whole: [], paths: [] });

/** What most people mean by "my settings". */
export const usual = (): Picks => ({ ...noPicks(), categories: ["keybinds", "mouse", "sound", "video"], whole: ["servers"] });

const ALL_CONFIG = "config";

export function toItems(p: Picks): SyncItem[] {
  const out: SyncItem[] = [];
  if (p.categories.length || p.keys.length) out.push({ type: "options", categories: p.categories, keys: p.keys, except: p.except });
  for (const k of ["resourcePacks", "shaderPacks"] as const) {
    const v = p.packs[k];
    if (v === true) out.push({ type: k, names: [] });
    else if (v?.length) out.push({ type: k, names: v });
  }
  const c = p.packs.config;
  if (c === true) out.push({ type: "config", paths: [ALL_CONFIG] });
  else if (c?.length) out.push({ type: "config", paths: c });
  if (p.mods) out.push({ type: "mods", projects: p.mods });
  for (const w of p.whole) out.push({ type: w });
  for (const path of p.paths) out.push({ type: "path", path });
  return out;
}

export function fromItems(items: SyncItem[]): Picks {
  const p = noPicks();
  for (const i of items) {
    switch (i.type) {
      case "options":
        p.categories.push(...(i.categories ?? []));
        p.keys.push(...(i.keys ?? []));
        p.except.push(...(i.except ?? []));
        break;
      case "resourcePacks":
      case "shaderPacks":
        p.packs[i.type] = i.names?.length ? i.names : true;
        break;
      case "config":
        p.packs.config = i.paths.includes(ALL_CONFIG) ? true : i.paths;
        break;
      case "mods":
        p.mods = i.projects ?? [];
        break;
      case "path":
        p.paths.push(i.path);
        break;
      default:
        p.whole.push(i.type);
    }
  }
  return p;
}

/** One line of the list: a whole thing, and the pieces it can be split into. */
export interface Entry {
  id: string;
  icon: IconName;
  item: CatalogItem;
  parts: { id: string; title: CatalogItem["title"] | string; note?: string; bytes?: number }[];
}

const ICONS: Record<string, IconName> = {
  keybinds: "keyboard",
  mouse: "mouse-pointer-click",
  video: "monitor",
  sound: "volume-2",
  chat: "message-square",
  accessibility: "eye",
  language: "languages",
  skin_layers: "shirt",
  other: "sliders-horizontal",
  servers: "server",
  resourcePacks: "image",
  shaderPacks: "sun",
  mods: "boxes",
  config: "settings-2",
  datapacks: "database",
  screenshots: "camera",
  schematics: "hammer",
  path: "map",
};

/** Put the single packs and files of the catalogue under the thing they belong to. */
export function entries(items: CatalogItem[]): Entry[] {
  const out: Entry[] = [];
  const parent = new Map<string, Entry>();
  for (const it of items) {
    const i = it.item;
    if (i.type === "options") {
      const cat = i.categories![0]!;
      out.push({ id: `options/${cat}`, icon: cat === "mods" ? "puzzle" : ICONS[cat]!, item: it, parts: it.options.map((o) => ({ id: o.key, title: optionName(o.key), note: degrees(o.key, o.value) ?? valueName(o.value) })) });
    } else if (i.type === "resourcePacks" || i.type === "shaderPacks" || i.type === "config") {
      const one = i.type === "config" ? (i.paths[0] === ALL_CONFIG ? undefined : i.paths[0]) : i.names?.[0];
      const up = parent.get(i.type);
      if (one && up) up.parts.push({ id: one, title: it.title, bytes: it.bytes });
      else {
        const e: Entry = { id: i.type, icon: ICONS[i.type]!, item: it, parts: [] };
        parent.set(i.type, e);
        out.push(e);
      }
    } else out.push({ id: i.type === "path" ? `path/${i.path}` : i.type, icon: ICONS[i.type]!, item: it, parts: [] });
  }
  return out;
}

const flip = (l: string[], v: string, on: boolean) => (on ? [...new Set([...l, v])] : l.filter((x) => x !== v));

export function state(p: Picks, e: Entry): boolean | "mixed" {
  const i = e.item.item;
  if (i.type === "options") {
    const mine = e.parts.map((x) => x.id);
    if (p.categories.includes(i.categories![0]!)) return mine.some((k) => p.except.includes(k)) ? "mixed" : true;
    return mine.some((k) => p.keys.includes(k)) ? "mixed" : false;
  }
  if (i.type === "resourcePacks" || i.type === "shaderPacks" || i.type === "config") {
    const v = p.packs[i.type];
    return v === true ? true : v?.length ? "mixed" : false;
  }
  if (i.type === "mods") return p.mods ? (p.mods.length ? "mixed" : true) : false;
  if (i.type === "path") return p.paths.includes(i.path);
  return p.whole.includes(i.type);
}

export function set(p: Picks, e: Entry, on: boolean): Picks {
  const i = e.item.item;
  if (i.type === "options") {
    const mine = new Set(e.parts.map((x) => x.id));
    return { ...p, categories: flip(p.categories, i.categories![0]!, on), keys: p.keys.filter((k) => !mine.has(k)), except: p.except.filter((k) => !mine.has(k)) };
  }
  if (i.type === "resourcePacks" || i.type === "shaderPacks" || i.type === "config") return { ...p, packs: { ...p.packs, [i.type]: on ? true : undefined } };
  if (i.type === "mods") return { ...p, mods: on ? [] : undefined };
  if (i.type === "path") return { ...p, paths: flip(p.paths, i.path, on) };
  return { ...p, whole: flip(p.whole, i.type, on) as Whole[] };
}

export function hasPart(p: Picks, e: Entry, id: string): boolean {
  const i = e.item.item;
  if (i.type === "options") return p.categories.includes(i.categories![0]!) ? !p.except.includes(id) : p.keys.includes(id);
  const v = p.packs[i.type as Packs];
  return v === true || !!v?.includes(id);
}

export function setPart(p: Picks, e: Entry, id: string, on: boolean): Picks {
  const i = e.item.item;
  if (i.type === "options") return p.categories.includes(i.categories![0]!) ? { ...p, except: flip(p.except, id, !on) } : { ...p, keys: flip(p.keys, id, on) };
  const k = i.type as Packs;
  const v = p.packs[k];
  const list = v === true ? e.parts.map((x) => x.id) : (v ?? []);
  const next = flip(list, id, on);
  return { ...p, packs: { ...p.packs, [k]: next.length ? next : undefined } };
}

// ---- names --------------------------------------------------------------------------------

const words = (s: string) => {
  const x = s
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[._-]+/g, " ")
    .trim()
    .toLowerCase();
  return x === "fov" ? "FOV" : x.charAt(0).toUpperCase() + x.slice(1);
};

/** `key_key.sneak` is "Sneak"; `renderDistance` is "Render distance". */
export const optionName = (key: string) => words(key.replace(/^key_(key\.)?/, "").replace(/^soundCategory_/, ""));

/** The value of an option as somebody would say it. */
export function valueName(v: string): string {
  const s = v.replace(/^"(.*)"$/, "$1");
  if (s === "true") return t("common.enabled");
  if (s === "false") return t("common.disabled");
  if (s === "key.keyboard.unknown") return t("tools.sync.noKey");
  const mouse = /^key\.mouse\.(.+)$/.exec(s);
  if (mouse) return t("tools.sync.mouseButton", { name: words(mouse[1]!) });
  const key = /^key\.keyboard\.(.+)$/.exec(s);
  if (key) return words(key[1]!);
  return s.length > 60 ? `${s.slice(0, 57)}…` : s;
}

/** Name and values of one change, from its stable key such as `options/fov`. */
export const changeName = (c: { key: string; title: string }) => (c.key.startsWith("options/") ? optionName(c.title) : c.title.replace(/^(resourcepacks|shaderpacks|config)\//, ""));
export const changeValue = (key: string, v: string | null) => {
  if (v == null) return undefined;
  if (key.startsWith("options/")) return degrees(key.slice(8), v) ?? valueName(v);
  const kb = /^(\d+) KB$/.exec(v);
  return kb ? bytes(Number(kb[1]) * 1024) : v;
};

/** Short names of what a saved group shares. */
export function itemNames(items: SyncItem[]): string[] {
  const p = fromItems(items);
  const out = p.categories.map((c) => t(`tools.sync.item_${c}`));
  if (p.keys.length) out.push(t("tools.sync.singleKeys", { count: p.keys.length }));
  for (const k of ["resourcePacks", "shaderPacks", "config"] as const) {
    const v = p.packs[k];
    if (v) out.push(v === true ? t(`tools.sync.item_${k}`) : t(`tools.sync.some_${k}`, { count: v.length }));
  }
  if (p.mods) out.push(t("tools.sync.item_mods_files"));
  out.push(...p.whole.map((w) => t(`tools.sync.item_${w}`)));
  if (p.paths.length) out.push(t("tools.sync.morefiles", { count: p.paths.length }));
  return out;
}
