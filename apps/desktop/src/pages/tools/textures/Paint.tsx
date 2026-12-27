// The pixel editor for one texture. Every change is saved by itself a moment later.
import { createEffect, createMemo, createSignal, For, type JSX, on, onCleanup, onMount, Show } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { StudioAnimation, StudioTexture } from "../../../api/types";
import { pickFile, useFileDrop } from "../../../lib/files";
import { num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { back, canBack, navigate } from "../../../lib/router";
import { Button, ErrorNote, Icon, type IconName, MenuButton, Segmented, Skeleton, Slider, Spinner, Switch, toast, toastError, tooltip } from "../../../ui/kit";
import { assetPlace } from "../merge/model";
import { Colours } from "./Colours";
import { draftPath, fileUrl, nameOf } from "./model";
import { reset } from "./Pack";
import { type Bitmap, clear, copyOf, cut, fetchBitmap, fill, flip, fromHex, getAt, imageData, inside, line, mainColours, NO_SHIFT, paste, type Rect, type RGBA, scale, setAt, type Shift, shift, toHex, toPng, turn } from "./pixels";

type Tool = "brush" | "eraser" | "fill" | "line" | "pick" | "select";
const TOOLS: { id: Tool; key: string; icon?: IconName }[] = [
  { id: "brush", key: "B", icon: "pencil" },
  { id: "eraser", key: "E", icon: "eraser" },
  { id: "fill", key: "F", icon: "paint-bucket" },
  { id: "line", key: "L" },
  { id: "pick", key: "I", icon: "pipette" },
  { id: "select", key: "S", icon: "move" },
];

// Steps to go back stay for as long as the app runs, also when the page is left. Big pictures get fewer.
interface Steps {
  undo: Bitmap[];
  redo: Bitmap[];
}
const history = new Map<string, Steps>();
const MAX_BYTES = 48 * 1024 * 1024;
let clipboard: Bitmap | undefined;
const [recent, setRecent] = createSignal<string[]>([]);
const [colour, setColour] = createSignal("#e25b45");
const [grid, setGrid] = createSignal(true);

export default function Paint(props: { id: string; path: string }) {
  const [tex, setTex] = createSignal<StudioTexture>();
  const [first, setFirst] = createSignal<Bitmap>();
  const [error, setError] = createSignal<unknown>();
  const load = async () => {
    try {
      const x = await call("studio.texture", { id: props.id, path: props.path });
      const b = await fetchBitmap(assetUrl(fileUrl(props.id, "now", props.path, `v=${x.stamp}`)));
      setTex(x);
      setFirst(b);
      setError();
    } catch (e) {
      setError(e);
    }
  };
  onMount(load);
  return (
    <Show when={first() && tex()} fallback={<Show when={error()} fallback={<Skeleton h="70vh" r="var(--p-radius-l)" />}>{(e) => <ErrorNote error={e()} retry={load} />}</Show>}>
      <Easel id={props.id} path={props.path} tex={tex()!} bitmap={first()!} />
    </Show>
  );
}

function Easel(props: { id: string; path: string; tex: StudioTexture; bitmap: Bitmap }) {
  const key = `${props.id}\n${props.path}`;
  const steps = history.get(key) ?? { undo: [], redo: [] };
  history.set(key, steps);
  const draft = useQuery("studio.get", () => ({ id: props.id }));
  let bm = props.bitmap;
  const [version, setVersion] = createSignal(0);
  const [tex, setTex] = createSignal(props.tex);
  const [tool, setToolSignal] = createSignal<Tool>("brush");
  const [size, setSize] = createSignal(1);
  const [mirror, setMirror] = createSignal(false);
  const [zoom, setZoom] = createSignal(16);
  const [frame, setFrame] = createSignal(0);
  const [hover, setHover] = createSignal<[number, number]>();
  const [sel, setSel] = createSignal<Rect>();
  const [state, setState] = createSignal<"saved" | "saving" | "failed">("saved");
  const [peek, setPeek] = createSignal<Bitmap>();
  const [outside, setOutside] = createSignal(false);
  let canvas!: HTMLCanvasElement;
  let stage!: HTMLDivElement;

  // ---- the picture ----

  /** Height of one picture of an animation; for others that of the whole texture. */
  const tall = () => (tex().animation ? Math.max(1, Math.round((tex().frameHeight * bm.w) / tex().width)) : bm.h);
  const frames = () => (version(), Math.max(1, Math.floor(bm.h / tall())));
  const region = (): Rect => (version(), { x: 0, y: Math.min(frame(), frames() - 1) * tall(), w: bm.w, h: tall() });
  const whole = (): Rect => ({ x: 0, y: 0, w: bm.w, h: bm.h });
  const area = () => sel() ?? region();
  const redraw = () => setVersion((v) => v + 1);

  createEffect(() => {
    version();
    const r = region();
    const shown = peek();
    const pic = shown ? cut(shown, { x: 0, y: Math.round((r.y * shown.w) / bm.w), w: shown.w, h: Math.round((r.h * shown.w) / bm.w) }) : cut(bm, r);
    if (canvas.width !== pic.w || canvas.height !== pic.h) Object.assign(canvas, { width: pic.w, height: pic.h });
    canvas.getContext("2d")!.putImageData(imageData(pic), 0, 0);
  });

  // ---- going back ----

  const remember = (before: Bitmap) => {
    steps.undo.push(before);
    steps.redo = [];
    let bytes = 0;
    for (let i = steps.undo.length - 1; i >= 0; i--) {
      bytes += steps.undo[i]!.data.length;
      if (bytes > MAX_BYTES || steps.undo.length - i > 200) {
        steps.undo.splice(0, i + 1);
        break;
      }
    }
  };
  const step = (from: "undo" | "redo") => {
    const next = steps[from].pop();
    if (!next) return;
    steps[from === "undo" ? "redo" : "undo"].push(bm);
    bm = next;
    lifted = undefined;
    adjusting = undefined;
    setShift(NO_SHIFT);
    setSel();
    changed();
  };
  const can = (k: "undo" | "redo") => (version(), steps[k].length > 0);
  /** Do something to the picture as one step. */
  const act = (fn: () => void) => {
    remember(copyOf(bm));
    fn();
    changed();
  };

  // ---- saving ----

  let timer: ReturnType<typeof setTimeout> | undefined;
  let chain: Promise<unknown> = Promise.resolve();
  let alive = true;
  const send = () => {
    timer = undefined;
    const now = copyOf(bm);
    chain = chain.then(async () => {
      try {
        const x = await call("studio.save", { id: props.id, path: props.path, data: await toPng(now) });
        if (!alive) return;
        if (now.w === bm.w && now.h === bm.h) setTex(x);
        if (!timer) setState("saved");
      } catch (e) {
        if (alive) setState("failed");
        toastError(e);
      }
    });
    return chain;
  };
  const changed = () => {
    redraw();
    setState("saving");
    clearTimeout(timer);
    timer = setTimeout(send, 450);
  };
  const flush = () => {
    if (timer) {
      clearTimeout(timer);
      return send();
    }
    return chain;
  };
  onCleanup(() => {
    void flush();
    alive = false;
  });
  /** Read the picture again after something else changed it. */
  const reload = async (keep = true) => {
    const x = await call("studio.texture", { id: props.id, path: props.path });
    const next = await fetchBitmap(assetUrl(fileUrl(props.id, "now", props.path, `v=${x.stamp}&n=${Date.now()}`)));
    if (keep) remember(bm);
    bm = next;
    lifted = undefined;
    setSel();
    setFrame(0);
    setTex(x);
    redraw();
    setState("saved");
  };

  // ---- painting ----

  let stroke: { before: Bitmap; last: [number, number]; from: [number, number]; done: Set<number>; touched: boolean } | undefined;
  /** A piece that was picked up: the picture without it, and where it is now. */
  let lifted: { under: Bitmap; piece: Bitmap; x: number; y: number } | undefined;
  let drag: { from: [number, number]; at: [number, number]; mode: "new" | "move"; before?: Bitmap } | undefined;
  let lastDot: [number, number] | undefined;

  const ink = (): RGBA => (tool() === "eraser" ? [0, 0, 0, 0] : fromHex(colour()));
  const dab = ([x, y]: [number, number]) => {
    const r = area();
    const n = size();
    const o = -Math.floor((n - 1) / 2);
    for (let j = o; j < o + n; j++)
      for (let i = o; i < o + n; i++)
        for (const px of mirror() ? [x + i, bm.w - 1 - x - i] : [x + i]) {
          const at = (y + j) * bm.w + px;
          if (!inside(r, px, y + j) || stroke!.done.has(at)) continue;
          stroke!.done.add(at);
          setAt(bm, px, y + j, ink());
          stroke!.touched = true;
        }
  };
  const finish = () => {
    const s = stroke;
    stroke = undefined;
    if (!s?.touched) return;
    remember(s.before);
    if (tool() !== "eraser") setRecent([colour(), ...recent().filter((c) => c !== colour())].slice(0, 16));
    changed();
  };
  const take = (p: [number, number]) => {
    const c = getAt(bm, ...p);
    if (c[3]) setColour(toHex(c));
    if (tool() === "pick") setTool("brush");
  };
  const setTool = (x: Tool) => {
    if (x !== "select") {
      lifted = undefined;
      if (tool() === "select") setSel();
    }
    setToolSignal(x);
  };

  const place = (e: PointerEvent): [number, number] => {
    const r = canvas.getBoundingClientRect();
    return [Math.floor(((e.clientX - r.left) / r.width) * bm.w), Math.floor(((e.clientY - r.top) / r.height) * tall()) + region().y];
  };
  const moveTo = (x: number, y: number) => {
    const l = lifted!;
    Object.assign(l, { x, y });
    bm = copyOf(l.under);
    paste(bm, l.piece, x, y, region());
    setSel({ x, y, w: l.piece.w, h: l.piece.h });
  };
  const lift = () => {
    const s = sel()!;
    if (lifted) return;
    const under = copyOf(bm);
    clear(under, clip(s));
    lifted = { under, piece: cut(bm, s), x: s.x, y: s.y };
  };
  const clip = (s: Rect): Rect => {
    const r = region();
    const [x, y] = [Math.max(r.x, s.x), Math.max(r.y, s.y)];
    return { x, y, w: Math.max(0, Math.min(r.x + r.w, s.x + s.w) - x), h: Math.max(0, Math.min(r.y + r.h, s.y + s.h) - y) };
  };

  let pan: { x: number; y: number; left: number; top: number } | undefined;
  let space = false;
  const down = (e: PointerEvent) => {
    if (e.button === 1 || (e.button === 0 && space)) {
      e.preventDefault();
      pan = { x: e.clientX, y: e.clientY, left: stage.scrollLeft, top: stage.scrollTop };
      stage.setPointerCapture(e.pointerId);
      return;
    }
    const p = place(e);
    const here = inside(region(), ...p);
    if (e.button === 2) return void (here && take(p));
    if (e.button !== 0) return;
    endAdjust();
    stage.setPointerCapture(e.pointerId);
    if (tool() === "select") {
      const s = sel();
      if (s && inside(s, ...p)) {
        drag = { from: p, at: [s.x, s.y], mode: "move", before: copyOf(bm) };
        lift();
      } else {
        lifted = undefined;
        setSel();
        drag = { from: p, at: p, mode: "new" };
      }
      return;
    }
    if (!here) return;
    if (tool() === "pick") return take(p);
    stroke = { before: copyOf(bm), last: p, from: e.shiftKey && lastDot && tool() !== "line" ? lastDot : p, done: new Set(), touched: false };
    if (tool() === "fill") {
      if (inside(area(), ...p)) {
        fill(bm, area(), ...p, ink(), e.shiftKey);
        stroke.touched = true;
      }
      finish();
    } else for (const q of line(stroke.from, p)) dab(q);
    lastDot = p;
    redraw();
  };
  const move = (e: PointerEvent) => {
    if (pan) return void stage.scrollTo(pan.left - (e.clientX - pan.x), pan.top - (e.clientY - pan.y));
    const p = place(e);
    setHover(inside(region(), ...p) ? p : undefined);
    if (drag) {
      const r = region();
      if (drag.mode === "move") {
        moveTo(drag.at[0] + p[0] - drag.from[0], drag.at[1] + p[1] - drag.from[1]);
        return redraw();
      }
      const lim = (v: number, a: number, n: number) => Math.min(a + n - 1, Math.max(a, v));
      const [x0, x1] = [lim(drag.from[0], r.x, r.w), lim(p[0], r.x, r.w)].sort((a, b) => a - b) as [number, number];
      const [y0, y1] = [lim(drag.from[1], r.y, r.h), lim(p[1], r.y, r.h)].sort((a, b) => a - b) as [number, number];
      return void setSel({ x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 });
    }
    if (!stroke) return;
    if (tool() === "line") {
      bm = copyOf(stroke.before);
      stroke.done.clear();
      for (const q of line(stroke.from, p)) dab(q);
    } else for (const q of line(stroke.last, p)) dab(q);
    stroke.last = p;
    lastDot = p;
    redraw();
  };
  const up = () => {
    pan = undefined;
    if (drag?.mode === "move" && lifted && (lifted.x !== drag.at[0] || lifted.y !== drag.at[1])) {
      remember(drag.before!);
      changed();
    }
    drag = undefined;
    finish();
  };
  const nudge = (dx: number, dy: number) => {
    const s = sel();
    if (!s) return;
    act(() => {
      lift();
      moveTo(lifted!.x + dx, lifted!.y + dy);
    });
  };
  const copySel = () => {
    clipboard = cut(bm, area());
    toast({ tone: "ok", title: t("common.copied"), ms: 1500 });
  };
  const pasteIn = () => {
    if (!clipboard) return;
    setTool("select");
    const r = region();
    act(() => {
      lifted = { under: copyOf(bm), piece: clipboard!, x: 0, y: 0 };
      moveTo(r.x + Math.max(0, Math.floor((r.w - clipboard!.w) / 2)), r.y + Math.max(0, Math.floor((r.h - clipboard!.h) / 2)));
    });
  };
  const erase = () => act(() => {
    if (lifted) bm = copyOf(lifted.under);
    else clear(bm, clip(area()));
    lifted = undefined;
    setSel();
  });
  const reshape = (fn: (b: Bitmap, r: Rect) => void) => act(() => {
    lifted = undefined;
    fn(bm, clip(area()));
  });

  // ---- all colours at once ----

  const [shifts, setShift] = createSignal<Shift>(NO_SHIFT);
  let adjusting: { from: Bitmap; where: Rect } | undefined;
  const adjust = (patch: Partial<Shift>) => {
    if (!adjusting) {
      adjusting = { from: copyOf(bm), where: sel() ? clip(sel()!) : whole() };
      remember(adjusting.from);
      lifted = undefined;
    }
    setShift({ ...shifts(), ...patch });
    bm = shift(adjusting.from, adjusting.where, shifts());
    changed();
  };
  const endAdjust = () => {
    adjusting = undefined;
    setShift(NO_SHIFT);
  };

  // ---- size ----

  const smallest = () => tex().original?.[0] ?? 16;
  const sizes = createMemo(() => (version(), [...new Set([...[1, 2, 4, 8].map((k) => k * smallest()).filter((w) => w <= 1024), bm.w])].sort((a, b) => a - b)));
  // People speak of "32x" when a block has 32 pixels, also for pictures of other sizes.
  const sizeName = (w: number) => `${Math.round((w / smallest()) * 16 * 10) / 10}x`;
  const resize = (w: number) => act(() => {
    lifted = undefined;
    setSel();
    bm = scale(bm, w);
    queueMicrotask(fit);
  });

  // ---- looking ----

  const fit = () => {
    const z = Math.min((stage.clientWidth - 40) / bm.w, (stage.clientHeight - 40) / tall());
    setZoom(z >= 1 ? Math.min(48, Math.floor(z)) : z);
  };
  onMount(() => {
    const ro = new ResizeObserver(() => fit());
    ro.observe(stage);
    onCleanup(() => ro.disconnect());
  });
  const zoomBy = (up: boolean, at?: { x: number; y: number }) => {
    const old = zoom();
    const next = Math.max(0.25, Math.min(64, up ? (old < 1 ? old * 2 : Math.ceil(old * 1.25)) : old <= 1 ? old / 2 : Math.floor(old / 1.25)));
    const r = canvas.getBoundingClientRect();
    const [x, y] = at ? [at.x - r.left, at.y - r.top] : [r.width / 2, r.height / 2];
    setZoom(next);
    // The pixel under the pointer stays there.
    const s = canvas.getBoundingClientRect();
    stage.scrollBy(s.left + (x * next) / old - (r.left + x), s.top + (y * next) / old - (r.top + y));
  };
  const wheel = (e: WheelEvent) => {
    e.preventDefault();
    if (e.deltaY) zoomBy(e.deltaY < 0, { x: e.clientX, y: e.clientY });
  };

  const showOriginal = async () => {
    try {
      setPeek(await fetchBitmap(assetUrl(fileUrl(props.id, "was", props.path, "v=1"))));
    } catch (e) {
      toastError(e);
    }
  };

  // ---- other sources ----

  const useFile = async (file?: string) => {
    file ??= await pickFile({ title: t("tools.tex.useFile"), extensions: ["png", "jpg", "jpeg", "webp"] });
    if (!file) return;
    try {
      await flush();
      await call("studio.replace", { id: props.id, path: props.path, file });
      await reload();
    } catch (e) {
      toastError(e);
    }
  };
  const over = useFileDrop((paths) => void useFile(paths[0]));
  const original = async () => {
    await flush();
    await reset(props.id, [props.path], reload);
  };
  const openOutside = async () => {
    try {
      await flush();
      await call("studio.openOutside", { id: props.id, path: props.path });
      setOutside(true);
    } catch (e) {
      toastError(e);
    }
  };
  let looking = false;
  const look = async () => {
    if (looking || document.visibilityState !== "visible" || timer) return;
    looking = true;
    try {
      if (await call("studio.takeBack", { id: props.id, path: props.path })) {
        await reload();
        toast({ tone: "ok", title: t("tools.tex.tookBack"), ms: 2500 });
      }
    } catch {
      // The other program may hold the file; the next look comes soon.
    } finally {
      looking = false;
    }
  };
  createEffect(() => {
    if (!outside()) return;
    const every = setInterval(look, 1500);
    addEventListener("focus", look);
    onCleanup(() => {
      clearInterval(every);
      removeEventListener("focus", look);
    });
  });
  const animate = async (a: Partial<StudioAnimation>) => {
    try {
      await flush();
      setTex(await call("studio.animate", { id: props.id, path: props.path, animation: { ...tex().animation!, ...a } }));
    } catch (e) {
      toastError(e);
    }
  };

  // ---- keys ----

  const keys = (e: KeyboardEvent) => {
    if ((e.target as Element).closest?.("input:not([type=range]), textarea, .dialog, .popover")) return;
    const k = e.key.toLowerCase();
    const arrows: Record<string, [number, number]> = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] };
    if (e.ctrlKey || e.metaKey) {
      const m: Record<string, () => unknown> = { z: () => step(e.shiftKey ? "redo" : "undo"), y: () => step("redo"), c: copySel, x: () => (copySel(), erase()), v: pasteIn, s: flush, a: () => (setTool("select"), setSel({ ...region() })) };
      if (!m[k]) return;
      m[k]!();
    } else if (k === " ") {
      if ((e.target as Element).closest?.("button")) return;
      space = true;
    } else if (arrows[k] && sel() && tool() === "select") nudge(...arrows[k]!);
    else if (k === "delete" || k === "backspace") erase();
    else if (k === "escape" && sel()) {
      lifted = undefined;
      setSel();
    } else if (k === "+" || k === "=") zoomBy(true);
    else if (k === "-") zoomBy(false);
    else if (k === "0") fit();
    else if (k === "g") setGrid(!grid());
    else if (k === "m") setMirror(!mirror());
    else if (/^[1-3]$/.test(k)) setSize(Number(k));
    else {
      const hit = TOOLS.find((x) => x.key.toLowerCase() === k);
      if (!hit) return;
      setTool(hit.id);
    }
    e.preventDefault();
  };
  const keyup = (e: KeyboardEvent) => e.key === " " && (space = false);
  addEventListener("keydown", keys);
  addEventListener("keyup", keyup);
  onCleanup(() => {
    removeEventListener("keydown", keys);
    removeEventListener("keyup", keyup);
  });

  // ---- what is shown ----

  const palette = createMemo<string[]>((old) => (version(), stroke ? old : mainColours(bm, region())), []);
  const box = (r: Rect): JSX.CSSProperties => ({ left: `${r.x * zoom()}px`, top: `${(r.y - region().y) * zoom()}px`, width: `${r.w * zoom()}px`, height: `${r.h * zoom()}px` });
  const marks = (): Rect[] => {
    const p = hover();
    if (!p || tool() === "select") return [];
    const n = ["brush", "eraser", "line"].includes(tool()) ? size() : 1;
    const o = -Math.floor((n - 1) / 2);
    const one = { x: p[0] + o, y: p[1] + o, w: n, h: n };
    return mirror() && n && ["brush", "eraser", "line"].includes(tool()) ? [one, { ...one, x: bm.w - one.x - n }] : [one];
  };
  const isIcon = props.path === "pack.png";
  const category = () => (props.path.includes("/block") ? "block" : props.path.includes("/item") ? "item" : props.path.includes("/entity") ? "entity" : "other");
  const leave = () => (canBack() ? back() : navigate(draftPath(props.id)));

  return (
    <>
      <header class="page-head tl-head">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={leave} />
        <div class="grow">
          <h1 class="truncate">{nameOf(props.path)}</h1>
          <p class="truncate tx-where">
            {draft()?.name}
            <Show when={!isIcon}> · {assetPlace({ path: props.path, category: category() } as Parameters<typeof assetPlace>[0])}</Show>
            <span class="tx-saved" data-state={state()}>
              <Show when={state() === "saving"} fallback={<Icon name={state() === "failed" ? "circle-alert" : "check"} size={14} />}>
                <Spinner size={13} />
              </Show>
              {t(`tools.tex.state_${state()}`)}
            </span>
          </p>
        </div>
        <div class="btn-group">
          <Button icon="undo-2" tip={`${t("common.undo")} (Ctrl Z)`} disabled={!can("undo")} onClick={() => step("undo")} />
          <Button icon="redo-2" tip={`${t("tools.tex.redo")} (Ctrl Y)`} disabled={!can("redo")} onClick={() => step("redo")} />
        </div>
        <Button icon="image-plus" onClick={() => useFile()}>
          {t("tools.tex.useFileShort")}
        </Button>
        <MenuButton
          icon="ellipsis-vertical"
          tip={t("common.more")}
          items={() => [
            { label: t("tools.tex.openOutside"), icon: "external-link", onSelect: openOutside },
            { separator: true },
            { label: t("tools.tex.flip"), icon: "arrow-left-right", onSelect: () => reshape((b, r) => flip(b, r)) },
            { label: t("tools.tex.flipDown"), icon: "arrow-up-down", onSelect: () => reshape((b, r) => flip(b, r, true)) },
            { label: t("tools.tex.turn"), icon: "rotate-cw", disabled: area().w !== area().h, onSelect: () => reshape(turn) },
            { separator: true },
            { label: t("tools.tex.backToOriginal"), icon: "rotate-ccw", disabled: !tex().changed || !tex().original, onSelect: original },
          ]}
        />
      </header>
      <Show when={outside()}>
        <div class="tx-outside">
          <Icon name="external-link" size={16} />
          <span class="grow">{t("tools.tex.outsideHint")}</span>
          <Button size="s" tone="ghost" icon="x" tip={t("common.close")} onClick={() => void setOutside(false)} />
        </div>
      </Show>

      <div class="tx-edit" data-part="texture-editor">
        <div class="card tx-toolbar" role="toolbar" aria-label={t("tools.tex.toolbar")} aria-orientation="vertical">
          <For each={TOOLS}>
            {(x) => (
              <button type="button" class="btn" data-tone="ghost" data-icon-only="" aria-pressed={tool() === x.id} aria-label={t(`tools.tex.tool_${x.id}`)} ref={(el) => tooltip(el, () => `${t(`tools.tex.tool_${x.id}`)} (${x.key})`, () => "right")} onClick={() => setTool(x.id)}>
                <Show when={x.icon} fallback={<svg class="icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M5 19 19 5" /></svg>}>
                  {(n) => <Icon name={n()} />}
                </Show>
              </button>
            )}
          </For>
          <div class="menu-sep" />
          <Button tone="ghost" icon="columns-2" pressed={mirror()} tip={`${t("tools.tex.mirror")} (M)`} onClick={() => void setMirror(!mirror())} />
          <Button tone="ghost" icon="grid-3x3" pressed={grid()} tip={`${t("tools.tex.grid")} (G)`} onClick={() => void setGrid(!grid())} />
          <div class="menu-sep" />
          <For each={[1, 2, 3]}>
            {(n) => (
              <button type="button" class="btn tx-size" data-tone="ghost" data-icon-only="" aria-pressed={size() === n} aria-label={t("tools.tex.brushSize", { n })} ref={(el) => tooltip(el, () => `${t("tools.tex.brushSize", { n })} (${n})`, () => "right")} onClick={() => void setSize(n)}>
                <i style={{ width: `${n * 5}px`, height: `${n * 5}px` }} />
              </button>
            )}
          </For>
        </div>

        <div class="card tx-easel" data-over={over() ? "" : undefined}>
          <div
            class="tx-stage"
            ref={stage}
            data-tool={tool()}
            onPointerDown={down}
            onPointerMove={move}
            onPointerUp={up}
            onPointerCancel={up}
            onPointerLeave={() => setHover()}
            onWheel={wheel}
            onContextMenu={(e) => e.preventDefault()}
          >
            <div class="tx-paper" style={{ width: `${(version(), bm.w * zoom())}px`, height: `${(version(), tall() * zoom())}px` }}>
              <canvas ref={canvas} aria-label={nameOf(props.path)} />
              <Show when={grid() && zoom() >= 6}>
                <div class="tx-grid" style={{ "background-size": `${zoom()}px ${zoom()}px` }} />
              </Show>
              <For each={marks()}>{(r) => <i class="tx-mark" style={box(r)} />}</For>
              <Show when={sel()}>{(r) => <i class="tx-sel" style={box(r())} />}</Show>
            </div>
          </div>
          <footer>
            <Show when={frames() > 1}>
              <Button size="s" tone="ghost" icon="chevron-left" tip={t("tools.tex.frameBefore")} onClick={() => setFrame((frame() - 1 + frames()) % frames())} />
              <span class="num">{t("tools.tex.frameOf", { n: Math.min(frame(), frames() - 1) + 1, total: frames() })}</span>
              <Button size="s" tone="ghost" icon="chevron-right" tip={t("tools.tex.frameAfter")} onClick={() => setFrame((frame() + 1) % frames())} />
            </Show>
            <span class="muted num grow">
              {hover() ? `${hover()![0] + 1}, ${hover()![1] - region().y + 1}` : `${(version(), bm.w)} × ${tall()}`}
            </span>
            <Show when={tex().original && tex().changed}>
              <Button size="s" tone="ghost" icon="eye" pressed={!!peek()} onPointerDown={showOriginal} onPointerUp={() => setPeek()} onPointerLeave={() => setPeek()} onKeyDown={(e: KeyboardEvent) => e.key === "Enter" && void (peek() ? setPeek() : showOriginal())}>
                {t("tools.tex.seeOriginal")}
              </Button>
            </Show>
            <Button size="s" tone="ghost" icon="zoom-out" tip={t("tools.merge.zoomOut")} onClick={() => zoomBy(false)} />
            <Button size="s" tone="ghost" icon="maximize" tip={`${t("tools.tex.fit")} (0)`} onClick={fit} />
            <Button size="s" tone="ghost" icon="zoom-in" tip={t("tools.merge.zoomIn")} onClick={() => zoomBy(true)} />
          </footer>
        </div>

        <aside class="tx-side">
          <section class="card" data-pad>
            <Colours value={colour()} onChange={setColour} picture={palette()} recent={recent()} />
          </section>
          <Preview id={props.id} tex={tex()} version={version()} picture={() => cut(bm, region())} strip={() => bm} tall={tall()} tiles={category() === "block" && bm.w === tall()} />
          <Show when={tex().animation}>
            {(a) => (
              <section class="card col" data-pad>
                <b>{t("tools.tex.speed")}</b>
                <Slider label={t("tools.tex.speed")} min={1} max={40} value={41 - Math.min(40, a().frametime)} onCommit={(v) => void animate({ frametime: 41 - v })} />
                <span class="hint num">{t("tools.tex.speedHint", { n: num(a().frametime / 20, 2) })}</span>
                <div class="row">
                  <span class="grow">{t("tools.tex.blend")}</span>
                  <Switch checked={!!a().interpolate} label={t("tools.tex.blend")} onChange={(interpolate) => animate({ interpolate })} />
                </div>
              </section>
            )}
          </Show>
          <section class="card col" data-pad>
            <b>{t(sel() ? "tools.tex.adjustPart" : "tools.tex.adjust")}</b>
            <label class="tx-adjust">
              <span>{t("tools.tex.adjustHue")}</span>
              <Slider label={t("tools.tex.adjustHue")} min={-180} max={180} value={shifts().hue} onInput={(hue) => adjust({ hue })} />
            </label>
            <label class="tx-adjust">
              <span>{t("tools.tex.adjustStrength")}</span>
              <Slider label={t("tools.tex.adjustStrength")} min={-100} max={100} value={shifts().strength} onInput={(strength) => adjust({ strength })} />
            </label>
            <label class="tx-adjust">
              <span>{t("tools.tex.adjustLight")}</span>
              <Slider label={t("tools.tex.adjustLight")} min={-100} max={100} value={shifts().light} onInput={(light) => adjust({ light })} />
            </label>
          </section>
          <Show when={!isIcon}>
            <section class="card col" data-pad>
              <b>{t("tools.tex.detail")}</b>
              <Segmented label={t("tools.tex.detail")} value={String((version(), bm.w))} onChange={(v) => resize(Number(v))} options={sizes().map((w) => ({ value: String(w), label: sizeName(w) }))} />
              <span class="hint">{t("tools.tex.detailHint")}</span>
            </section>
          </Show>
        </aside>
      </div>
    </>
  );
}

/** The texture where it will be seen: many blocks side by side, and the things made from it. */
function Preview(props: { id: string; tex: StudioTexture; version: number; picture: () => Bitmap; strip: () => Bitmap; tall: number; tiles: boolean }) {
  const [use, setUse] = createSignal(0);
  const [broken, setBroken] = createSignal<ReadonlySet<string>>(new Set());
  const uses = () => props.tex.uses.filter((u) => !broken().has(`${u.kind}/${u.id}`));
  const url = (u: StudioTexture["uses"][number], s: number) => assetUrl(`/studio/${encodeURIComponent(props.id)}/${u.kind}/${u.id}?s=${s}&v=${props.tex.stamp}`);
  let tiles: HTMLCanvasElement | undefined;
  let moving: HTMLCanvasElement | undefined;
  createEffect(
    on([() => props.version, () => props.tiles], () => {
      if (!tiles) return;
      const p = props.picture();
      const one = Object.assign(document.createElement("canvas"), { width: p.w, height: p.h });
      one.getContext("2d")!.putImageData(imageData(p), 0, 0);
      Object.assign(tiles, { width: p.w * 3, height: p.h * 3 });
      const c = tiles.getContext("2d")!;
      for (let i = 0; i < 9; i++) c.drawImage(one, (i % 3) * p.w, Math.floor(i / 3) * p.h);
    }),
  );
  createEffect(() => {
    const a = props.tex.animation;
    if (!a || !moving) return;
    const time = Math.max(40, a.frametime * 50);
    let n = 0;
    const show = () => {
      const strip = props.strip();
      const count = Math.max(1, Math.floor(strip.h / props.tall));
      const order = props.tex.frames.length ? props.tex.frames : undefined;
      const at = order ? order[n % order.length]! % count : n % count;
      Object.assign(moving!, { width: strip.w, height: props.tall });
      moving!.getContext("2d")!.putImageData(imageData(cut(strip, { x: 0, y: at * props.tall, w: strip.w, h: props.tall })), 0, 0);
      n++;
    };
    show();
    const id = setInterval(() => document.visibilityState === "visible" && show(), time);
    onCleanup(() => clearInterval(id));
  });
  return (
    <Show when={uses().length || props.tiles || props.tex.animation}>
      <section class="card col" data-pad>
        <b>{t("tools.tex.inGame")}</b>
        <div class="tx-views">
          <Show when={uses()[Math.min(use(), uses().length - 1)]}>
            {(u) => <img class="tx-use" src={url(u(), 192)} alt="" onError={() => setBroken((s) => new Set([...s, `${u().kind}/${u().id}`]))} />}
          </Show>
          <Show when={props.tiles}>
            <canvas class="tx-tiles pixelated" ref={tiles} aria-label={t("tools.tex.sideBySide")} />
          </Show>
          <Show when={props.tex.animation}>
            <canvas class="tx-moving pixelated" ref={moving} aria-label={t("tools.tex.moving")} />
          </Show>
        </div>
        <Show when={uses().length > 1}>
          <div class="tx-uses">
            <For each={uses().slice(0, 7)}>
              {(u, i) => (
                <button type="button" aria-pressed={use() === i()} aria-label={nameOf(`assets/minecraft/x/${u.id.split("/").pop()}.png`)} ref={(el) => tooltip(el, () => nameOf(`assets/minecraft/x/${u.id.split("/").pop()}.png`))} onClick={() => void setUse(i())}>
                  <img src={url(u, 64)} alt="" loading="lazy" onError={() => setBroken((s) => new Set([...s, `${u.kind}/${u.id}`]))} />
                </button>
              )}
            </For>
          </div>
        </Show>
      </section>
    </Show>
  );
}
