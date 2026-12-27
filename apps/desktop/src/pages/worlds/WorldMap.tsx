// The chunks of a world from above. One small bitmap per region file (32 by 32 chunks), so drawing
// tens of thousands of chunks is a few dozen `drawImage` calls.
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { call } from "../../api/client";
import type { DimensionStats, WorldBackup } from "../../api/types";
import { ago, bytes, dateTime, duration, num, t, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { activeTasks, runTask, waitTask } from "../../lib/state";
import { hexToRgb, mix } from "../../theme/color";
import { Badge, Button, Checkbox, confirm, Empty, ErrorNote, Progress, Segmented, Select, Skeleton, Slider, toast } from "../../ui/kit";
import { restore } from "./actions";
import { dimensionName, worldPath } from "./shared";
import type { TabProps } from "./World";

type Mode = "time" | "saved" | "size";
/** What `worlds.pruneChunks` leaves behind; the generated types have no name for it yet. */
interface PruneResult {
  removed: number;
  kept: number;
  unreadable: number;
  bytes: number;
  dimensions: { id: string; removed: number; kept: number; bytes: number }[];
  backup?: string | null;
}
interface Tile {
  x: number;
  z: number;
  state: "new" | "loading" | "base" | "full" | "bad";
  chunks: number;
  there: Uint8Array;
  /** Ticks players spent nearby; -1 while unknown. */
  time: Float64Array;
  saved: Float64Array;
  size: Float64Array;
  picked: Uint8Array;
  art?: HTMLCanvasElement;
  mask?: HTMLCanvasElement;
  dirty: boolean;
}
const KEEP = 12;
const LIMITS = [0, 10, 30, 60, 300, 900];
const TICKS = 20;

export default function WorldMap(props: TabProps) {
  const at = () => ({ instance: props.world.instance, world: props.world.folder });
  const summary = useQuery("worlds.chunks", at, { on: (e) => e.type === "worldsChanged" && e.instance === props.world.instance });
  const dims = () => (summary()?.dimensions ?? []).filter((d) => d.chunks);
  const [chosen, setDim] = createSignal<string>();
  const dim = () => (dims().some((d) => d.id === chosen()) ? chosen()! : dims()[0]?.id);
  const [mode, setMode] = createSignal<Mode>("time");
  const [tool, setTool] = createSignal<"move" | "select">("move");
  const [hover, setHover] = createSignal<{ x: number; z: number }>();
  const [focus, setFocus] = createSignal<{ x: number; z: number }>();
  const [picked, setPicked] = createSignal({ chunks: 0, bytes: 0 });
  const [progress, setProgress] = createSignal({ done: 0, total: 0 });
  const [range, setRange] = createSignal({ time: 1, savedFrom: 0, savedTo: 1, size: 1 });
  const [failed, setFailed] = createSignal<unknown>();
  const [limit, setLimit] = createSignal<number>();
  const [version, bump] = createSignal(0);

  let canvas!: HTMLCanvasElement;
  let box!: HTMLDivElement;
  let tiles = new Map<string, Tile>();
  const view = { x: 0, z: 0, scale: 3 };
  let size = { w: 0, h: 0, dpr: 1 };
  let frame = 0;
  let run = 0;
  let alive = true;
  const key = (x: number, z: number) => `${x},${z}`;
  const tileAt = (cx: number, cz: number) => tiles.get(key(cx >> 5, cz >> 5));
  const slot = (cx: number, cz: number) => (cx & 31) + (cz & 31) * 32;

  // ---- colours, from the theme ----
  let theme = { ramp: new Uint8ClampedArray(64 * 3), none: [0, 0, 0], wait: "", grid: "", line: "", ink: "", accent: "", danger: "", halo: "" };
  const readTheme = () => {
    const css = getComputedStyle(document.documentElement);
    const ctx = document.createElement("canvas").getContext("2d")!;
    const get = (name: string) => {
      ctx.fillStyle = css.getPropertyValue(name).trim() || "gray";
      return /^#/.test(ctx.fillStyle) ? ctx.fillStyle : "#808080";
    };
    const dark = document.documentElement.dataset.mode !== "light";
    const [accent, card, ink, line] = [get("--p-accent"), get("--p-card"), get("--p-ink"), get("--p-line-strong")];
    // One hue: close to the surface for little, far from it for much.
    const low = mix(card, accent, dark ? 0.24 : 0.28);
    const high = mix(accent, ink, dark ? 0.45 : 0.62);
    const ramp = new Uint8ClampedArray(64 * 3);
    for (let i = 0; i < 64; i++) {
      const v = i / 63;
      const rgb = hexToRgb(v < 0.6 ? mix(low, accent, v / 0.6) : mix(accent, high, (v - 0.6) / 0.4));
      for (let k = 0; k < 3; k++) ramp[i * 3 + k] = rgb[k]!;
    }
    theme = { ramp, none: hexToRgb(line), wait: get("--p-raise"), grid: get("--p-line"), line, ink, accent, danger: get("--p-danger"), halo: card };
  };

  // ---- drawing ----
  const share = (tile: Tile, i: number): number | undefined => {
    const r = range();
    if (mode() === "time") return tile.time[i]! < 0 ? undefined : tile.time[i] === 0 ? -1 : Math.log1p(tile.time[i]!) / Math.log1p(r.time);
    if (mode() === "size") return Math.min(1, tile.size[i]! / r.size);
    return r.savedTo === r.savedFrom ? 1 : (tile.saved[i]! - r.savedFrom) / (r.savedTo - r.savedFrom);
  };
  const paint = (tile: Tile) => {
    tile.dirty = false;
    tile.art ??= Object.assign(document.createElement("canvas"), { width: 32, height: 32 });
    const ctx = tile.art.getContext("2d")!;
    const img = ctx.createImageData(32, 32);
    const wait = hexToRgb(theme.wait);
    for (let i = 0; i < 1024; i++) {
      if (!tile.there[i]) continue;
      const v = share(tile, i);
      const o = i * 4;
      const c = v === undefined ? wait : v < 0 ? theme.none : undefined;
      const s = c ? 0 : Math.max(0, Math.min(63, Math.round(v! * 63))) * 3;
      for (let k = 0; k < 3; k++) img.data[o + k] = c ? c[k]! : theme.ramp[s + k]!;
      img.data[o + 3] = 255;
    }
    ctx.putImageData(img, 0, 0);
    overlay(tile);
  };
  /** Selected chunks, or chunks that the clean-up would take. */
  const overlay = (tile: Tile) => {
    const max = limit() === undefined ? -1 : limit()! * TICKS;
    let any = false;
    const img = new ImageData(32, 32);
    const color = hexToRgb(max >= 0 ? theme.danger : theme.ink);
    for (let i = 0; i < 1024; i++) {
      const hit = max >= 0 ? tile.there[i] && tile.time[i]! >= 0 && tile.time[i]! <= max && !nearMark(tile.x * 32 + (i & 31), tile.z * 32 + (i >> 5)) : tile.picked[i];
      if (!hit) continue;
      any = true;
      for (let k = 0; k < 3; k++) img.data[i * 4 + k] = color[k]!;
      img.data[i * 4 + 3] = max >= 0 ? 165 : 150;
    }
    if (!any) return void (tile.mask = undefined);
    tile.mask ??= Object.assign(document.createElement("canvas"), { width: 32, height: 32 });
    tile.mask.getContext("2d")!.putImageData(img, 0, 0);
  };
  const marks = createMemo(() => {
    const d = props.details;
    const here = dim();
    const list: { x: number; z: number; name: string; kind: "spawn" | "player" }[] = [];
    if (d.spawn?.dimension === here) list.push({ x: d.spawn!.x / 16, z: d.spawn!.z / 16, name: t("worlds.spawn"), kind: "spawn" });
    for (const p of d.players) if (p.position && (p.dimension ?? "minecraft:overworld") === here) list.push({ x: p.position[0]! / 16, z: p.position[2]! / 16, name: p.name ?? t(p.owner ? "worlds.you" : "worlds.somePlayer"), kind: "player" });
    return list;
  });
  const nearMark = (x: number, z: number) => marks().some((m) => Math.max(Math.abs(Math.floor(m.x) - x), Math.abs(Math.floor(m.z) - z)) <= KEEP);
  let drag: { from: [number, number]; to: [number, number]; how: "set" | "add" | "drop" } | undefined;

  const draw = () => {
    frame = 0;
    const ctx = canvas.getContext("2d")!;
    const { w, h, dpr } = size;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.imageSmoothingEnabled = view.scale < 1;
    const sx = (cx: number) => (cx - view.x) * view.scale + w / 2;
    const sz = (cz: number) => (cz - view.z) * view.scale + h / 2;
    const step = view.scale * 32;
    // Round both edges, so that neighbours meet without seams.
    const at = (v: number) => Math.round(v * dpr) / dpr;
    let budget = 60;
    for (const tile of tiles.values()) {
      const x0 = at(sx(tile.x * 32));
      const z0 = at(sz(tile.z * 32));
      if (x0 > w || z0 > h || x0 + step < 0 || z0 + step < 0) continue;
      const [tw, th] = [at(sx(tile.x * 32 + 32)) - x0, at(sz(tile.z * 32 + 32)) - z0];
      if (tile.state === "new" || tile.state === "loading") {
        ctx.fillStyle = theme.wait;
        ctx.globalAlpha = 0.5;
        ctx.fillRect(x0, z0, tw, th);
        ctx.globalAlpha = 1;
        continue;
      }
      if (tile.dirty) {
        // Repaint in slices; a huge world must not block a frame.
        if (budget-- > 0) paint(tile);
        else request();
      }
      if (tile.art) ctx.drawImage(tile.art, x0, z0, tw, th);
      if (tile.mask) ctx.drawImage(tile.mask, x0, z0, tw, th);
    }
    const lines = (every: number, color: string, alpha: number) => {
      ctx.strokeStyle = color;
      ctx.globalAlpha = alpha;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (let c = Math.ceil((view.x - w / 2 / view.scale) / every) * every; sx(c) < w; c += every) ctx.moveTo(at(sx(c)) + 0.5, 0), ctx.lineTo(at(sx(c)) + 0.5, h);
      for (let c = Math.ceil((view.z - h / 2 / view.scale) / every) * every; sz(c) < h; c += every) ctx.moveTo(0, at(sz(c)) + 0.5), ctx.lineTo(w, at(sz(c)) + 0.5);
      ctx.stroke();
      ctx.globalAlpha = 1;
    };
    if (view.scale >= 14) lines(1, theme.halo, 0.35);
    if (step >= 60) lines(32, theme.line, 0.4);
    const frameOf = (a: [number, number], b: [number, number], color: string, fill: boolean) => {
      const [x0, x1] = [Math.min(a[0], b[0]), Math.max(a[0], b[0]) + 1];
      const [z0, z1] = [Math.min(a[1], b[1]), Math.max(a[1], b[1]) + 1];
      const r = [at(sx(x0)), at(sz(z0)), at(sx(x1)) - at(sx(x0)), at(sz(z1)) - at(sz(z0))] as const;
      if (fill) {
        ctx.fillStyle = color;
        ctx.globalAlpha = 0.18;
        ctx.fillRect(...r);
        ctx.globalAlpha = 1;
      }
      ctx.lineWidth = 2;
      ctx.strokeStyle = color;
      ctx.strokeRect(...r);
    };
    if (focus()) frameOf([focus()!.x, focus()!.z], [focus()!.x, focus()!.z], theme.ink, false);
    if (drag) frameOf(drag.from, drag.to, theme.ink, true);
    ctx.font = `600 12px ${getComputedStyle(canvas).fontFamily}`;
    ctx.textBaseline = "middle";
    const labels: [number, number][] = [];
    for (const m of marks()) {
      const [x, z] = [sx(m.x), sz(m.z)];
      if (x < -80 || z < -20 || x > w + 20 || z > h + 20) continue;
      ctx.beginPath();
      if (m.kind === "spawn") ctx.rect(x - 5, z - 5, 10, 10);
      else ctx.arc(x, z, 5.5, 0, 7);
      ctx.fillStyle = theme.ink;
      ctx.fill();
      ctx.lineWidth = 3;
      ctx.strokeStyle = theme.halo;
      ctx.stroke();
      ctx.lineWidth = 4;
      ctx.lineJoin = "round";
      // Players often stand together; stack their names.
      let lz = z;
      while (labels.some(([a, b]) => Math.abs(a - x) < 90 && Math.abs(b - lz) < 15)) lz += 15;
      labels.push([x, lz]);
      ctx.strokeText(m.name, x + 11, lz);
      ctx.fillText(m.name, x + 11, lz);
    }
  };
  const request = () => {
    if (alive && canvas) frame ||= requestAnimationFrame(draw);
  };
  const redo = () => {
    for (const tile of tiles.values()) tile.dirty = true;
    request();
  };

  // ---- loading: the regions closest to the middle of the view first ----
  const nearest = (want: Tile["state"]) => {
    let best: Tile | undefined;
    let least = Infinity;
    for (const tile of tiles.values()) {
      if (tile.state !== want) continue;
      const d = Math.hypot(tile.x * 32 + 16 - view.x, tile.z * 32 + 16 - view.z);
      if (d < least) [best, least] = [tile, d];
    }
    return best;
  };
  const measureRange = () => {
    const r = { time: 1200, savedFrom: Infinity, savedTo: 0, size: 4096 };
    for (const tile of tiles.values())
      for (let i = 0; i < 1024; i++)
        if (tile.there[i]) {
          r.time = Math.max(r.time, tile.time[i]!);
          r.savedFrom = Math.min(r.savedFrom, tile.saved[i]!);
          r.savedTo = Math.max(r.savedTo, tile.saved[i]!);
          r.size = Math.max(r.size, tile.size[i]!);
        }
    if (r.savedFrom > r.savedTo) r.savedFrom = r.savedTo;
    const old = range();
    if (old.time !== r.time || old.savedFrom !== r.savedFrom || old.savedTo !== r.savedTo || old.size !== r.size) {
      setRange(r);
      redo();
    }
  };
  let rangeTimer = 0;
  const later = () => {
    rangeTimer ||= window.setTimeout(() => {
      rangeTimer = 0;
      if (alive) measureRange();
    }, 250);
  };
  const worker = async (mine: number, dimension: string) => {
    // First what the file headers say, which is instant. Then the time spent, which means unpacking every chunk.
    for (const [from, inhabited] of [["new", false], ["base", true]] as const) {
      for (let tile = nearest(from); tile; tile = nearest(from)) {
        tile.state = "loading";
        try {
          const { chunks } = await call("worlds.chunks", { ...at(), dimension, region: [tile.x, tile.z], inhabited });
          if (mine !== run) return;
          for (const c of chunks) {
            const i = slot(c.x, c.z);
            tile.there[i] = 1;
            tile.saved[i] = c.savedAt;
            tile.size[i] = c.bytes;
            tile.time[i] = inhabited ? (c.inhabited ?? 0) : -1;
          }
          tile.state = inhabited ? "full" : "base";
        } catch {
          if (mine !== run) return;
          tile.state = tile.there.some(Boolean) ? "full" : "bad";
        }
        tile.dirty = true;
        if (inhabited || tile.state === "bad") setProgress((p) => ({ ...p, done: p.done + 1 }));
        later();
        request();
      }
      // The other worker may still be busy with the last headers; what it leaves is picked up by it.
    }
  };
  const load = async (dimension: string, keepView = false) => {
    const mine = ++run;
    setFailed();
    try {
      const { dimensions } = await call("worlds.chunks", { ...at(), dimension });
      if (mine !== run) return;
      tiles = new Map();
      for (const r of (dimensions[0] as DimensionStats).regions)
        if (r.chunks || r.damaged)
          tiles.set(key(r.x, r.z), {
            x: r.x,
            z: r.z,
            state: r.damaged ? "bad" : "new",
            chunks: r.chunks,
            there: new Uint8Array(1024),
            time: new Float64Array(1024).fill(-1),
            saved: new Float64Array(1024),
            size: new Float64Array(1024),
            picked: new Uint8Array(1024),
            dirty: true,
          });
      setProgress({ done: 0, total: [...tiles.values()].filter((x) => x.state === "new").length });
      setPicked({ chunks: 0, bytes: 0 });
      setFocus();
      if (!keepView) fit();
      request();
      void worker(mine, dimension);
      void worker(mine, dimension);
    } catch (e) {
      if (mine === run) setFailed(e);
    }
  };
  createEffect(on(dim, (d) => d && size.w && void load(d)));
  createEffect(on([mode, limit, marks], redo, { defer: true }));

  // ---- view ----
  const fit = () => {
    if (!tiles.size || !size.w) return;
    // A few chunks from a far teleport should not shrink the place where everything happens.
    const all = [...tiles.values()].sort((a, b) => b.chunks - a.chunks);
    const total = all.reduce((n, v) => n + v.chunks, 0);
    let seen = 0;
    const xs = all.filter((v) => (seen += v.chunks) - v.chunks < total * 0.985);
    const [x0, x1] = [Math.min(...xs.map((v) => v.x)) * 32, Math.max(...xs.map((v) => v.x)) * 32 + 32];
    const [z0, z1] = [Math.min(...xs.map((v) => v.z)) * 32, Math.max(...xs.map((v) => v.z)) * 32 + 32];
    view.scale = Math.max(0.25, Math.min(12, (size.w - 40) / (x1 - x0), (size.h - 40) / (z1 - z0)));
    view.x = (x0 + x1) / 2;
    view.z = (z0 + z1) / 2;
    request();
  };
  const zoom = (by: number, px = size.w / 2, py = size.h / 2) => {
    const s = Math.max(0.2, Math.min(40, view.scale * by));
    // Keep the point under the cursor in place.
    view.x += (px - size.w / 2) * (1 / view.scale - 1 / s);
    view.z += (py - size.h / 2) * (1 / view.scale - 1 / s);
    view.scale = s;
    request();
  };
  const chunkAt = (e: { offsetX: number; offsetY: number }): [number, number] => [Math.floor((e.offsetX - size.w / 2) / view.scale + view.x), Math.floor((e.offsetY - size.h / 2) / view.scale + view.z)];
  const count = () => {
    let [chunks, total] = [0, 0];
    for (const tile of tiles.values()) for (let i = 0; i < 1024; i++) if (tile.picked[i]) (chunks++, (total += tile.size[i]!));
    setPicked({ chunks, bytes: total });
  };
  const clear = () => {
    for (const tile of tiles.values()) if (tile.picked.some(Boolean)) (tile.picked.fill(0), (tile.dirty = true));
    setPicked({ chunks: 0, bytes: 0 });
    request();
  };
  const applyDrag = () => {
    const d = drag!;
    if (d.how === "set") for (const tile of tiles.values()) if (tile.picked.some(Boolean)) (tile.picked.fill(0), (tile.dirty = true));
    const [x0, x1] = [Math.min(d.from[0], d.to[0]), Math.max(d.from[0], d.to[0])];
    const [z0, z1] = [Math.min(d.from[1], d.to[1]), Math.max(d.from[1], d.to[1])];
    // Walk over regions, not over the rectangle, which may be mostly empty.
    for (const tile of tiles.values()) {
      const [tx0, tz0] = [tile.x * 32, tile.z * 32];
      if (tx0 > x1 || tz0 > z1 || tx0 + 31 < x0 || tz0 + 31 < z0) continue;
      for (let i = 0; i < 1024; i++) {
        const [x, z] = [tx0 + (i & 31), tz0 + (i >> 5)];
        if (tile.there[i] && x >= x0 && x <= x1 && z >= z0 && z <= z1) tile.picked[i] = d.how === "drop" ? 0 : 1;
      }
      tile.dirty = true;
    }
    drag = undefined;
    setLimit();
    count();
    request();
  };

  onMount(() => {
    readTheme();
    const ro = new ResizeObserver(() => {
      const first = !size.w;
      size = { w: box.clientWidth, h: box.clientHeight, dpr: devicePixelRatio || 1 };
      canvas.width = Math.round(size.w * size.dpr);
      canvas.height = Math.round(size.h * size.dpr);
      if (first && dim()) void load(dim()!);
      request();
    });
    ro.observe(box);
    const mo = new MutationObserver(() => (readTheme(), bump((v) => v + 1), redo()));
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-mode", "data-style", "style"] });
    let last: { x: number; y: number; moved: boolean } | undefined;
    const down = (e: PointerEvent) => {
      if (e.button > 2) return;
      canvas.setPointerCapture(e.pointerId);
      canvas.focus({ preventScroll: true });
      if (e.button === 0 && (tool() === "select" || e.shiftKey)) {
        const c = chunkAt(e);
        drag = { from: c, to: c, how: e.altKey ? "drop" : e.ctrlKey || e.metaKey ? "add" : "set" };
      } else last = { x: e.clientX, y: e.clientY, moved: false };
      request();
    };
    const move = (e: PointerEvent) => {
      const [x, z] = chunkAt(e);
      if (hover()?.x !== x || hover()?.z !== z) setHover({ x, z });
      if (drag) drag.to = [x, z];
      else if (last) {
        const [dx, dy] = [e.clientX - last.x, e.clientY - last.y];
        if (!last.moved && Math.hypot(dx, dy) < 4) return;
        view.x -= dx / view.scale;
        view.z -= dy / view.scale;
        last = { x: e.clientX, y: e.clientY, moved: true };
      } else return;
      request();
    };
    const up = (e: PointerEvent) => {
      if (drag) applyDrag();
      else if (last && !last.moved) {
        const [x, z] = chunkAt(e);
        setFocus(tileAt(x, z)?.there[slot(x, z)] ? { x, z } : undefined);
        request();
      }
      last = undefined;
    };
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      zoom(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0016)), e.offsetX, e.offsetY);
    };
    canvas.addEventListener("pointerdown", down);
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("pointercancel", () => ((drag = last = undefined), request()));
    canvas.addEventListener("pointerleave", () => setHover());
    canvas.addEventListener("wheel", wheel, { passive: false });
    canvas.addEventListener("contextmenu", (e) => e.preventDefault());
    onCleanup(() => {
      alive = false;
      run++;
      ro.disconnect();
      mo.disconnect();
      cancelAnimationFrame(frame);
      clearTimeout(rangeTimer);
    });
  });
  const keys = (e: KeyboardEvent) => {
    const pan = 80 / view.scale;
    const act: Record<string, () => void> = {
      ArrowLeft: () => (view.x -= pan),
      ArrowRight: () => (view.x += pan),
      ArrowUp: () => (view.z -= pan),
      ArrowDown: () => (view.z += pan),
      "+": () => zoom(1.4),
      "=": () => zoom(1.4),
      "-": () => zoom(1 / 1.4),
      "0": fit,
      Escape: clear,
      Delete: () => void (picked().chunks && removePicked()),
    };
    if (!act[e.key]) return;
    e.preventDefault();
    act[e.key]!();
    request();
  };

  // ---- actions ----
  const info = (c: { x: number; z: number } | undefined) => {
    version();
    progress();
    const tile = c && tileAt(c.x, c.z);
    const i = c ? slot(c.x, c.z) : 0;
    return tile?.there[i] ? { ...c!, time: tile.time[i]!, saved: tile.saved[i]!, size: tile.size[i]! } : undefined;
  };
  const busy = () => activeTasks().find((x) => x.subject === props.world.instance && ["worlds.prune", "worlds.deleteChunks", "worlds.backup"].includes(x.kind));
  const removePicked = async () => {
    const [safe, setSafe] = createSignal(true);
    const n = picked();
    const yes = await confirm({
      title: t("worlds.chunksDelete", { count: n.chunks }),
      confirm: t("common.delete"),
      tone: "danger",
      icon: "trash-2",
      body: (
        <div class="col">
          <p>{t("worlds.chunksDeleteBody", { size: bytes(n.bytes) })}</p>
          <div class="row" onClick={() => setSafe(!safe())}>
            <Checkbox checked={safe()} onChange={setSafe} label={t("worlds.backupFirst")} />
            {t("worlds.backupFirst")}
          </div>
        </div>
      ),
    });
    if (!yes) return;
    const dimension = dim()!;
    const chunks: [number, number][] = [];
    for (const tile of tiles.values()) for (let i = 0; i < 1024; i++) if (tile.picked[i]) chunks.push([tile.x * 32 + (i & 31), tile.z * 32 + (i >> 5)]);
    const saved = safe() ? ((await waitTask(await call("worlds.backup", { ...at(), reason: "before_prune" }))).result as WorldBackup) : undefined;
    const freed = (await runTask("worlds.deleteChunks", { ...at(), dimension, chunks })) as { bytes: number };
    done(chunks.length, freed.bytes, saved);
  };
  const done = (count: number, freed: number, saved?: WorldBackup) => {
    toast({
      tone: "ok",
      title: t("worlds.chunksDeleted", { count }),
      body: t("worlds.freed", { size: bytes(freed) }),
      action: saved && { label: t("common.undo"), run: async () => (await restore(saved), dim() && load(dim()!, true)) },
      ms: 15000,
    });
    void load(dim()!, true);
  };

  const [everywhere, setEverywhere] = createSignal(false);
  const [plan, setPlan] = createSignal<PruneResult>();
  createEffect(on([limit, everywhere, dim], () => setPlan(), { defer: true }));
  const prune = (dryRun: boolean) => runTask("worlds.pruneChunks", { ...at(), dimensions: everywhere() ? [] : [dim()!], maxInhabitedSecs: limit()!, keepRadius: KEEP, dryRun, backup: true }) as Promise<PruneResult>;
  const doPrune = async () => {
    const p = plan()!;
    const yes = await confirm({ title: t("worlds.chunksDelete", { count: p.removed }), body: t("worlds.pruneConfirm", { size: bytes(p.bytes) }), confirm: t("worlds.pruneGo"), tone: "danger", icon: "scissors" });
    if (!yes) return;
    const r = await prune(false);
    const saved = r.backup ? (await call("worlds.backups", at())).find((b) => b.id === r.backup) : undefined;
    setLimit();
    done(r.removed, r.bytes, saved);
  };
  const limitName = (s: number) => (s ? t("worlds.pruneUpTo", { time: duration(s) }) : t("worlds.pruneNever"));
  const ramp = () => {
    version();
    const at = (i: number) => `rgb(${[0, 1, 2].map((k) => theme.ramp[i * 3 + k]).join(" ")})`;
    return `linear-gradient(to right, ${[0, 9, 18, 27, 36, 45, 54, 63].map(at).join(", ")})`;
  };

  return (
    <Show when={!summary.error()} fallback={<ErrorNote error={summary.error()} retry={summary.refetch} />}>
      <Show when={!summary() || dims().length} fallback={<Empty icon="map" title={t("worlds.noChunks")}>{t("worlds.noChunksBody")}</Empty>}>
        <div class="wm">
          <div class="wm-box" ref={box} data-tool={tool()} data-part="world-map">
            <canvas ref={canvas} tabindex="0" aria-label={t("worlds.mapLabel")} onKeyDown={keys} />
            <div class="wm-tools">
              <Button size="s" icon="move" tip={t("worlds.toolMove")} pressed={tool() === "move"} onClick={() => void setTool("move")} />
              <Button size="s" icon="mouse-pointer-click" tip={t("worlds.toolSelect")} pressed={tool() === "select"} onClick={() => void setTool("select")} />
              <span class="wm-gap" />
              <Button size="s" icon="zoom-in" tip={t("worlds.zoomIn")} onClick={() => zoom(1.5)} />
              <Button size="s" icon="zoom-out" tip={t("worlds.zoomOut")} onClick={() => zoom(1 / 1.5)} />
              <Button size="s" icon="maximize" tip={t("worlds.zoomFit")} onClick={fit} />
            </div>
            <Show when={progress().done < progress().total}>
              <div class="wm-loading">
                <Progress value={progress().done / progress().total} label={t("worlds.mapLoading")} />
              </div>
            </Show>
            <div class="wm-hover num" aria-hidden="true">
              <Show when={hover()} fallback={t("worlds.mapHint")}>
                {(c) => (
                  <>
                    {t("worlds.blockAt", { x: c().x * 16, z: c().z * 16 })}
                    <Show when={info(c())} fallback={<span class="muted"> · {t("worlds.notGenerated")}</span>}>
                      {(i) => <span class="soft"> · {timeText(i().time)}</span>}
                    </Show>
                  </>
                )}
              </Show>
            </div>
            <Show when={failed()}>
              <div class="wm-error">
                <ErrorNote error={failed()} retry={() => load(dim()!)} />
              </div>
            </Show>
          </div>

          <aside class="wm-side">
            <Show when={summary()} fallback={<Skeleton h="220px" r="var(--p-radius-l)" />}>
              <div class="card col" data-pad>
                <Select
                  icon="globe"
                  label={t("worlds.dimension")}
                  value={dim()}
                  onChange={setDim}
                  options={dims().map((d) => ({ value: d.id, label: dimensionName(d.id), hint: bytes(d.bytes) }))}
                />
                <Segmented<Mode>
                  label={t("worlds.colorBy")}
                  value={mode()}
                  onChange={setMode}
                  options={(["time", "saved", "size"] as const).map((v) => ({ value: v, label: t(`worlds.color_${v}`) }))}
                />
                <div class="wm-legend">
                  <span class="hint">{t(`worlds.colorHint_${mode()}`)}</span>
                  <i style={{ background: ramp() }} />
                  <div class="row between num wl-small muted">
                    <span>{mode() === "time" ? t("common.seconds", { n: 1 }) : mode() === "saved" ? (range().savedTo ? ago(range().savedFrom) : "") : bytes(0)}</span>
                    <span>{mode() === "time" ? duration(range().time / TICKS) : mode() === "saved" ? (range().savedTo ? ago(range().savedTo) : "") : bytes(range().size)}</span>
                  </div>
                  <Show when={mode() === "time"}>
                    <span class="row gap-s wl-small soft">
                      <i class="wm-none" />
                      {t("worlds.nobody")}
                    </span>
                  </Show>
                </div>
                <span class="muted wl-small num">{t("worlds.chunkCount", { count: dims().find((d) => d.id === dim())?.chunks ?? 0 })}</span>
              </div>

              <Show when={picked().chunks}>
                <div class="card col gap-s" data-pad>
                  <b>{t("worlds.chunksPicked", { count: picked().chunks })}</b>
                  <span class="muted wl-small">{t("worlds.chunksPickedHint", { size: bytes(picked().bytes) })}</span>
                  <div class="row gap-s">
                    <Button size="s" tone="danger" icon="trash-2" disabled={props.world.open} onClick={removePicked}>
                      {t("common.delete")}
                    </Button>
                    <Button size="s" tone="ghost" onClick={clear}>
                      {t("common.clear")}
                    </Button>
                  </div>
                </div>
              </Show>

              <Show when={!picked().chunks && info(focus())}>
                {(i) => (
                  <div class="card col gap-s" data-pad>
                    <b class="num">{t("worlds.chunkTitle", { x: i().x, z: i().z })}</b>
                    <dl class="wm-facts num">
                      <dt>{t("worlds.blocks")}</dt>
                      <dd>
                        {i().x * 16}, {i().z * 16}
                      </dd>
                      <dt>{t("worlds.color_time")}</dt>
                      <dd>{timeText(i().time)}</dd>
                      <dt>{t("worlds.color_saved")}</dt>
                      <dd title={dateTime(i().saved)}>{ago(i().saved)}</dd>
                      <dt>{t("worlds.color_size")}</dt>
                      <dd>{bytes(i().size)}</dd>
                    </dl>
                    <Button size="s" icon="braces" onClick={() => navigate(`${worldPath(props.world, "data")}?chunk=${i().x},${i().z}&dim=${encodeURIComponent(dim()!)}`)}>
                      {t("worlds.lookInside")}
                    </Button>
                  </div>
                )}
              </Show>

              <div class="card col" data-pad>
                <div>
                  <b>{t("worlds.pruneTitle")}</b>
                  <p class="hint">{t("worlds.pruneBody")}</p>
                </div>
                <Show
                  when={limit() !== undefined}
                  fallback={
                    <Button icon="scissors" disabled={props.world.open} onClick={() => (clear(), void setLimit(0))}>
                      {t("worlds.pruneStart")}
                    </Button>
                  }
                >
                  <div class="col gap-s">
                    <Badge tone="danger">{limitName(limit()!)}</Badge>
                    <Slider label={t("worlds.pruneTitle")} min={0} max={LIMITS.length - 1} value={LIMITS.indexOf(limit()!)} onInput={(v) => setLimit(LIMITS[v])} />
                    <Show when={dims().length > 1}>
                      <div class="row gap-s wl-small" onClick={() => setEverywhere(!everywhere())}>
                        <Checkbox checked={everywhere()} onChange={setEverywhere} label={t("worlds.pruneAll")} />
                        {t("worlds.pruneAll")}
                      </div>
                    </Show>
                    <span class="hint">{t("worlds.pruneKeeps")}</span>
                  </div>
                  <Show when={plan()}>
                    {(p) => (
                      <div class="wm-plan">
                        <b>{bytes(p().bytes)}</b>
                        <span class="soft wl-small">{t("worlds.pruneResult", { n: num(p().removed), total: num(p().removed + p().kept + p().unreadable) })}</span>
                        <Progress value={p().removed / Math.max(1, p().removed + p().kept + p().unreadable)} />
                        <Show when={everywhere()}>
                          <For each={p().dimensions}>
                            {(d) => (
                              <span class="row between wl-small muted num">
                                <span class="truncate">{dimensionName(d.id)}</span>
                                <span>{bytes(d.bytes)}</span>
                              </span>
                            )}
                          </For>
                        </Show>
                      </div>
                    )}
                  </Show>
                  <div class="row gap-s wrap">
                    <Show
                      when={plan()}
                      fallback={
                        <Button icon="scan-search" onClick={async () => void setPlan(await prune(true))}>
                          {t("worlds.prunePreview")}
                        </Button>
                      }
                    >
                      <Button tone="danger" icon="scissors" disabled={!plan()!.removed || props.world.open} onClick={doPrune}>
                        {t("worlds.pruneGo")}
                      </Button>
                    </Show>
                    <Button tone="ghost" onClick={() => void setLimit()}>
                      {t("common.cancel")}
                    </Button>
                  </div>
                </Show>
              </div>
              <Show when={busy()}>
                {(x) => (
                  <div class="card col gap-s" data-pad>
                    <span class="soft wl-small">{tx(x().stage) || tx(x().title)}</span>
                    <Progress value={x().progress} />
                  </div>
                )}
              </Show>
            </Show>
          </aside>
        </div>
      </Show>
    </Show>
  );
}

const timeText = (ticks: number) => (ticks < 0 ? "…" : ticks === 0 ? t("worlds.nobody") : ticks < TICKS ? t("common.seconds", { n: 1 }) : duration(ticks / TICKS));
