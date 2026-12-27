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
const mark = (name: string) => (name === "horizon" ? HORIZON : loaderIcons[name]);

/** Things without a mark of their own. */
const FALLBACK: Record<string, IconName> = { vanilla: "box", datapack: "braces", minecraft: "box" };

export function LoaderIcon(props: { name: string | null | undefined; size?: number; plain?: boolean }) {
  const name = () => (props.name ?? "vanilla").toLowerCase();
  const px = () => `${props.size ?? 20}px`;
  return (
    <Show when={mark(name())} fallback={<Icon name={FALLBACK[name()] ?? "server"} size={props.size ?? 20} />}>
      {(svg) => (
        <span
          class="loader-icon"
          aria-hidden="true"
          style={{ width: px(), height: px(), color: props.plain || !COLOURS[name()] ? undefined : `color-mix(in oklab, ${COLOURS[name()]}, var(--p-ink) 18%)` }}
          innerHTML={svg()}
        />
      )}
    </Show>
  );
}
