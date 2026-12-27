import { isHex } from "./color";
import { buildPalette, DEFAULT_SEED, type Mode, type Palette, type Seed } from "./palette";
import type { Theme } from "./themes";

export interface Look {
  theme: Theme;
  mode: "auto" | Mode;
  accent: string | null;
}

const dark = typeof matchMedia === "undefined" ? undefined : matchMedia("(prefers-color-scheme: dark)");

export function effectiveMode(look: Look): Mode {
  const wanted: Mode = look.mode === "auto" ? (dark?.matches === false ? "light" : "dark") : look.mode;
  return look.theme.modes.includes(wanted) ? wanted : look.theme.modes[0]!;
}

export function seedOf(look: Look): Seed {
  const seed = { ...DEFAULT_SEED, ...look.theme.seed };
  if (look.accent && isHex(look.accent)) seed.accent = look.accent;
  return seed;
}

/** Every custom property a look sets, palette first and theme tokens on top. */
export function variablesOf(look: Look): Palette & Record<string, string> {
  const mode = effectiveMode(look);
  return { ...buildPalette(seedOf(look), mode), ...look.theme.tokens?.all, ...look.theme.tokens?.[mode] };
}

/** Apply a look to the document. Cheap enough to run on every step of a colour picker drag. */
export function applyLook(look: Look, el: HTMLElement = document.documentElement) {
  const vars = variablesOf(look);
  const mode = effectiveMode(look);
  // One stylesheet swap is cheaper than setting forty inline properties.
  const css = `:root{${Object.entries(vars)
    .map(([k, v]) => `${k}:${v}`)
    .join(";")}}`;
  sheet("pumice-vars").textContent = css;
  sheet("pumice-theme-css").textContent = look.theme.css ?? "";
  el.dataset.mode = mode;
  el.dataset.style = look.theme.style;
  el.dataset.theme = look.theme.id;
  // Read by index.html before any script loads, so the first frame already has the right colours.
  try {
    localStorage.setItem("pumice.paint", JSON.stringify({ css, mode, style: look.theme.style }));
  } catch {
    /* storage can be unavailable */
  }
}

function sheet(id: string): HTMLStyleElement {
  let el = document.getElementById(id) as HTMLStyleElement | null;
  if (!el) {
    el = document.createElement("style");
    el.id = id;
    document.head.append(el);
  }
  return el;
}

export function onSystemMode(fn: () => void) {
  dark?.addEventListener("change", fn);
}
