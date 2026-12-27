// Small pieces used by several tabs.
import { createSignal, type JSX, Show } from "solid-js";
import { assetUrl } from "../../api/client";
import { t } from "../../lib/i18n";
import { Icon } from "../../ui/kit";

/** Picture of an installed file. The address comes from the core. */
export function EntryIcon(props: { url: string | null | undefined; name: string; size: number; kind?: string }) {
  const [bad, setBad] = createSignal(false);
  const icon = () => (({ resourcepack: "palette", shaderpack: "sun", datapack: "braces" }) as const)[props.kind ?? ""] ?? "puzzle";
  return (
    <span class="tile-icon ins-entry-icon" style={{ width: `${props.size}px`, height: `${props.size}px`, "font-size": `${props.size * (props.size < 40 ? 0.64 : 0.5)}px` }}>
      <Show when={props.url && !bad()} fallback={<Icon name={icon()} size="1em" />}>
        <img src={assetUrl(props.url!)} width={props.size} height={props.size} alt="" loading="lazy" decoding="async" onError={() => setBad(true)} />
      </Show>
    </span>
  );
}

/** `Section` of a tab: a title, something at the end, and the content. */
export const Section = (props: { title: string; end?: JSX.Element; children: JSX.Element; class?: string }) => (
  <section class={`ins-section ${props.class ?? ""}`}>
    <header>
      <h2>{props.title}</h2>
      {props.end}
    </header>
    {props.children}
  </section>
);

const SOURCES: Record<string, string> = { modrinth: "Modrinth", curseforge: "CurseForge", hangar: "Hangar" };
export const sourceName = (id: string) => SOURCES[id] ?? id;

/** Version text without the parts that repeat the game version and the loader. */
export function shortVersion(v: string, mc?: string): string {
  let s = v;
  if (mc) s = s.replace(new RegExp(`(^|[-+_ ])(mc|minecraft-)?${mc.replace(/\./g, "\\.")}(?=$|[-+_ ])`, "gi"), "");
  s = s.replace(/(^|[-+_ ])(fabric|neoforge|forge|quilt|refabricated)(?=$|[-+_ ])/gi, "").replace(/^[-+_ v]+|[-+_ ]+$/g, "");
  return s || v;
}

/** Words for version limits. */
export const limits = {
  newer: (v: string) => t("instance.orNewer", { v }),
  older: (v: string) => t("instance.orOlder", { v }),
  before: (v: string) => t("instance.before", { v }),
  /** The end itself does not count. */
  until: (a: string, b: string) => t("instance.until", { a, b }),
  between: (a: string, b: string) => t("instance.between", { a, b }),
};

/** `~1.20.1`, `>=0.12` and `[21.1,)` in words. */
export function range(list: string[], words = limits): string {
  return list
    .map((r) => {
      const span = /^\s*[[(]\s*([^,\s]*)\s*(,?)\s*([^,\s]*)\s*([\])])\s*$/.exec(r);
      if (span) {
        const [, from, comma, to, end] = span;
        const open = end === ")";
        if (!comma) return from!;
        return from && to ? (open ? words.until : words.between)(from, to) : from ? words.newer(from) : to ? (open ? words.before : words.older)(to) : r.trim();
      }
      const m = /^\s*(>=|>|<=|<|~|\^|=)?\s*v?([\w.+-]+)\s*$/.exec(r);
      if (!m) return r.trim();
      const v = m[2]!.replace(/-$/, "");
      if (m[1] === ">=" || m[1] === ">" || m[1] === "^") return words.newer(v);
      if (m[1] === "<") return words.before(v);
      if (m[1] === "<=") return words.older(v);
      return v;
    })
    .join(" / ");
}

/** Numbers of a version, for "is this a big step?" and "which one is newer?". */
export const numbers = (v: string) => (v.match(/\d+/g) ?? []).map(Number);
export function newer(a: string, b: string): number {
  const [x, y] = [numbers(a), numbers(b)];
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  return 0;
}
