// The history as rows of a drawing, and its words.
import type { ApiEvent, Changes, KeyChange, Text, Timeline, TimelineEntry } from "../../../api/types";
import { bytes, date, hasKey, language, t, tx } from "../../../lib/i18n";
import type { IconName } from "../../../ui/kit";

/** Is this event about the history of an instance? */
export const isAbout = (e: ApiEvent, topic: string, instance: string) => e.type === "custom" && e.topic === topic && (e.payload as { instance?: string } | null)?.instance === instance;

// ---- drawing -------------------------------------------------------------------------------

/** What to draw next to one point. Lanes are numbered from the start of the line. */
export interface Rail {
  lane: number;
  /** The line goes on upwards, in this branch colour. */
  up?: number;
  down?: number;
  /** Lanes that pass by, with their colour. */
  pass: [lane: number, color: number][];
  /** Lanes that end in this point: a branch started here. */
  join: [lane: number, color: number][];
}

/**
 * Give every point a lane. `entries` are newest first. Lane 0 belongs to the present and what led
 * to it, so that the main thing is always a straight line.
 */
export function rails(entries: Pick<TimelineEntry, "id" | "parent" | "branch">[], head: string | null | undefined, colorOf: (branch: string) => number, present: number): { rails: Rail[]; width: number } {
  const known = new Set(entries.map((e) => e.id));
  const lanes: ({ want: string; color: number } | undefined)[] = [];
  if (head && known.has(head)) lanes[0] = { want: head, color: present };
  let width = 1;
  const out = entries.map((e): Rail => {
    const mine = lanes.flatMap((l, i) => (l?.want === e.id ? [i] : []));
    let lane = mine[0];
    if (lane === undefined) {
      lane = lanes.findIndex((l, i) => i > 0 && !l);
      if (lane < 0) lane = Math.max(1, lanes.length);
      if (!head) lane = Math.max(0, lanes.findIndex((l) => !l) < 0 ? lanes.length : lanes.findIndex((l) => !l));
    }
    const rail: Rail = { lane, up: mine.length ? lanes[lane]!.color : undefined, pass: [], join: [] };
    for (const i of mine.slice(1)) {
      rail.join.push([i, lanes[i]!.color]);
      lanes[i] = undefined;
    }
    const color = colorOf(e.branch);
    const parent = e.parent && known.has(e.parent) ? e.parent : undefined;
    lanes[lane] = parent ? { want: parent, color } : undefined;
    if (parent) rail.down = color;
    lanes.forEach((l, i) => l && i !== lane && rail.pass.push([i, l.color]));
    while (lanes.length && !lanes[lanes.length - 1]) lanes.pop();
    width = Math.max(width, lane + 1, lanes.length, ...rail.join.map(([i]) => i + 1));
    return rail;
  });
  return { rails: out, width };
}

/** Branch to colour. The present one always has the accent. */
export function branchColors(tl: Pick<Timeline, "branch" | "branches">) {
  const others = tl.branches.filter((b) => b.name !== tl.branch).sort((a, b) => a.createdAt - b.createdAt);
  const map = new Map(others.map((b, i) => [b.name, (i % 4) + 1]));
  // Points of a deleted branch that others grew from.
  return (name: string) => (name === tl.branch ? 0 : (map.get(name) ?? 5));
}

// ---- words ---------------------------------------------------------------------------------

/** Texts of the core that have a plainer wording here. */
export function say(x: Text): string {
  const key = `timeline.say_${x.key.split(".").pop()}`;
  return x.key.startsWith("timeline.") && hasKey(key) ? t(key, x.args as never) : tx(x);
}

export const sentence = (c: Changes | null | undefined) => (c?.headline ?? []).map(say).join(", ");

export function titleOf(e: TimelineEntry, all?: Map<string, TimelineEntry>): string {
  if (e.label) return e.label;
  if (e.restoredFrom) {
    const from = all?.get(e.restoredFrom);
    if (e.reason.key.endsWith(".undo")) return say(e.reason);
    if (e.reason.key.endsWith("restorePart")) return t("timeline.partBack");
    return from ? t("timeline.wentBack", { what: from.label ?? moment(from.at) }) : say(e.reason);
  }
  return sentence(e.changes) || (e.parent ? say(e.reason) : t("timeline.start"));
}

export function iconOf(e: TimelineEntry): IconName {
  const c = e.changes;
  if (e.label) return "bookmark";
  if (e.restoredFrom) return "history";
  if (!e.parent) return "flag";
  if (e.author === "plugin") return "plug";
  if (c.headline?.some((h) => /\.(minecraft|loader)/.test(h.key))) return "box";
  if ((c.modsAdded ?? 0) + (c.modsRemoved ?? 0) + (c.modsUpdated ?? 0) + (c.modsToggled ?? 0)) return "blocks";
  if (c.packs) return "palette";
  if (c.setup) return "settings-2";
  if (c.configs || c.options) return "sliders-horizontal";
  if (e.reason.key.endsWith("launch")) return "play";
  return e.author === "user" ? "bookmark" : "save";
}

const DAY = 86_400_000;
const midnight = (ms: number) => new Date(ms).setHours(0, 0, 0, 0);
export const sameDay = (a: number, b: number) => midnight(a) === midnight(b);

const formats = new Map<string, Intl.DateTimeFormat>();
const fmt = (o: Intl.DateTimeFormatOptions) => {
  const k = language() + JSON.stringify(o);
  let f = formats.get(k);
  if (!f) formats.set(k, (f = new Intl.DateTimeFormat(language(), o)));
  return f;
};
export const clock = (ms: number) => fmt({ hour: "numeric", minute: "2-digit" }).format(ms);

/** Today, Yesterday, Tuesday, 3 Dec. */
export function day(ms: number): string {
  const n = Math.round((midnight(Date.now()) - midnight(ms)) / DAY);
  if (n === 0) return t("timeline.today");
  if (n === 1) return t("timeline.yesterday");
  if (n > 1 && n < 7) return fmt({ weekday: "long" }).format(ms);
  return n < 330 ? fmt({ day: "numeric", month: "short" }).format(ms) : date(ms);
}
export const moment = (ms: number) => t("timeline.at", { day: day(ms), time: clock(ms) });

// ---- settings by name ----------------------------------------------------------------------

/** `renderDistance` and `chunk_builder_threads` as words. */
export function words(key: string): string {
  const s = key
    .replace(/([a-z\d])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .toLowerCase();
  return s === "fov" ? "FOV" : s.charAt(0).toUpperCase() + s.slice(1);
}

/** The game keeps the field of view as a number around zero, and shows it in degrees. */
export const degrees = (key: string, v: string) => (key === "fov" && /^-?[\d.]+$/.test(v) && Math.abs(Number(v)) <= 1 ? `${Math.round(70 + 40 * Number(v))}°` : undefined);

/** Lines of `options.txt`. */
export function optionName(key: string): string {
  if (key.startsWith("key_")) return t("timeline.keyFor", { name: words(key.slice(key.lastIndexOf(".") + 1)) });
  if (key.startsWith("soundCategory_")) return t("timeline.volume", { name: words(key.slice(14)) });
  return words(key);
}
export const optionValue = (v: string) => words(v.replace(/^"|"$/g, "").replace(/^key\.(keyboard|mouse)\./, "")).replace(/^(-?[\d.]+)$/, "$1");

/** Launch settings: only what a player would call one, with values in words. */
export function setupRows(list: KeyChange[]): KeyChange[] {
  const keys = new Set(list.map((k) => k.key));
  const auto = t("common.auto");
  const out: KeyChange[] = [];
  for (const k of list) {
    const top = k.key.split(".").slice(0, 2).join(".");
    if (top === "overrides.memory") {
      const isMax = k.key.endsWith(".max_mb");
      if (!isMax && (keys.has("overrides.memory.max_mb") || !k.key.endsWith(".mode"))) continue;
      const mb = (v?: string | null) => (v && Number(v) ? bytes(Number(v) * 1048576) : auto);
      out.push({ key: t("timeline.set_memory"), before: isMax ? mb(k.before) : auto, after: isMax ? mb(k.after) : auto });
      continue;
    }
    const name = `timeline.set_${k.key.startsWith("java.") ? "java" : k.key.startsWith("pack.") ? "pack" : k.key.split(".").pop()!.replace(/\[?\d+\]?$/, "")}`;
    const label = hasKey(name) ? t(name) : words(k.key.split(".").pop()!);
    if ((name.endsWith("_java") || name.endsWith("_pack")) && out.some((o) => o.key === label)) continue;
    out.push({ ...k, key: label });
  }
  return out;
}
