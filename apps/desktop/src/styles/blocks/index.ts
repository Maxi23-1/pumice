// Everything the "Blocks" style needs besides colours. Only ever imported dynamically, by
// theme/apply.ts, so that nobody pays for it who does not use it.
import "../blocks.css";
import { assetUrl } from "../../api/client";
import { contrast, hexToLch, lchToHex, mix, readableOn } from "../../theme/color";
import { PIXELS } from "./icon-pixels";

const root = document.documentElement;

/** Resolves when the first frame in this style can be painted without a flash. */
export async function prepare(): Promise<void> {
  // DirectWrite is the only text renderer that smears aligned edges; it gets the colour glyphs.
  const crisp = /Windows/.test(navigator.userAgent);
  root.toggleAttribute("data-crisp", crisp);
  watchPixelRatio();
  const family = crisp ? "Pumice Pixel Crisp" : "Pumice Pixel";
  await Promise.race([
    Promise.allSettled([document.fonts.load(`16px "${family}"`), document.fonts.load(`700 16px "${family}"`)]),
    new Promise((done) => setTimeout(done, 1500)),
  ]);
}

// CSS cannot read the pixel ratio, and drawing on whole screen pixels needs it.
function watchPixelRatio() {
  root.style.setProperty("--dpr", String(devicePixelRatio));
  matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener("change", watchPixelRatio, { once: true });
}

const TEXT_COLOURS = ["--p-accent", "--p-ok", "--p-warn", "--p-danger", "--p-info"] as const;

/** Shades of the user's colour for solid faces, and coloured text that reads on every surface here. */
export function shades(vars: Record<string, string>): Record<string, string> {
  const accent = vars["--p-accent"]!;
  const lightest = vars["--p-raise"]!;
  const text = Object.fromEntries(TEXT_COLOURS.map((k) => [k === "--p-accent" ? "--p-accent-text" : k, readableOn(vars[k]!, lightest, 4.5)]));
  const c = hexToLch(accent);
  // Pale colours keep their brightness and get dark letters; the rest get white ones, as in the game.
  const ink = contrast(accent, "#ffffff") >= 2.9 ? "#ffffff" : lchToHex({ l: 0.2, c: Math.min(c.c, 0.05), h: c.h });
  const light = ink !== "#ffffff";
  const face = light ? accent : readableOn(accent, "#ffffff", 4.7);
  return {
    ...text,
    "--bk-accent": face,
    "--bk-accent-ink": ink,
    // White letters leave no room for a lighter face; the white outline marks it.
    "--bk-accent-hover": light ? mix(face, "#ffffff", 0.12) : face,
    "--bk-accent-hi": mix(accent, "#ffffff", 0.45),
    "--bk-accent-lo": mix(face, "#000000", 0.42),
    "--bk-accent-shadow": light ? "var(--u) var(--u) 0 rgb(255 255 255 / 0.3)" : "var(--bk-shadow)",
    "--bk-accent-shade": light ? "rgb(255 255 255 / 0.5)" : "#000",
  };
}

// ---- icons ---------------------------------------------------------------------------------

const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const N = 11;
const cache = new Map<string, string>();

function path(data: string, from: number): string {
  let d = "";
  for (let y = 0; y < N; y++) {
    const bits = DIGITS.indexOf(data[from + y * 2]!) * 64 + DIGITS.indexOf(data[from + y * 2 + 1]!);
    for (let x = 0; x < N; x++) {
      if (!((bits >> x) & 1)) continue;
      const start = x;
      while (x < N && (bits >> x) & 1) x++;
      d += `M${start} ${y}h${x - start}v1h${start - x}z`;
    }
  }
  return d;
}

/** Markup of the pixel version of an icon, with the drop shadow of the game's text. */
export function icon(name: string): string | undefined {
  const data = PIXELS[name];
  if (!data) return undefined;
  let svg = cache.get(name);
  if (!svg) {
    const solid = path(data, 0);
    const light = data.length > N * 2 ? path(data, N * 2) : "";
    svg =
      `<svg viewBox="0 0 12 12" stroke="none">` +
      `<path class="shade" d="${solid}${light}" transform="translate(1 1)" opacity=".6"/>` +
      `<path d="${solid}" fill="currentColor"/>${light && `<path d="${light}" fill="currentColor" opacity=".5"/>`}</svg>`;
    cache.set(name, svg);
  }
  return svg;
}

// ---- textures of the user's own game -------------------------------------------------------

// First match wins: file names changed between versions of the game.
const TEXTURES: Record<string, string[]> = {
  earth: ["gui/options_background.png", "block/dirt.png"],
  button: ["gui/sprites/widget/button.png"],
  "button-hover": ["gui/sprites/widget/button_highlighted.png"],
  "button-off": ["gui/sprites/widget/button_disabled.png"],
};
let wanted = false;

const exists = (url: string) =>
  new Promise<boolean>((done) => {
    const img = new Image();
    img.onload = () => done(img.naturalWidth > 1);
    img.onerror = () => done(false);
    img.src = url;
  });

/** Swap background and buttons for the ones of an installed game. Missing files change nothing. */
export async function gameTextures(on: boolean): Promise<void> {
  if (on === wanted) return;
  wanted = on;
  const found: string[] = [];
  if (on)
    await Promise.all(
      Object.entries(TEXTURES).map(async ([name, files]) => {
        for (const file of files) {
          const url = assetUrl(`/game-texture/${file}`);
          if (!(await exists(url))) continue;
          root.style.setProperty(`--gt-${name}`, `url(${JSON.stringify(url)})`);
          found.push(name);
          return;
        }
      }),
    ).catch(() => {});
  if (on !== wanted) return;
  if (found.length) root.dataset.gt = found.join(" ");
  else {
    delete root.dataset.gt;
    for (const name of Object.keys(TEXTURES)) root.style.removeProperty(`--gt-${name}`);
  }
}
