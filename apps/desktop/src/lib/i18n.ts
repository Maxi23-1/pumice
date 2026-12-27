import { createSignal } from "solid-js";
import { callRaw } from "../api/client";

// English ships inside the bundle and is the fallback for every other language, which is loaded
// on demand. One JSON file per namespace: `home.play` lives in locales/<lang>/home.json. The core sends
// its texts in English already, so en/backend.json is only for translators and stays out of the bundle.

type Dict = Record<string, string>;
export type Args = Record<string, string | number>;

const english = import.meta.glob<Record<string, unknown>>(["../locales/en/*.json", "!../locales/en/backend.json"], { eager: true, import: "default" });
const others = import.meta.glob<Record<string, unknown>>(["../locales/*/*.json", "!../locales/en/*.json"], {
  import: "default",
});

export const LANGUAGES: { id: string; name: string; dir?: "rtl" }[] = [
  { id: "en", name: "English" },
  { id: "es", name: "Español" },
  { id: "pt-BR", name: "Português (Brasil)" },
  { id: "fr", name: "Français" },
  { id: "de", name: "Deutsch" },
  { id: "it", name: "Italiano" },
  { id: "pl", name: "Polski" },
  { id: "tr", name: "Türkçe" },
  { id: "ru", name: "Русский" },
  { id: "uk", name: "Українська" },
  { id: "ja", name: "日本語" },
  { id: "ko", name: "한국어" },
  { id: "zh-CN", name: "简体中文" },
  { id: "zh-TW", name: "繁體中文" },
  { id: "ar", name: "العربية", dir: "rtl" },
];

export const availableLanguages = () =>
  LANGUAGES.filter((l) => l.id === "en" || Object.keys(others).some((k) => k.startsWith(`../locales/${l.id}/`)));

const nsOf = (path: string) => path.slice(path.lastIndexOf("/") + 1, -5);

function flatten(value: Record<string, unknown>, prefix: string, out: Dict) {
  for (const [k, v] of Object.entries(value)) {
    const key = `${prefix}.${k}`;
    if (typeof v === "string") out[key] = v;
    else if (v && typeof v === "object") flatten(v as Record<string, unknown>, key, out);
  }
}

const en: Dict = {};
for (const [path, mod] of Object.entries(english)) flatten(mod, nsOf(path), en);

const [dict, setDict] = createSignal<Dict>(en);
const [language, setLanguageSignal] = createSignal("en");
let plural = new Intl.PluralRules("en");

export { language };

export function resolveLanguage(wanted: string): string {
  const ids = availableLanguages().map((l) => l.id);
  for (const w of [wanted, ...(typeof navigator === "undefined" ? [] : navigator.languages)]) {
    if (!w) continue;
    const exact = ids.find((i) => i.toLowerCase() === w.toLowerCase());
    if (exact) return exact;
    const base = w.split("-")[0]!.toLowerCase();
    const near = ids.find((i) => i.split("-")[0]!.toLowerCase() === base);
    if (near) return near;
    if (w === wanted) continue;
  }
  return "en";
}

export async function setLanguage(id: string) {
  const next: Dict = {};
  await Promise.all(
    Object.entries(others)
      .filter(([p]) => p.startsWith(`../locales/${id}/`))
      .map(async ([p, load]) => flatten(await load(), nsOf(p), next)),
  );
  plural = new Intl.PluralRules(id);
  speak = undefined;
  setDict(id === "en" ? en : next);
  setLanguageSignal(id);
  document.documentElement.lang = id;
  document.documentElement.dir = LANGUAGES.find((l) => l.id === id)?.dir ?? "ltr";
}

/**
 * Translate. Templates support `{name}` and plurals: `{count, one: # mod, other: # mods}`.
 * Inside a plural branch, `#` is the formatted number, and `{name}` works as outside.
 */
export function t(key: string, args?: Args): string {
  return format(dict()[key] ?? en[key] ?? key, args);
}

export const hasKey = (key: string) => key in dict() || key in en;

/** Render a `Text` from the core: translated when the key is known, English otherwise. */
export function tx(text: { key: string; en: string; args?: Record<string, unknown> } | string | null | undefined): string {
  if (!text) return "";
  if (typeof text === "string") return text;
  const tpl = text.key ? (dict()[`backend.${text.key}`] ?? en[`backend.${text.key}`]) : undefined;
  if (!tpl) return text.en;
  // A value can be a sentence of the core too, such as the reason why two mods do not go together.
  const args = Object.entries(text.args ?? {}).map(([k, v]) => [k, typeof v === "string" && v.includes(" ") ? sayError(v) : v]);
  return format(tpl, Object.fromEntries(args) as Args);
}

/**
 * Translates messages by their English text. `texts` maps templates such as `{name} is running`.
 */
export function speaker(texts: Dict): (message: string) => string {
  const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const patterns = Object.entries(texts)
    .filter(([from]) => /\{\w+\}/.test(from))
    .map(([from, to]) => {
      const parts = from.split(/\{(\w+)\}/);
      return {
        re: new RegExp(`^${parts.map((p, i) => (i % 2 ? "([\\s\\S]+?)" : literal(p))).join("")}$`),
        names: parts.filter((_, i) => i % 2),
        to,
        words: parts.reduce((n, p, i) => (i % 2 ? n : n + p.length), 0),
      };
    })
    // The template with the most words of its own says the most about a message.
    .sort((a, b) => b.words - a.words);

  const say = (message: string): string => {
    const exact = texts[message];
    if (exact) return exact;
    for (const p of patterns) {
      const m = p.re.exec(message);
      // What fills a hole is often a reason, which is a message too.
      if (m) return p.to.replace(/\{(\w+)\}/g, (whole, name: string) => (p.names.includes(name) ? say(m[p.names.indexOf(name) + 1]!) : whole));
    }
    // `what was tried: why it failed`
    for (let i = message.indexOf(": "); i > 0; i = message.indexOf(": ", i + 1)) {
      const said = `${say(message.slice(0, i))}: ${say(message.slice(i + 2))}`;
      if (said !== message) return said;
    }
    return message;
  };
  return say;
}

let speak: ((message: string) => string) | undefined;

/**
 * Translate an error message or hint of the core. Errors carry finished English sentences, for the
 * command line and for logs, so they are looked up by their text.
 */
export function sayError(message: string): string {
  if (language() === "en") return message;
  speak ??= speaker(Object.fromEntries(Object.entries(dict()).flatMap(([k, v]) => (k.startsWith("errors.") ? [[k.slice(7), v]] : []))));
  return speak(message);
}

export function format(template: string, args?: Args): string {
  if (!args || !template.includes("{")) return template;
  return template.replace(/\{(\w+)(?:,\s*((?:[^{}]|\{\w+\})*))?\}/g, (whole, name: string, branches?: string) => {
    const v = args[name];
    if (v === undefined) return whole;
    if (!branches) return typeof v === "number" ? num(v) : String(v);
    const n = Number(v);
    const forms = Object.fromEntries(
      branches.split(/,\s*(?=(?:zero|one|two|few|many|other|=\d+):)/).map((b) => {
        const i = b.indexOf(":");
        return [b.slice(0, i).trim(), b.slice(i + 1).trim()];
      }),
    );
    // A branch may name other values: `{count, one: # mod in {name}, other: # mods in {name}}`.
    return format((forms[`=${n}`] ?? forms[plural.select(n)] ?? forms.other ?? "").replace(/#/g, num(n)), args);
  });
}

// ---- numbers, dates, sizes ---------------------------------------------------------------

const cache = new Map<string, Intl.NumberFormat | Intl.DateTimeFormat | Intl.RelativeTimeFormat>();
function intl<T extends Intl.NumberFormat | Intl.DateTimeFormat | Intl.RelativeTimeFormat>(key: string, make: () => T): T {
  const k = `${language()}|${key}`;
  let v = cache.get(k);
  if (!v) cache.set(k, (v = make()));
  return v as T;
}

export const num = (n: number, digits = 0) =>
  intl(`n${digits}`, () => new Intl.NumberFormat(language(), { maximumFractionDigits: digits })).format(n);
export const compact = (n: number) =>
  intl("c", () => new Intl.NumberFormat(language(), { notation: "compact", maximumFractionDigits: 1 })).format(n);
export const percent = (n: number, digits = 0) =>
  intl(`p${digits}`, () => new Intl.NumberFormat(language(), { style: "percent", maximumFractionDigits: digits })).format(n);

const UNITS: Record<string, string[]> = {
  fr: ["o", "Ko", "Mo", "Go", "To"],
  ru: ["Б", "КБ", "МБ", "ГБ", "ТБ"],
};
export function bytes(n: number): string {
  const units = UNITS[language()] ?? ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return `${num(n, i > 1 && n < 100 ? 1 : 0)} ${units[i]}`;
}

export const date = (ms: number) =>
  intl("d", () => new Intl.DateTimeFormat(language(), { dateStyle: "medium" })).format(ms);
export const dateTime = (ms: number) =>
  intl("dt", () => new Intl.DateTimeFormat(language(), { dateStyle: "medium", timeStyle: "short" })).format(ms);
export const time = (ms: number) =>
  intl("t", () => new Intl.DateTimeFormat(language(), { timeStyle: "medium" })).format(ms);
export const month = (ms: number) =>
  intl("m", () => new Intl.DateTimeFormat(language(), { month: "long", year: "numeric" })).format(ms);

export function ago(ms: number | null | undefined): string {
  if (!ms) return t("common.never");
  const s = (ms - Date.now()) / 1000;
  const steps: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 31557600],
    ["month", 2629800],
    ["week", 604800],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  const f = intl("r", () => new Intl.RelativeTimeFormat(language(), { numeric: "auto" }));
  for (const [unit, size] of steps) if (Math.abs(s) >= size) return f.format(Math.round(s / size), unit);
  return t("common.justNow");
}

/** Play time and other long durations: `236 h`, `14 h 20 m`, `3 m`. */
export function duration(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (h >= 100) return t("common.hours", { n: h });
  if (h > 0) return m ? `${t("common.hours", { n: h })} ${t("common.minutes", { n: m })}` : t("common.hours", { n: h });
  if (m > 0) return t("common.minutes", { n: m });
  return t("common.seconds", { n: Math.round(secs) });
}

/** Save the choice and apply it. Empty string follows the system. */
export async function chooseLanguage(id: string) {
  await setLanguage(resolveLanguage(id));
  await callRaw("settings.update", { patch: { language: id } });
}
