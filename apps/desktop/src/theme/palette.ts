import { alpha, contrast, hexToLch, lchToHex, mix, readableOn } from "./color";

export type Mode = "dark" | "light";

/** What a theme starts from. Everything else can be derived. */
export interface Seed {
  /** Main colour, `#rrggbb`. */
  accent: string;
  /** How much of the accent's hue leaks into the greys, 0 to 1. */
  tint: number;
  /** Separation between surfaces and strength of text, 0 to 1. 0.5 is the default look. */
  contrast: number;
  /** Hue of the greys, when it should not follow the accent. */
  hue?: number;
  /** True black background in dark mode, for OLED screens. */
  black?: boolean;
}

/** The public colour tokens. Documented in sdk/plugin/THEMES.md; renaming one breaks themes. */
export const COLOR_TOKENS = [
  "--p-bg",
  "--p-sheet",
  "--p-card",
  "--p-raise",
  "--p-hover",
  "--p-press",
  "--p-line",
  "--p-line-strong",
  "--p-ink",
  "--p-ink-2",
  "--p-ink-3",
  "--p-accent",
  "--p-accent-hover",
  "--p-accent-press",
  "--p-accent-ink",
  "--p-accent-text",
  "--p-accent-soft",
  "--p-accent-line",
  "--p-side",
  "--p-ok",
  "--p-ok-soft",
  "--p-warn",
  "--p-warn-soft",
  "--p-danger",
  "--p-danger-soft",
  "--p-info",
  "--p-info-soft",
  "--p-scrim",
  "--p-shadow",
] as const;

export type ColorToken = (typeof COLOR_TOKENS)[number];
export type Palette = Record<ColorToken, string>;

export const DEFAULT_SEED: Seed = { accent: "#4c9dff", tint: 0.18, contrast: 0.5 };

export function buildPalette(seed: Seed, mode: Mode): Palette {
  const a = hexToLch(seed.accent);
  const h = seed.hue ?? a.h;
  // A grey accent must not tint anything.
  const chroma = (max: number) => (seed.hue === undefined && a.c < 0.02 ? 0 : max * 2 * seed.tint);
  const k = 0.7 + seed.contrast * 0.6;
  const grey = (l: number, c = 0.02) => lchToHex({ l, c: chroma(c), h });

  const dark = mode === "dark";
  const base = dark ? (seed.black ? 0 : 0.175) : 0.925;
  const s = dark
    ? {
        bg: seed.black ? "#000000" : grey(base),
        sheet: grey(base + 0.038 * k),
        card: grey(base + 0.078 * k),
        raise: grey(base + 0.118 * k),
        hover: grey(base + 0.142 * k),
        press: grey(base + 0.09 * k),
        line: grey(base + 0.13 * k),
        lineStrong: grey(base + 0.22 * k),
        ink: grey(0.965, 0.012),
        ink2: grey(0.79 + 0.04 * seed.contrast, 0.02),
        ink3: grey(0.62 + 0.06 * seed.contrast, 0.022),
      }
    : {
        bg: grey(base, 0.022),
        sheet: grey(0.967, 0.012),
        card: grey(1, 0),
        raise: grey(0.952, 0.014),
        hover: grey(0.925, 0.018),
        press: grey(0.9, 0.02),
        line: grey(0.905 - 0.03 * seed.contrast, 0.018),
        lineStrong: grey(0.82 - 0.05 * seed.contrast, 0.024),
        ink: grey(0.235, 0.024),
        ink2: grey(0.42, 0.028),
        ink3: grey(0.565 - 0.05 * seed.contrast, 0.028),
      };

  const accent = seed.accent.toLowerCase();
  const inkDark = lchToHex({ l: 0.2, c: Math.min(a.c, 0.045), h: a.h });
  const accentInk = contrast(accent, inkDark) >= contrast(accent, "#ffffff") * 0.8 ? inkDark : "#ffffff";
  const shift = (d: number) => lchToHex({ ...a, l: Math.min(0.97, Math.max(0.08, a.l + d)) });

  const status = (hue: number, c: number) => {
    const raw = lchToHex({ l: dark ? 0.76 : 0.52, c, h: hue });
    return readableOn(raw, s.card, 4.5);
  };
  const ok = status(150, 0.15);
  const warn = status(70, 0.14);
  const danger = status(25, 0.17);
  const info = status(245, 0.12);
  const soft = (c: string) => mix(s.sheet, c, dark ? 0.16 : 0.13);

  return {
    "--p-bg": s.bg,
    "--p-sheet": s.sheet,
    "--p-card": s.card,
    "--p-raise": s.raise,
    "--p-hover": s.hover,
    "--p-press": s.press,
    "--p-line": s.line,
    "--p-line-strong": s.lineStrong,
    "--p-ink": s.ink,
    "--p-ink-2": s.ink2,
    "--p-ink-3": readableOn(s.ink3, s.sheet, 4.5),
    "--p-accent": accent,
    "--p-accent-hover": shift(dark ? 0.035 : -0.025),
    "--p-accent-press": shift(-0.06),
    "--p-accent-ink": accentInk,
    "--p-accent-text": readableOn(accent, s.card, 4.6),
    "--p-accent-soft": soft(accent),
    "--p-accent-line": mix(s.sheet, accent, 0.42),
    "--p-side": mix(dark ? s.bg : s.sheet, accent, dark ? 0.04 : 0.055),
    "--p-ok": ok,
    "--p-ok-soft": soft(ok),
    "--p-warn": warn,
    "--p-warn-soft": soft(warn),
    "--p-danger": danger,
    "--p-danger-soft": soft(danger),
    "--p-info": info,
    "--p-info-soft": soft(info),
    "--p-scrim": alpha(dark ? "#000000" : grey(0.2, 0.03), dark ? 0.62 : 0.38),
    "--p-shadow": dark ? "0 0 0" : hexToTriplet(grey(0.3, 0.04)),
  };
}

function hexToTriplet(hex: string): string {
  const n = parseInt(hex.slice(1), 16);
  return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
}

/** Accent choices offered in onboarding and settings. */
export const ACCENTS = [
  { id: "sky", hex: "#4c9dff" },
  { id: "glowstone", hex: "#f5b83d" },
  { id: "copper", hex: "#e8784a" },
  { id: "redstone", hex: "#e5484d" },
  { id: "cherry", hex: "#ec6fa4" },
  { id: "amethyst", hex: "#9d74e8" },
  { id: "lapis", hex: "#4c7df0" },
  { id: "diamond", hex: "#35b6d8" },
  { id: "prismarine", hex: "#2fae95" },
  { id: "emerald", hex: "#2fb35c" },
  { id: "slime", hex: "#9ccb3b" },
  { id: "quartz", hex: "#b9b4ac" },
  { id: "obsidian", hex: "#6b6480" },
] as const;
