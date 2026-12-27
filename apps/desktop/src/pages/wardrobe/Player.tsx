// The 3D player as a component, and small pictures of it for lists.
import { createEffect, createSignal, on, onCleanup, onMount, Show } from "solid-js";
import { assetUrl } from "../../api/client";
import type { SkinVariant } from "../../api/types";
import { t } from "../../lib/i18n";
import { loadImage } from "./pixels";
import { type BackItem, createViewer, type Pose, type Viewer } from "./viewer";

export interface PlayerProps {
  /** Path of the skin, such as `/skin/<sha1>.png`. */
  skin: string;
  variant: SkinVariant;
  /** Shown when the computer cannot draw in 3D. */
  flat: string;
  back?: BackItem;
  backImage?: TexImageSource;
  parts?: number;
  pose?: Pose;
  label: string;
  onReady?: (v: Viewer) => void;
}

export function Player(props: PlayerProps) {
  let canvas!: HTMLCanvasElement;
  const [viewer, setViewer] = createSignal<Viewer>();
  const [flat, setFlat] = createSignal(false);
  onMount(() => {
    try {
      const v = createViewer(canvas, { interactive: true, pose: props.pose ?? "idle" });
      onCleanup(v.dispose);
      setViewer(v);
      props.onReady?.(v);
    } catch (e) {
      console.warn(e);
      setFlat(true);
    }
  });
  createEffect(() => {
    const v = viewer();
    const variant = props.variant;
    if (!v) return;
    let gone = false;
    onCleanup(() => (gone = true));
    // The old skin stays on until the new one is here.
    loadImage(props.skin).then((img) => gone || v.setSkin(img, variant), console.warn);
  });
  createEffect(() => viewer()?.setBack(props.back ?? "none", props.backImage));
  createEffect(() => viewer()?.setParts(props.parts ?? 0xfff));
  createEffect(on([viewer, () => props.pose], ([v, pose]) => pose && v?.setPose(pose), { defer: true }));
  return (
    <Show when={!flat()} fallback={<img class="wd-flat pixelated" src={assetUrl(props.flat)} alt={props.label} />}>
      <canvas ref={canvas} class="wd-canvas" tabindex={0} role="img" aria-label={`${props.label}. ${t("wardrobe.turnHint")}`} />
    </Show>
  );
}

// ---- thumbnails --------------------------------------------------------------------------------

// One hidden viewer draws every thumbnail, because browsers allow only a few 3D contexts.
let studio: Viewer | undefined;
let studioCanvas: HTMLCanvasElement | undefined;
let users = 0;
let queue: (() => void)[] = [];
let pump = 0;

function work() {
  pump = 0;
  const until = performance.now() + 6;
  while (queue.length && performance.now() < until) queue.shift()!();
  if (queue.length) pump = requestAnimationFrame(work);
}

/** A picture of a skin from the front and from behind. `flat` is for computers that cannot draw in 3D. */
export function SkinThumb(props: { path: string; flat: string; variant: SkinVariant; width: number; height: number }) {
  let el!: HTMLCanvasElement;
  const [flat, setFlat] = createSignal(false);
  const [ready, setReady] = createSignal(false);
  users++;
  onCleanup(() => {
    if (--users) return;
    studio?.dispose();
    studio = studioCanvas = undefined;
    queue = [];
  });
  createEffect(() => {
    const { path, variant, width, height } = props;
    let gone = false;
    onCleanup(() => (gone = true));
    // Pictures of a busy site come a little later.
    const patient = () => loadImage(path).catch(() => new Promise<void>((go) => setTimeout(go, 6000)).then(() => (gone ? Promise.reject() : loadImage(path))));
    patient().then(
      (img) => {
        queue.push(() => {
          if (gone) return;
          try {
            studioCanvas ??= document.createElement("canvas");
            const k = Math.min(2, devicePixelRatio);
            el.width = width * k;
            el.height = height * k;
            const ctx = el.getContext("2d")!;
            const shot = (yaw: number, x: number, y: number, size: number) => {
              studio ??= createViewer(studioCanvas!, { pitch: 0.12 });
              studio.setSkin(img, variant);
              studio.face(yaw);
              studio.render(width * k * 0.62 * size, height * k * size);
              ctx.drawImage(studioCanvas!, x * width * k, y * height * k);
            };
            shot(Math.PI + 0.5, 0.45, 0.1, 0.84);
            shot(0.5, -0.02, 0, 1);
            setReady(true);
          } catch {
            setFlat(true);
          }
        });
        pump ||= requestAnimationFrame(work);
      },
      () => gone || setFlat(true),
    );
  });
  return (
    <Show when={!flat()} fallback={<img class="wd-thumb pixelated" src={assetUrl(props.flat)} alt="" onError={(e) => (e.currentTarget.style.visibility = "hidden")} loading="lazy" style={{ width: "auto", height: `${props.height - 20}px` }} />}>
      <canvas ref={el} class="wd-thumb" data-ready={ready() ? "" : undefined} style={{ width: `${props.width}px`, height: `${props.height}px` }} aria-hidden="true" />
    </Show>
  );
}

/** Wings for players without a cape of their own, drawn here so that nothing of the game is needed. */
export function plainWings(): HTMLCanvasElement {
  const c = Object.assign(document.createElement("canvas"), { width: 64, height: 32 });
  const ctx = c.getContext("2d")!;
  // The two faces of the unfolded box, 10 by 20 pixels each. `n` counts from the shoulder.
  for (const x of [24, 36])
    for (let j = 0; j < 20; j++)
      for (let n = 0; n < 10; n++) {
        const end = Math.min(3.5 + j * 0.9, 9.5 - Math.max(0, j - 13) * 0.35);
        const tip = 19 - Math.abs(n - 4) * 0.9 - (n % 3 === 2 ? 1.6 : 0);
        if (n > end || j > tip) continue;
        // Ribs spread from the shoulder like the fingers of a hand.
        const rib = Math.abs((((n + 0.5) / (j + 5)) * 6.2) % 1) < 0.24;
        const rim = n > end - 1 || j > tip - 1 || j < 1 || n < 1;
        const v = (rim ? 108 : rib ? 138 : 176) - j * 1.8;
        ctx.fillStyle = `rgb(${v} ${v * 0.96} ${v * 1.1})`;
        ctx.fillRect(x === 24 ? 33 - n : 36 + n, 2 + j, 1, 1);
      }
  return c;
}
