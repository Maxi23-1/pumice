import type { Mode, Seed } from "./palette";

/** Theme file format v1. Documented in sdk/plugin/THEMES.md; validated in Rust on import. */
export interface Theme {
  pumiceTheme: 1;
  id: string;
  name: string;
  author?: string;
  version?: string;
  description?: string;
  license?: string;
  homepage?: string;
  modes: Mode[];
  /** Structural look: `classic` is soft and rounded, `blocks` is the game's own pixel look. */
  style: "classic" | "blocks";
  seed: Partial<Seed>;
  tokens?: { all?: Record<string, string>; dark?: Record<string, string>; light?: Record<string, string> };
  layout?: Record<string, unknown>;
  css?: string;
  fonts?: { family: string; file: string; weight?: string; italic?: boolean }[];
  /** Id of the plugin that brings this theme. Such themes are read-only. */
  plugin?: string | null;
  preview?: string | null;
  /** Comes with the launcher and cannot be edited, only copied. */
  builtin?: boolean;
}

export const BUILTIN: Theme[] = [
  {
    pumiceTheme: 1,
    id: "pumice",
    name: "Pumice",
    description: "Soft stone greys that take on a hint of your colour.",
    modes: ["dark", "light"],
    style: "classic",
    seed: {},
    builtin: true,
  },
  {
    pumiceTheme: 1,
    id: "blocks",
    name: "Blocks",
    description: "The look of the game's own menus: pixels, bevels and dirt.",
    modes: ["dark"],
    style: "blocks",
    seed: { tint: 0, contrast: 0.7 },
    // The greys sit on dark earth, so they are fixed instead of derived.
    tokens: {
      all: {
        "--p-bg": "#1d1510",
        "--p-sheet": "#16110d",
        "--p-card": "#3a3a3e",
        "--p-raise": "#46464b",
        "--p-hover": "#4d4d52",
        "--p-press": "#29292c",
        "--p-line": "#1c1c1e",
        "--p-line-strong": "#6c6c73",
        "--p-ink": "#ffffff",
        "--p-ink-2": "#dcdce0",
        "--p-ink-3": "#b6b6bc",
        "--p-side": "#38383c",
      },
    },
    builtin: true,
  },
  {
    pumiceTheme: 1,
    id: "obsidian",
    name: "Obsidian",
    description: "True black for OLED screens, with crisp edges.",
    modes: ["dark"],
    style: "classic",
    seed: { black: true, tint: 0.08, contrast: 0.62 },
    tokens: { all: { "--p-radius-m": "10px", "--p-radius-l": "14px" } },
    builtin: true,
  },
  {
    pumiceTheme: 1,
    id: "lagoon",
    name: "Lagoon",
    description: "Cool blue-green depths, whatever your accent is.",
    modes: ["dark", "light"],
    style: "classic",
    seed: { hue: 210, tint: 0.68, contrast: 0.55 },
    builtin: true,
  },
  {
    pumiceTheme: 1,
    id: "nether",
    name: "Nether",
    description: "Warm, dark reds lit by embers.",
    modes: ["dark"],
    style: "classic",
    seed: { hue: 22, tint: 0.85, contrast: 0.5 },
    builtin: true,
  },
  {
    pumiceTheme: 1,
    id: "contrast",
    name: "High contrast",
    description: "Maximum legibility, visible borders everywhere.",
    modes: ["dark", "light"],
    style: "classic",
    seed: { tint: 0, contrast: 1 },
    tokens: {
      all: { "--p-elev-1": "0 0 0 1.5px var(--p-line-strong)", "--p-elev-2": "0 0 0 2px var(--p-ink-3)" },
      dark: { "--p-ink": "#ffffff", "--p-ink-2": "#e6e6e6", "--p-ink-3": "#c4c4c4", "--p-line": "#6a6a6a", "--p-line-strong": "#9a9a9a" },
      light: { "--p-ink": "#000000", "--p-ink-2": "#1f1f1f", "--p-ink-3": "#3d3d3d", "--p-line": "#8a8a8a", "--p-line-strong": "#4d4d4d" },
    },
    builtin: true,
  },
];
