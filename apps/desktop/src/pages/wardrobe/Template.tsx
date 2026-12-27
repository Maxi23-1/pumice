// The flat, unfolded skin: 64 by 64 pixels to paint on.
import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { t } from "../../lib/i18n";
import { FACES, faceRect, type Layer, skinBoxes, type SkinVariant } from "./model";
import { SIZE } from "./pixels";

export function Template(props: {
  image: ImageData;
  /** Changes when the pixels do. */
  version: number;
  variant: SkinVariant;
  layer: Layer;
  marks: [number, number][];
  onPaint: (at: [number, number] | undefined, phase: "hover" | "down" | "move" | "up") => void;
}) {
  let canvas!: HTMLCanvasElement;
  const [side, setSide] = createSignal(0);
  const small = Object.assign(document.createElement("canvas"), { width: SIZE, height: SIZE });
  onMount(() => {
    const ro = new ResizeObserver(([e]) => setSide(Math.round(e!.contentRect.width * devicePixelRatio)));
    ro.observe(canvas);
    onCleanup(() => ro.disconnect());
  });

  let frame = 0;
  onCleanup(() => cancelAnimationFrame(frame));
  createEffect(() => {
    // Read here, drawn at most once a frame.
    const state = { n: side(), image: props.image, v: props.version, variant: props.variant, layer: props.layer, marks: props.marks };
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => draw(state));
  });

  function draw({ n, image, variant, layer, marks }: { n: number; image: ImageData; variant: SkinVariant; layer: Layer; marks: [number, number][] }) {
    if (!n) return;
    if (canvas.width !== n) canvas.width = canvas.height = n;
    const ctx = canvas.getContext("2d")!;
    const k = n / SIZE;
    const css = getComputedStyle(canvas);
    const colour = (name: string) => css.getPropertyValue(name);
    small.getContext("2d")!.putImageData(image, 0, 0);
    ctx.clearRect(0, 0, n, n);
    ctx.imageSmoothingEnabled = false;
    const boxes = skinBoxes(variant);
    const rects = (l: Layer) => boxes.slice(l * 6, l * 6 + 6).flatMap((b) => FACES.map((f) => faceRect(b, f)));
    const px = (v: number) => Math.round(v * k);
    // The layer that is not being painted stays as a hint of where things are.
    for (const l of [1 - layer, layer] as Layer[]) {
      ctx.globalAlpha = l === layer ? 1 : 0.16;
      for (const [x, y, w, h] of rects(l)) {
        const box = [px(x), px(y), px(x + w) - px(x), px(y + h) - px(y)] as const;
        ctx.fillStyle = colour("--p-raise");
        ctx.fillRect(...box);
        if (l === layer) {
          // A chequered ground shows where the skin is see-through.
          ctx.fillStyle = colour("--p-press");
          for (let j = 0; j < h; j++) for (let i = j % 2; i < w; i += 2) ctx.fillRect(px(x + i), px(y + j), px(x + i + 1) - px(x + i), px(y + j + 1) - px(y + j));
        }
        ctx.drawImage(small, x, y, w, h, ...box);
      }
    }
    ctx.globalAlpha = 1;
    const line = Math.max(1, Math.round(devicePixelRatio));
    for (const [x, y, w, h] of rects(layer)) {
      ctx.fillStyle = "rgb(0 0 0 / .13)";
      if (k > 5) {
        for (let i = 1; i < w; i++) ctx.fillRect(px(x + i), px(y), 1, px(y + h) - px(y));
        for (let j = 1; j < h; j++) ctx.fillRect(px(x), px(y + j), px(x + w) - px(x), 1);
      }
      ctx.strokeStyle = colour("--p-line-strong");
      ctx.lineWidth = line;
      ctx.strokeRect(px(x) + line / 2, px(y) + line / 2, px(x + w) - px(x) - line, px(y + h) - px(y) - line);
    }
    for (const [x, y] of marks) {
      const box = [px(x), px(y), px(x + 1) - px(x), px(y + 1) - px(y)] as const;
      ctx.lineWidth = line * 2;
      ctx.strokeStyle = "#000";
      ctx.strokeRect(box[0] - line, box[1] - line, box[2] + 2 * line, box[3] + 2 * line);
      ctx.lineWidth = line;
      ctx.strokeStyle = "#fff";
      ctx.strokeRect(...box);
    }
  }

  const at = (e: PointerEvent): [number, number] | undefined => {
    const r = canvas.getBoundingClientRect();
    const [x, y] = [Math.floor(((e.clientX - r.left) / r.width) * SIZE), Math.floor(((e.clientY - r.top) / r.height) * SIZE)];
    return x >= 0 && y >= 0 && x < SIZE && y < SIZE ? [x, y] : undefined;
  };
  return (
    <canvas
      ref={canvas}
      class="wd-template"
      role="img"
      aria-label={t("wardrobe.template")}
      onPointerDown={(e) => {
        if (e.button) return;
        canvas.setPointerCapture(e.pointerId);
        props.onPaint(at(e), "down");
      }}
      onPointerMove={(e) => props.onPaint(at(e), e.buttons & 1 ? "move" : "hover")}
      onPointerUp={(e) => props.onPaint(at(e), "up")}
      onPointerCancel={() => props.onPaint(undefined, "up")}
      onPointerLeave={() => props.onPaint(undefined, "hover")}
    />
  );
}
