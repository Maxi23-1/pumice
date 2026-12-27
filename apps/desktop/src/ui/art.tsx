// Original pictures: the logo, icons and default instance pictures.
import { createMemo, Show } from "solid-js";
import { assetUrl, remoteImage } from "../api/client";
import type { Instance } from "../api/types";

/** The mark: a block of pumice whose pores glow in the accent colour. */
export const Logo = (props: { size?: number }) => (
  <svg viewBox="0 0 64 64" width={props.size ?? 28} height={props.size ?? 28} aria-hidden="true">
    <clipPath id="pm-c"><path d="M28.1 5.2a8 8 0 0 1 7.8 0l18 10.1a8 8 0 0 1 4.1 7v19.4a8 8 0 0 1-4.1 7l-18 10.1a8 8 0 0 1-7.8 0l-18-10.1a8 8 0 0 1-4.1-7V22.3a8 8 0 0 1 4.1-7z" /></clipPath>
    <g clip-path="url(#pm-c)">
    <path fill="#e9e4da" d="M0 0h64v64H0z" />
    <path fill="#c4bdb0" d="M32 32 0 13.3V64h32z" />
    <path fill="#9a9286" d="M32 32 64 13.3V64H32z" />
    <ellipse cx="26.5" cy="16" rx="7.6" ry="4.1" fill="#2f2a23" />
    <ellipse cx="26.5" cy="17.07" rx="5.47" ry="2.71" fill="var(--p-accent)" />
    <ellipse cx="41.5" cy="19.6" rx="3.7" ry="2.1" fill="#2f2a23" />
    <ellipse cx="41.5" cy="20.15" rx="2.66" ry="1.39" fill="var(--p-accent)" />
    <ellipse cx="38.6" cy="11.6" rx="2.2" ry="1.2" fill="#2f2a23" />
    <ellipse cx="38.6" cy="11.91" rx="1.58" ry="0.79" fill="var(--p-accent)" />
    <ellipse cx="17.6" cy="33.5" rx="5" ry="6.8" fill="#2f2a23" transform="rotate(-14 17.6 33.5)" />
    <ellipse cx="17.6" cy="35.27" rx="3.6" ry="4.49" fill="var(--p-accent)" transform="rotate(-14 17.6 33.5)" />
    <ellipse cx="25.2" cy="47" rx="2.9" ry="3.9" fill="#2f2a23" transform="rotate(-14 25.2 47)" />
    <ellipse cx="25.2" cy="48.01" rx="2.09" ry="2.57" fill="var(--p-accent)" transform="rotate(-14 25.2 47)" />
    <ellipse cx="12.6" cy="43.6" rx="1.7" ry="2.4" fill="#2f2a23" transform="rotate(-14 12.6 43.6)" />
    <ellipse cx="12.6" cy="44.22" rx="1.22" ry="1.58" fill="var(--p-accent)" transform="rotate(-14 12.6 43.6)" />
    <ellipse cx="45.6" cy="39.5" rx="5.4" ry="7.4" fill="#2f2a23" transform="rotate(14 45.6 39.5)" />
    <ellipse cx="45.6" cy="41.42" rx="3.89" ry="4.88" fill="var(--p-accent)" transform="rotate(14 45.6 39.5)" />
    <ellipse cx="37.6" cy="51.2" rx="2.1" ry="2.9" fill="#2f2a23" transform="rotate(14 37.6 51.2)" />
    <ellipse cx="37.6" cy="51.95" rx="1.51" ry="1.91" fill="var(--p-accent)" transform="rotate(14 37.6 51.2)" />
    <ellipse cx="53" cy="28.6" rx="1.8" ry="2.7" fill="#2f2a23" transform="rotate(14 53 28.6)" />
    <ellipse cx="53" cy="29.3" rx="1.3" ry="1.78" fill="var(--p-accent)" transform="rotate(14 53 28.6)" />
    </g>
  </svg>
);

/** Colours of land for the drawn charts and patterns: top, side, speckles. No game textures. */
export const BLOCKS: Record<string, { top: string[]; side: string[]; bg: [string, string]; cap?: boolean }> = {
  meadow: { top: ["#7cb556", "#6da549", "#8bc463"], side: ["#8a6242", "#795436", "#9a7050"], bg: ["#bfe3f5", "#7fc0e8"], cap: true },
  stone: { top: ["#a5a8ab", "#94979b", "#b4b7ba"], side: ["#8b8e92", "#7c7f83", "#9a9da1"], bg: ["#dfe3e8", "#b4bcc6"] },
  dune: { top: ["#ecd9a0", "#e1cb8c", "#f4e5b5"], side: ["#d9c283", "#cdb473", "#e5d096"], bg: ["#fff0c9", "#f7c46c"] },
  ember: { top: ["#e2622b", "#c94a1c", "#ffb04a"], side: ["#7c2b1a", "#64200f", "#e2622b"], bg: ["#4b1a14", "#1f0a09"] },
  tide: { top: ["#4aa6e0", "#3a92cd", "#74c2ee"], side: ["#2e7bb5", "#266a9e", "#4aa6e0"], bg: ["#cdeffc", "#6fd0e6"] },
  aurum: { top: ["#a9abae", "#96999c", "#f7d25c"], side: ["#8d9094", "#7d8084", "#f1c232"], bg: ["#5c5140", "#2e271c"] },
  gem: { top: ["#a9abae", "#96999c", "#7defe6"], side: ["#8d9094", "#7d8084", "#4fd8cf"], bg: ["#24555c", "#102c33"] },
  void: { top: ["#e6e8b0", "#d9dba0", "#f1f3c6"], side: ["#d3d599", "#c5c78a", "#e0e2a9"], bg: ["#3a2952", "#150e22"] },
  timber: { top: ["#b98d57", "#a87d49", "#c99d67"], side: ["#6d5130", "#5e4527", "#7c5e3a"], bg: ["#d6e8b9", "#8db26a"] },
  frost: { top: ["#ffffff", "#eef5fb", "#f7fbff"], side: ["#c8e1f3", "#b6d3e8", "#dceefb"], bg: ["#e8f4ff", "#a3cbee"], cap: true },
  geode: { top: ["#b48be8", "#9c70d6", "#d3b4f7"], side: ["#8459c2", "#724aae", "#a77be0"], bg: ["#efe2ff", "#b796ea"] },
  petal: { top: ["#f3aecb", "#e996b8", "#fbc9dd"], side: ["#b98d6b", "#a77c5b", "#c99e7c"], bg: ["#ffe9f1", "#f5b6cf"], cap: true },
};

/** Backgrounds an icon can stand on. */
export const TONES = {
  sky: ["#8fd0ff", "#3d7df0"],
  sea: ["#a8f0fb", "#1b97b8"],
  mint: ["#b6f2cf", "#2fa57c"],
  leaf: ["#c4ec9a", "#4f9a45"],
  lemon: ["#fff0b0", "#f2b632"],
  sunset: ["#ffd6a1", "#f0824b"],
  cherry: ["#ffa9a0", "#c23a45"],
  rose: ["#ffc9da", "#e2568c"],
  grape: ["#dcc5ff", "#7750d6"],
  night: ["#46567d", "#151c30"],
  stone: ["#dbe1ec", "#7f8aa0"],
  paper: ["#ffffff", "#dfe5ee"],
} satisfies Record<string, [string, string]>;
export type Tone = keyof typeof TONES;

/** The pictures in `public/art/icons`, made by `art/icons.py`, each with the background it looks best on. */
const ICONS: Record<string, Tone> = {
  meadow: "sky",
  grass: "sky",
  petal: "mint",
  island: "sea",
  frost: "sea",
  dune: "sunset",
  ember: "night",
  tide: "lemon",
  timber: "leaf",
  castle: "sunset",
  camp: "night",
  mushroom: "mint",
  stone: "stone",
  ore: "lemon",
  gem: "night",
  geode: "night",
  aurum: "leaf",
  void: "night",
  sword: "sky",
  pickaxe: "sunset",
  axe: "leaf",
  bow: "mint",
  shield: "stone",
  potion: "grape",
  book: "lemon",
  map: "sea",
  key: "grape",
  lantern: "night",
  flame: "night",
  bolt: "grape",
  rocket: "night",
  gear: "sunset",
  train: "sea",
  robot: "grape",
  slime: "lemon",
  bee: "sky",
  cat: "mint",
  ghost: "grape",
  pumpkin: "night",
  apple: "leaf",
  cake: "rose",
  heart: "rose",
  star: "sky",
  moon: "night",
  crown: "cherry",
  trophy: "cherry",
  note: "rose",
};
export const BLOCK_NAMES = Object.keys(ICONS);
/** Offered without asking: the little landscapes, which suit any name. */
const DEFAULTS = ["meadow", "island", "timber", "petal", "castle", "frost", "tide", "mushroom", "gem", "dune", "geode", "camp", "ember", "aurum", "grass", "void"];

const hash = (s: string) => {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
};

/** `sword@night`: a picture and, optionally, the background somebody chose for it. */
export const splitIcon = (name: string): { icon: string; tone: Tone } => {
  const [icon = "", tone = ""] = name.split("@");
  const known = ICONS[icon] ? icon : "stone";
  return { icon: known, tone: (tone in TONES ? tone : ICONS[known]) as Tone };
};

/** One of the built-in pictures on its background. */
export function Block(props: { name: string; size?: number; class?: string }) {
  const at = createMemo(() => splitIcon(props.name));
  const px = () => `${props.size ?? 64}px`;
  return (
    <span class={`tile-icon art-icon ${props.class ?? ""}`} style={{ width: px(), height: px(), "background-image": `linear-gradient(${TONES[at().tone].join(",")})` }} aria-hidden="true">
      <img src={`art/icons/${at().icon}.webp`} alt="" loading="lazy" decoding="async" draggable={false} />
    </span>
  );
}

/** Stable default picture for an instance without an icon. */
export const defaultBlock = (id: string) => DEFAULTS[hash(id) % DEFAULTS.length]!;
export const randomBlock = () => DEFAULTS[Math.floor(Math.random() * DEFAULTS.length)]!;

export function InstanceIcon(props: { instance: Pick<Instance, "id" | "look">; size?: number }) {
  const size = () => props.size ?? 48;
  const icon = () => props.instance.look?.icon ?? undefined;
  const src = () => {
    const i = icon();
    if (!i) return undefined;
    if (i.startsWith("file:")) return assetUrl(`/instance/${encodeURIComponent(props.instance.id)}/${encodeURIComponent(i.slice(5))}`);
    if (i.startsWith("https:")) return remoteImage(i, 128);
    return undefined;
  };
  return (
    <Show
      when={src()}
      fallback={<Block name={icon()?.startsWith("block:") ? icon()!.slice(6) : defaultBlock(props.instance.id)} size={size()} />}
    >
      {(s) => <img class="tile-icon" src={s()} width={size()} height={size()} style={{ width: `${size()}px`, height: `${size()}px` }} alt="" loading="lazy" decoding="async" />}
    </Show>
  );
}

/** Icon of a mod, pack or server from the web, with a neutral placeholder. */
export function RemoteIcon(props: { url: string | null | undefined; size?: number; name?: string }) {
  const size = () => props.size ?? 48;
  return (
    <Show
      when={remoteImage(props.url, size() > 64 ? 192 : 96)}
      fallback={
        <span
          class="tile-icon"
          style={{ width: `${size()}px`, height: `${size()}px`, display: "grid", "place-items": "center", "font-weight": 700, "font-size": `${size() * 0.42}px`, color: "var(--p-ink-3)" }}
        >
          {(props.name ?? "?").trim().charAt(0).toUpperCase()}
        </span>
      }
    >
      {(s) => <img class="tile-icon" src={s()} style={{ width: `${size()}px`, height: `${size()}px` }} alt="" loading="lazy" decoding="async" />}
    </Show>
  );
}

export const Head = (props: { account: string; size?: number }) => (
  <img class="head" src={assetUrl(`/head/${encodeURIComponent(props.account)}?s=64`)} width={props.size ?? 36} height={props.size ?? 36} alt="" />
);
