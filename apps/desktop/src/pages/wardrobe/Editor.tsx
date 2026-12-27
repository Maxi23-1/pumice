// "Touch up": paint a skin on the 3D player or on the flat template.
import { createEffect, createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { pickFile } from "../../lib/files";
import { t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { back, canBack, navigate } from "../../lib/router";
import { Button, Dialog, ErrorNote, Icon, type IconName, MenuButton, prompt, Segmented, Select, Skeleton, Switch, toast, tooltip } from "../../ui/kit";
import { ColourPicker } from "./ColourPicker";
import { addFiles } from "./dialogs";
import { faceRect, type Layer, mirrored, PARTS, skinBoxes, type SkinVariant, texelTable } from "./model";
import { addPixels, area, blankSkin, download, fromHex, getPixel, line, loadImage, mainColours, type RGBA, setPixel, SIZE, toHex, toPixels, toPng } from "./pixels";
import { Template } from "./Template";
import { createViewer, type Viewer } from "./viewer";

type Tool = "brush" | "eraser" | "fill" | "pick";
const TOOLS: { id: Tool; icon: IconName; key: string }[] = [
  { id: "brush", icon: "brush", key: "B" },
  { id: "eraser", icon: "eraser", key: "E" },
  { id: "fill", icon: "paint-bucket", key: "F" },
  { id: "pick", icon: "pipette", key: "I" },
];
/** Body parts to look at alone, because arms and legs hide each other. */
const VIEWS = { all: [0, 1, 2, 3, 4, 5], head: [0], body: [1], arms: [2, 3], legs: [4, 5], leftLimbs: [3, 5], rightLimbs: [2, 4] };
type View = keyof typeof VIEWS;

interface Draft {
  image: ImageData;
  variant: SkinVariant;
  undo: Uint8ClampedArray[];
  redo: Uint8ClampedArray[];
}
// Unsaved work survives a look at another page.
const drafts = new Map<string, Draft>();
const LIMIT = 200;

export default function Editor(props: { id: string }) {
  const skins = useQuery("skins.list");
  const source = () => skins()?.find((s) => s.sha1 === props.id);
  const [draft, setDraft] = createSignal<Draft>();
  const [error, setError] = createSignal<unknown>();
  const load = async () => {
    setError();
    const kept = drafts.get(props.id);
    if (kept) return void setDraft(kept);
    try {
      const image = props.id === "new" ? blankSkin("classic") : toPixels(await loadImage(`/skin/${props.id}.png`));
      const d: Draft = { image, variant: source()?.variant ?? "classic", undo: [], redo: [] };
      drafts.set(props.id, d);
      setDraft(d);
    } catch (e) {
      setError(e);
    }
  };
  createEffect(() => {
    if (!draft() && (props.id === "new" || skins())) void load();
  });
  return (
    <div class="page" data-wide="">
      <Show
        when={draft()}
        fallback={
          <Show when={error() ?? skins.error()} fallback={<Skeleton h="70vh" r="var(--p-radius-l)" />}>
            {(e) => <ErrorNote error={e()} retry={load} />}
          </Show>
        }
      >
        {(d) => <Studio id={props.id} draft={d()} name={source()?.name} />}
      </Show>
    </div>
  );
}

function Studio(props: { id: string; draft: Draft; name?: string }) {
  const d = props.draft;
  const [variant, setVariant] = createSignal(d.variant);
  const [version, setVersion] = createSignal(0, { equals: false });
  const [tool, setTool] = createSignal<Tool>("brush");
  const [size, setSize] = createSignal<"1" | "2" | "3">("1");
  const [layer, setLayer] = createSignal<Layer>(0);
  const [mirror, setMirror] = createSignal(true);
  const [vary, setVary] = createSignal(false);
  const [view, setView] = createSignal<View>("all");
  const [colour, setColour] = createSignal(mainColours(d.image.data, 1)[0] ?? "#f5b83d");
  const [recent, setRecent] = createSignal<string[]>([]);
  const [hover, setHover] = createSignal<[number, number]>();
  const [rescue, setRescue] = createSignal<string>();
  let viewer: Viewer | undefined;
  let canvas!: HTMLCanvasElement;

  const table = createMemo(() => texelTable(variant()));
  const texel = (p: [number, number] | undefined) => (p ? table()[p[1] * SIZE + p[0]] : undefined);
  const own = (p: [number, number] | undefined) => texel(p)?.layer === layer();
  const changed = () => {
    setVersion(version() + 1);
    viewer?.setSkin(d.image, variant());
  };
  /** The other half of the body, when painting both at once. */
  const twin = (p: [number, number]): [number, number] | undefined => {
    const x = mirror() ? texel(p) : undefined;
    return x && mirrored(x, variant());
  };

  // ---- strokes ----

  let stroke: { before: Uint8ClampedArray; last: [number, number]; done: Set<number>; touched: boolean } | undefined;
  // The palette follows finished strokes only, so that swatches do not jump while painting.
  const palette = createMemo<string[]>((old) => (version(), stroke ? old : mainColours(d.image.data)), []);

  const tint = (): RGBA => {
    if (tool() === "eraser") return [0, 0, 0, 0];
    const c = fromHex(colour());
    if (!vary()) return c;
    const k = 0.92 + Math.random() * 0.16;
    return [c[0] * k, c[1] * k, c[2] * k, 255];
  };
  const dab = (p: [number, number]) => {
    const home = texel(p);
    if (!home || home.layer !== layer()) return;
    const n = +size();
    const from = -Math.floor((n - 1) / 2);
    for (let j = from; j < from + n; j++)
      for (let i = from; i < from + n; i++) {
        const q: [number, number] = [p[0] + i, p[1] + j];
        const at = texel(q);
        const key = q[1] * SIZE + q[0];
        // A wide brush stays on the face it touches, and one stroke colours a pixel only once.
        if (!at || at.part !== home.part || at.face !== home.face || at.layer !== home.layer || stroke!.done.has(key)) continue;
        stroke!.done.add(key);
        const c = tint();
        setPixel(d.image.data, ...q, c);
        const other = twin(q);
        if (other) {
          stroke!.done.add(other[1] * SIZE + other[0]);
          setPixel(d.image.data, ...other, c);
        }
      }
    stroke!.touched = true;
  };
  const take = (p: [number, number]) => {
    let c = getPixel(d.image.data, ...p);
    const x = texel(p);
    if (!c[3] && x) {
      // Nothing here: the colour one sees is that of the skin below.
      const [u, v] = faceRect(skinBoxes(variant())[x.part]!, x.face);
      c = getPixel(d.image.data, u + x.i, v + x.j);
    }
    setColour(toHex(c));
    setTool("brush");
  };

  const onPaint = (p: [number, number] | undefined, phase: "hover" | "down" | "move" | "up"): boolean => {
    setHover(own(p) ? p : undefined);
    if (phase === "down") {
      if (!p || !own(p)) return false;
      if (tool() === "pick") {
        take(p);
        return true;
      }
      stroke = { before: d.image.data.slice(), last: p, done: new Set(), touched: false };
      if (tool() === "fill") {
        const c = tint();
        const spots = area(d.image.data, ...p, variant());
        const others = spots.map(twin);
        for (const q of [...spots, ...others]) if (q) setPixel(d.image.data, ...q, vary() ? tint() : c);
        stroke.touched = true;
        finish();
      } else dab(p);
      changed();
      return true;
    }
    if (phase === "move" && stroke && p && own(p)) {
      const [a, b] = [texel(stroke.last), texel(p)];
      const joined = a && b && a.part === b.part && a.face === b.face;
      for (const q of joined ? line(stroke.last, p) : [p]) dab(q);
      stroke.last = p;
      changed();
    }
    if (phase === "up") finish();
    return true;
  };
  const finish = () => {
    const s = stroke;
    stroke = undefined;
    if (!s?.touched) return;
    d.undo.push(s.before);
    if (d.undo.length > LIMIT) d.undo.shift();
    d.redo = [];
    if (tool() !== "eraser") setRecent([colour(), ...recent().filter((c) => c !== colour())].slice(0, 8));
    changed();
  };
  const step = (from: "undo" | "redo") => {
    const next = d[from].pop();
    if (!next) return;
    d[from === "undo" ? "redo" : "undo"].push(d.image.data.slice());
    d.image.data.set(next);
    changed();
  };
  const can = (k: "undo" | "redo") => (version(), d[k].length > 0);

  // ---- the player ----

  onMount(() => {
    try {
      viewer = createViewer(canvas, { interactive: true, yaw: 0.5 });
      onCleanup(viewer.dispose);
      viewer.setSkin(d.image, variant());
    } catch (e) {
      console.warn(e);
      canvas.remove();
    }
    createEffect(() => {
      const l = layer();
      viewer?.setPaint((hit, phase) => onPaint(hit && [hit.x, hit.y], phase), l);
      // The outer layer would cover the skin that is being painted.
      viewer?.setParts(VIEWS[view()].reduce((m, p) => m | (1 << p) | (l << (p + 6)), 0));
    });
    createEffect(() => {
      const p = hover();
      viewer?.setMark(p, p && twin(p));
    });
  });
  const marks = createMemo(() => {
    const p = hover();
    return p ? [p, twin(p)].filter((x) => !!x) : [];
  });
  createEffect(() => layer() === 0 && tool() === "eraser" && setTool("brush"));

  const setArms = (v: SkinVariant) => {
    d.variant = v;
    setVariant(v);
    changed();
  };

  // ---- leaving ----

  const leave = () => {
    if (!d.undo.length) drafts.delete(props.id);
    else toast({ tone: "info", title: t("wardrobe.draftKept"), body: t("wardrobe.draftKeptBody") });
    canBack() ? back() : navigate("/wardrobe");
  };
  const saved = (sha1: string) => {
    drafts.delete(props.id);
    navigate(`/wardrobe?skin=${sha1}`, { replace: true });
  };
  const save = async () => {
    const name = await prompt({ title: t("wardrobe.saveTitle"), label: t("shell.name"), value: props.name ? t("wardrobe.copyOf", { name: props.name }) : t("wardrobe.mySkin"), confirm: t("common.save") });
    if (!name) return;
    const s = await addPixels(d.image.data, name, variant());
    if (s) {
      toast({ tone: "ok", title: t("wardrobe.added", { name: s.name }) });
      return saved(s.sha1);
    }
    download(await toPng(d.image.data), `${name}.png`, "image/png");
    setRescue(name);
  };
  const startOver = () => {
    const first = d.undo[0];
    if (!first) return;
    d.undo.push(d.image.data.slice());
    d.redo = [];
    d.image.data.set(first);
    changed();
  };

  const keys = (e: KeyboardEvent) => {
    if ((e.target as Element).closest?.("input, textarea, .dialog")) return;
    const k = e.key.toLowerCase();
    if (e.ctrlKey || e.metaKey) {
      if (k === "z") step(e.shiftKey ? "redo" : "undo");
      else if (k === "y") step("redo");
      else if (k === "s") void save();
      else return;
    } else if (k === "m") setMirror(!mirror());
    else if (k === "o") setLayer(layer() ? 0 : 1);
    else {
      const hit = TOOLS.find((x) => x.key.toLowerCase() === k);
      if (!hit || (hit.id === "eraser" && !layer())) return;
      setTool(hit.id);
    }
    e.preventDefault();
  };
  addEventListener("keydown", keys);
  onCleanup(() => removeEventListener("keydown", keys));

  const spot = () => {
    const x = texel(hover());
    return x ? t("wardrobe.spot", { part: t(`wardrobe.${x.layer ? "part" : "limb"}_${x.layer ? ["hat", "jacket", "rightSleeve", "leftSleeve", "rightPants", "leftPants"][x.part] : PARTS[x.part]}`), side: t(`wardrobe.face_${x.face}`) }) : t(layer() ? "wardrobe.paintOuterHint" : "wardrobe.paintHint");
  };

  return (
    <>
      <header class="page-head">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={leave} />
        <h1 class="grow truncate">{props.name ? t("wardrobe.touchUpName", { name: props.name }) : t("wardrobe.newSkin")}</h1>
        <div class="btn-group">
          <Button icon="undo-2" tip={`${t("common.undo")} (Ctrl Z)`} disabled={!can("undo")} onClick={() => step("undo")} />
          <Button icon="undo-2" class="wd-redo" tip={`${t("wardrobe.redo")} (Ctrl Y)`} disabled={!can("redo")} onClick={() => step("redo")} />
        </div>
        <Button tone="primary" icon="save" onClick={save}>
          {t("wardrobe.keepWithout")}
        </Button>
        <MenuButton
          tone="ghost"
          icon="ellipsis-vertical"
          tip={t("common.more")}
          items={() => [
            { label: t("wardrobe.startOver"), icon: "rotate-ccw", disabled: !d.undo.length, onSelect: startOver },
            { label: t("wardrobe.exportPng"), icon: "file-down", onSelect: async () => download(await toPng(d.image.data), `${props.name ?? t("wardrobe.mySkin")}.png`, "image/png") },
          ]}
        />
      </header>

      <div class="wd-edit">
        <div class="card wd-tools" role="toolbar" aria-label={t("wardrobe.tools")} aria-orientation="vertical">
          <For each={TOOLS}>
            {(x) => (
              <Button
                tone="ghost"
                icon={x.icon}
                pressed={tool() === x.id}
                disabled={x.id === "eraser" && !layer()}
                tip={`${t(`wardrobe.tool_${x.id}`)} (${x.key})`}
                onClick={() => void setTool(x.id)}
              />
            )}
          </For>
          <div class="menu-sep" />
          <Button tone="ghost" icon="columns-2" pressed={mirror()} tip={`${t("wardrobe.mirror")} (M)`} onClick={() => void setMirror(!mirror())} />
          <div class="menu-sep" />
          <For each={["1", "2", "3"] as const}>
            {(n) => (
              <button
                type="button"
                class="btn wd-size"
                data-tone="ghost"
                data-icon-only=""
                aria-label={t("wardrobe.brushSize", { n })}
                aria-pressed={size() === n}
                ref={(el) => tooltip(el, () => t("wardrobe.brushSize", { n }), () => "right")}
                onClick={() => setSize(n)}
              >
                <i style={{ width: `${+n * 5}px`, height: `${+n * 5}px` }} />
              </button>
            )}
          </For>
        </div>

        <div class="card wd-easel">
          <div class="wd-easel-bar">
            <Segmented
              label={t("wardrobe.layer")}
              value={String(layer())}
              onChange={(v) => setLayer(+v as Layer)}
              options={[
                { value: "0", label: t("wardrobe.layer_0") },
                { value: "1", label: t("wardrobe.layer_1") },
              ]}
            />
            <Select
              size="s"
              icon="eye"
              label={t("wardrobe.view")}
              value={view()}
              onChange={setView}
              options={(Object.keys(VIEWS) as View[]).map((v) => ({ value: v, label: t(`wardrobe.view_${v}`) }))}
            />
            <Select
              size="s"
              label={t("wardrobe.arms")}
              value={variant()}
              onChange={setArms}
              options={[
                { value: "classic", label: t("wardrobe.classicArms") },
                { value: "slim", label: t("wardrobe.slimArms") },
              ]}
            />
          </div>
          <div class="wd-views">
            <div class="wd-paint-3d" data-tool={tool()}>
              <canvas ref={canvas} class="wd-canvas" tabindex={0} role="img" aria-label={t("wardrobe.turnHint")} />
            </div>
            <div class="wd-paint-flat">
              <Template image={d.image} version={version()} variant={variant()} layer={layer()} marks={marks()} onPaint={onPaint} />
            </div>
          </div>
          <p class="wd-spot" aria-live="polite">
            <Icon name={hover() ? "map-pin" : "info"} size={15} />
            {spot()}
          </p>
        </div>

        <div class="card wd-paints">
          <ColourPicker value={colour()} onChange={(c) => (setColour(c), tool() === "eraser" && setTool("brush"))} skin={palette()} recent={recent()} />
          <label class="wd-switch gap-s">
            <span class="grow">{t("wardrobe.vary")}</span>
            <Switch label={t("wardrobe.vary")} checked={vary()} onChange={setVary} />
          </label>
        </div>
      </div>

      <Dialog
        open={!!rescue()}
        width={460}
        title={t("wardrobe.oneMoreStep")}
        onClose={() => setRescue()}
        footer={
          <Button
            tone="primary"
            icon="folder-open"
            onClick={async () => {
              const path = await pickFile({ title: t("wardrobe.chooseFile"), extensions: ["png"] });
              const s = path && (await addFiles([path]));
              if (s) saved(s.sha1);
            }}
          >
            {t("wardrobe.chooseSaved")}
          </Button>
        }
      >
        <p class="soft">{t("wardrobe.oneMoreStepBody", { file: `${rescue()}.png` })}</p>
      </Dialog>
    </>
  );
}
