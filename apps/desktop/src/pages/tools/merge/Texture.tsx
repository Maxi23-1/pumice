// Pictures of a pack: a small still for lists, and a canvas that plays animations like the game.
import { createEffect, onCleanup, onMount, Show } from "solid-js";
import { assetUrl } from "../../../api/client";
import type { PackCategory, RespackCandidate } from "../../../api/types";
import { Icon } from "../../../ui/kit";
import { categoryIcon } from "./model";

const add = (url: string, q: string) => assetUrl(`${url}${url.includes("?") ? "&" : "?"}${q}`);

/** First frame, shrunk by the core. Files that are not pictures show their kind. */
export function Thumb(props: { candidate: RespackCandidate | undefined; category: PackCategory; size: number }) {
  return (
    <span class="mg-thumb" style={{ width: `${props.size}px`, height: `${props.size}px` }}>
      <Show when={props.candidate?.width ? props.candidate : undefined} fallback={<Icon name={categoryIcon(props.category)} size={Math.round(props.size * 0.46)} />}>
        {(c) => <img class="pixelated" src={add(c().url, `frame=0&size=${props.size > 40 ? 128 : 64}`)} alt="" loading="lazy" decoding="async" />}
      </Show>
    </span>
  );
}

interface Timing {
  frames: { index: number; ticks: number }[];
  interpolate: boolean;
}
const timings = new Map<string, Promise<Timing | undefined>>();

/** The speed and order of an animation. Without them it plays at the speed of the game's default. */
function timingOf(url: string): Promise<Timing | undefined> {
  const [path] = url.split("?");
  let p = timings.get(url);
  if (!p) {
    p = fetch(assetUrl(`${path}.mcmeta`))
      .then((r) => (r.ok ? r.json() : undefined))
      .then((m) => {
        const a = m?.animation;
        if (!a) return undefined;
        const usual = Math.max(1, a.frametime ?? 1);
        const list = Array.isArray(a.frames) ? a.frames.map((f: number | { index: number; time?: number }) => (typeof f === "number" ? { index: f, ticks: usual } : { index: f.index, ticks: Math.max(1, f.time ?? usual) })) : [];
        return { frames: list.length ? list : [{ index: -1, ticks: usual }], interpolate: !!a.interpolate };
      })
      .catch(() => undefined);
    if (timings.size > 200) timings.clear();
    timings.set(url, p);
  }
  return p;
}

/** One texture at a whole number of screen pixels per texel, playing when it is animated. */
export function Texture(props: { candidate: RespackCandidate; zoom: number; playing: boolean; label: string }) {
  let canvas!: HTMLCanvasElement;
  const frames = () => Math.max(1, props.candidate.frames ?? 1);
  const w = () => props.candidate.width ?? 16;
  const h = () => Math.max(1, Math.round((props.candidate.height ?? 16) / frames()));
  onMount(() => {
    createEffect(() => {
      const c = props.candidate;
      const [fw, fh, n] = [w(), h(), frames()];
      const playing = props.playing && n > 1;
      const img = new Image();
      let raf = 0;
      let gone = false;
      const ctx = canvas.getContext("2d")!;
      const paint = (a: number, b?: number, mix = 0) => {
        ctx.globalAlpha = 1;
        ctx.clearRect(0, 0, fw, fh);
        ctx.drawImage(img, 0, a * fh, fw, fh, 0, 0, fw, fh);
        if (b !== undefined && mix > 0) {
          ctx.globalAlpha = mix;
          ctx.drawImage(img, 0, b * fh, fw, fh, 0, 0, fw, fh);
        }
      };
      img.onload = async () => {
        if (gone) return;
        canvas.width = fw;
        canvas.height = fh;
        ctx.imageSmoothingEnabled = false;
        paint(0);
        if (!playing) return;
        const meta = await timingOf(c.url);
        if (gone) return;
        const list = meta && meta.frames[0]!.index >= 0 ? meta.frames.filter((f) => f.index < n) : Array.from({ length: n }, (_, index) => ({ index, ticks: meta?.frames[0]?.ticks ?? 1 }));
        const total = list.reduce((s, f) => s + f.ticks, 0) * 50;
        if (!list.length) return;
        let shown = -1;
        const tick = (now: number) => {
          let rest = (now % total) / 50;
          let i = 0;
          while (rest >= list[i]!.ticks) rest -= list[i++]!.ticks;
          if (meta?.interpolate) paint(list[i]!.index, list[(i + 1) % list.length]!.index, rest / list[i]!.ticks);
          else if (shown !== i) paint(list[(shown = i)]!.index);
          raf = requestAnimationFrame(tick);
        };
        raf = requestAnimationFrame(tick);
      };
      img.src = assetUrl(c.url);
      onCleanup(() => {
        gone = true;
        img.onload = null;
        cancelAnimationFrame(raf);
      });
    });
  });
  return <canvas ref={canvas} class="pixelated" role="img" aria-label={props.label} style={{ width: `${w() * props.zoom}px`, height: `${h() * props.zoom}px` }} />;
}
