// Marks of mod loaders, server software and stores, each in the colour people know it by.
import { Show } from "solid-js";
import { loaderIcons } from "./loader-data";
import { Icon, type IconName } from "./kit";

/** Hues only. `readable` below keeps them legible on light and dark cards. */
const COLOURS: Record<string, string> = {
  fabric: "#dbb69b",
  forge: "#959eef",
  neoforge: "#f99e6b",
  quilt: "#c796f9",
  optifine: "#e86a6a",
  liteloader: "#7ab0ee",
  paper: "#eeaaaa",
  purpur: "#c3abf7",
  folia: "#a5e388",
  spigot: "#f1cc84",
  bukkit: "#f6af7b",
  bungeecord: "#d2d080",
  velocity: "#83d5ef",
  waterfall: "#78a4fb",
  sponge: "#f9e580",
  geyser: "#5bd38a",
  horizon: "#f0a868",
  iris: "#6fb7ff",
  discord: "#5865f2",
};
/** Our own drawing for Rust Edition: a sun of blocks over the sea. Not the logo of the Horizon project. */
const HORIZON =
  '<svg viewBox="0 0 24 24" fill="currentColor"><path d="M9 5h6v2h2v2h1v6H6V9h1V7h2z"/><path d="M11 0h2v3h-2zM3 4h2v2H3zM19 4h2v2h-2zM0 11h3v2H0zM21 11h3v2h-3z" opacity=".75"/><path d="M0 17h24v2H0z"/><path d="M4 21h7v2H4zM14 21h6v2h-6z" opacity=".6"/></svg>';
const line = (d: string) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${d}</svg>`;
/** Simple marks drawn for Pumice, for projects whose own logo is a picture. */
const EXTRA: Record<string, [colour: string, svg: string]> = {
  leaf: ["#7ccf8a", line('<path d="M20 4C10 4 5 8.500 5 14a5 5 0 0 0 5 5c6 0 10-5 10-15Z"/><path d="M4 21c2-5 5.500-8.500 10-11"/>')],
  pufferfish: ["#f2b84b", line('<circle cx="11" cy="12" r="6.500"/><path d="m17 10 4-2.500v9L17 14M11 5.500V3M6.400 7.400 4.700 5.700M6.400 16.600l-1.700 1.700M11 18.500V21"/><path d="M8.500 11h.01"/>')],
  divinemc: ["#c9b6ff", line('<ellipse cx="12" cy="5" rx="5" ry="2"/><path d="M12 10v11M7.500 14.500h9"/>')],
  leaves: ["#9ad06a", line('<path d="M12 21v-8"/><path d="M12 13c0-5-3-8-8-8 0 5 3 8 8 8ZM12 10c0-4 3-7 8-7 0 5-3 8-8 8"/>')],
  canvas: ["#6fc8d8", line('<rect x="4" y="4" width="16" height="12" rx="1.500"/><path d="m7 21 2.500-5M17 21l-2.500-5M7.500 12.500l3-3.500 2.500 2.500 1.500-1.500 2 2.500"/>')],
  arclight: ["#ffd166", line('<path d="M4 18a8 8 0 0 1 16 0"/><path d="m13 6-3 5h4l-3 5"/>')],
  mohist: ["#e08a6d", line('<path d="M12 3 4 7.500v9L12 21l8-4.500v-9L12 3Z"/><path d="M8.500 15.500v-6l3.500 3.500 3.500-3.500v6"/>')],
  youer: ["#79b8f2", line('<path d="M12 3 4 7.500v9L12 21l8-4.500v-9L12 3Z"/><path d="m8.500 8.500 3.500 4 3.500-4M12 12.500V16"/>')],
};
const mark = (name: string) => (name === "horizon" ? HORIZON : (loaderIcons[name] ?? EXTRA[name]?.[1]));
/** Things without a mark of their own. */
const FALLBACK: Record<string, IconName> = { vanilla: "box", datapack: "braces", minecraft: "box" };

export function LoaderIcon(props: { name: string | null | undefined; size?: number; plain?: boolean }) {
  const name = () => (props.name ?? "vanilla").toLowerCase();
  const colour = () => COLOURS[name()] ?? EXTRA[name()]?.[0];
  const px = () => `${props.size ?? 20}px`;
  return (
    <Show when={mark(name())} fallback={<Icon name={FALLBACK[name()] ?? "server"} size={props.size ?? 20} />}>
      {(svg) => (
        <span
          class="loader-icon"
          aria-hidden="true"
          style={{ width: px(), height: px(), color: props.plain || !colour() ? undefined : `color-mix(in oklab, ${colour()}, var(--p-ink) 18%)` }}
          innerHTML={svg()}
        />
      )}
    </Show>
  );
}
