// The comparison of one file: every version of it, side by side or blinking in place.
import { createEffect, createMemo, createSignal, For, Match, on, onCleanup, onMount, Show, Switch } from "solid-js";
import { assetUrl } from "../../../api/client";
import type { RespackAsset, RespackCandidate } from "../../../api/types";
import { bytes, t } from "../../../lib/i18n";
import { useWidth, Badge, Button, Callout, Dialog, type MenuEntry, MenuButton, Segmented, Skeleton } from "../../../ui/kit";
import { PackIcon } from "./parts";
import { Texture } from "./Texture";
import { assetName, assetPlace, CATEGORIES, folderName, folderOf, type Merge, packName } from "./model";

type Mode = "side" | "blink";
const [mode, setMode] = createSignal<Mode>("side");
const [backdrop, setBackdrop] = createSignal<"checks" | "dark" | "light">("checks");

/** "Use it for more than this file", for menus. */
export function widerChoices(m: Merge, a: RespackAsset, source: number): MenuEntry[] {
  const cat = CATEGORIES.find((c) => c.id === a.category);
  const kind = t(`tools.merge.cat_${a.category}`);
  return [
    { title: t("tools.merge.useAlso", { pack: packName(m.plan()?.sources[source]?.name ?? "") }) },
    { label: t("tools.merge.useFolder", { name: folderName(a.path) }), icon: "folder", onSelect: () => m.pickMany([folderOf(a.path)], source) },
    !!cat?.patterns.length && { label: t("tools.merge.useKind", { what: kind }), icon: cat.icon, onSelect: () => m.pickMany(cat.patterns, source) },
    source > 0 && { label: t("tools.merge.useAll"), icon: "arrow-up", onSelect: () => m.move(source, 0) },
  ];
}

export function Compare(props: { merge: Merge; index: number; total: number; onIndex: (i: number) => void; onClose: () => void }) {
  const m = props.merge;
  const [last, setLast] = createSignal<RespackAsset>();
  createEffect(() => m.need(props.index));
  createEffect(() => {
    const a = m.row(props.index);
    if (a) setLast(a);
  });
  const go = (d: number) => {
    const n = props.index + d;
    if (n >= 0 && n < props.total) props.onIndex(n);
  };
  // A file left out of the list shortens it.
  createEffect(() => {
    if (!props.total) props.onClose();
    else if (props.index >= props.total) props.onIndex(props.total - 1);
  });
  onMount(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.target as Element).closest("input, textarea, .popover, [role=radiogroup]") || e.ctrlKey || e.metaKey || e.altKey) return;
      const a = last();
      if (e.key === "ArrowLeft") go(-1);
      else if (e.key === "ArrowRight") go(1);
      else if (/^[1-9]$/.test(e.key) && a) {
        const c = a.candidates.find((x) => x.source === +e.key - 1);
        if (c && a.state !== "merged") m.pick(a, props.index, c.source);
      } else return;
      e.preventDefault();
    };
    addEventListener("keydown", key);
    onCleanup(() => removeEventListener("keydown", key));
  });
  return (
    <Dialog open width={1040} onClose={props.onClose} title={<Show when={last()} fallback={t("tools.merge.compare")}>{(a) => assetName(a().path)}</Show>}>
      <Show when={last()} fallback={<Skeleton h="340px" r="14px" />}>
        {(a) => <Body merge={m} asset={a()} index={props.index} total={props.total} go={go} />}
      </Show>
    </Dialog>
  );
}

function Body(props: { merge: Merge; asset: RespackAsset; index: number; total: number; go: (d: number) => void }) {
  const m = props.merge;
  const a = () => props.asset;
  const [ref, width] = useWidth();
  const [zoomBy, setZoomBy] = createSignal(0);
  const images = createMemo(() => a().candidates.filter((c) => c.width));
  const isImage = () => images().length > 0;
  const animated = () => images().some((c) => (c.frames ?? 1) > 1);
  const [playing, setPlaying] = createSignal(true);
  const name = (c: RespackCandidate) => packName(m.plan()?.sources[c.source]?.name ?? "");
  // One texel of the sharpest version is a whole number of pixels; softer ones use a multiple of it,
  // so every version has the same size on screen.
  const widest = () => Math.max(...images().map((c) => c.width ?? 16));
  const tallest = () => Math.max(...images().map((c) => ((c.height ?? 16) / Math.max(1, c.frames ?? 1)) * (widest() / (c.width ?? 16))));
  const columns = () => (mode() === "blink" ? 1 : Math.max(1, Math.min(images().length, Math.floor((width() + 12) / 232), images().length > 4 ? 3 : 4)));
  const room = () => ({ w: (mode() === "blink" ? Math.min(width(), 720) : (width() - (columns() - 1) * 12) / columns()) - 28, h: mode() === "blink" ? 330 : images().length > columns() ? 180 : 280 });
  const zoom = createMemo(() => {
    const fit = Math.min(room().w / widest(), room().h / tallest());
    const base = fit >= 1 ? Math.floor(fit) : 1 / Math.ceil(1 / Math.max(fit, 0.01));
    return zoomBy() >= 0 ? base * 2 ** zoomBy() : Math.max(1, base) / 2 ** -zoomBy();
  });
  createEffect(on(() => a().path, () => setZoomBy(0), { defer: true }));
  const wheel = (e: WheelEvent) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    setZoomBy((z) => Math.max(-2, Math.min(4, z + (e.deltaY < 0 ? 1 : -1))));
  };
  const won = (c: RespackCandidate) => a().winners.includes(c.source);
  const detail = (c: RespackCandidate) =>
    [c.width ? t("tools.merge.pixels", { w: c.width, h: Math.round((c.height ?? 0) / Math.max(1, c.frames ?? 1)) }) : "", (c.frames ?? 1) > 1 ? t("tools.merge.frames", { count: c.frames! }) : "", bytes(c.size)].filter(Boolean).join(" · ");
  const out = () => a().state === "left_out";

  const Choose = (p: { c: RespackCandidate; n: number }) => (
    <Show
      when={a().state !== "merged" && !out()}
      fallback={
        <Show when={won(p.c)}>
          <Badge tone="ok" icon="combine">
            {t("tools.merge.combinedIn")}
          </Badge>
        </Show>
      }
    >
      <div class="btn-group">
        <Button size="s" tone={won(p.c) ? "soft" : "neutral"} icon={won(p.c) ? "check" : undefined} onClick={() => m.pick(a(), props.index, p.c.source)} aria-pressed={won(p.c)}>
          {won(p.c) ? t("tools.merge.used") : t("tools.merge.useThis")}
        </Button>
        <MenuButton size="s" tone={won(p.c) ? "soft" : "neutral"} icon="chevron-down" tip={t("tools.merge.useMore")} items={() => widerChoices(m, a(), p.c.source)} />
      </div>
    </Show>
  );
  const Label = (p: { c: RespackCandidate; n: number }) => (
    <div class="mg-cand-label">
      <PackIcon merge={m} source={p.c.source} size={30} />
      <div class="grow">
        <b class="truncate">{name(p.c)}</b>
        <span class="muted num truncate">{p.c.hidden ? t("tools.merge.hiddenBy") : p.n > 0 && p.c.same ? t("tools.merge.sameAsFirst") : detail(p.c)}</span>
      </div>
    </div>
  );

  return (
    <div class="mg-compare" ref={ref} onWheel={wheel}>
      <div class="mg-compare-bar">
        <span class="muted grow truncate">{assetPlace(a())}</span>
        <Show when={isImage()}>
          <Show when={images().length > 1}>
            <Segmented
              label={t("tools.merge.compare")}
              value={mode()}
              onChange={setMode}
              options={[
                { value: "side", label: t("tools.merge.side"), icon: "columns-2" },
                { value: "blink", label: t("tools.merge.blink"), icon: "layers" },
              ]}
            />
          </Show>
          <div class="btn-group">
            <Button icon="zoom-out" tip={t("tools.merge.zoomOut")} disabled={zoomBy() <= -2} onClick={() => void setZoomBy(zoomBy() - 1)} />
            <Button icon="zoom-in" tip={t("tools.merge.zoomIn")} disabled={zoomBy() >= 4} onClick={() => void setZoomBy(zoomBy() + 1)} />
          </div>
          <Button icon={backdrop() === "checks" ? "grid-3x3" : backdrop() === "dark" ? "moon" : "sun"} tip={t("tools.merge.backdrop")} onClick={() => void setBackdrop(backdrop() === "checks" ? "dark" : backdrop() === "dark" ? "light" : "checks")} />
          <Show when={animated()}>
            <Button icon={playing() ? "pause" : "play"} tip={playing() ? t("tools.merge.pause") : t("common.play")} onClick={() => void setPlaying(!playing())} />
          </Show>
        </Show>
      </div>

      <Show when={a().state === "merged"}>
        <Callout tone="ok" icon="combine" title={t("tools.merge.combinedTitle", { count: a().winners.length })}>
          {t(`tools.merge.combined_${a().category === "lang" ? "lang" : a().category === "sounds" ? "sounds" : "other"}`)}
        </Callout>
      </Show>
      <Show when={out()}>
        <Callout
          tone="info"
          icon="eye-off"
          title={t(`tools.merge.out_${a().leftOut ?? "excluded"}`)}
          actions={
            <Show when={a().leftOut === "excluded" && (m.project()?.excluded ?? []).includes(a().path)}>
              <Button size="s" icon="undo-2" onClick={() => m.exclude(a().path, false)}>
                {t("tools.merge.putBack")}
              </Button>
            </Show>
          }
        >
          {t(`tools.merge.outWhy_${a().leftOut ?? "excluded"}`)}
        </Callout>
      </Show>
      <Show when={a().follows && !out()}>
        <Callout tone="info" icon="link">
          {t("tools.merge.follows")}
        </Callout>
      </Show>

      <Switch>
        <Match when={isImage() && mode() === "blink" && images().length > 1}>
          <Blink images={images()} zoom={zoom()} playing={playing()} label={(c, n) => <Label c={c} n={n} />} choose={(c, n) => <Choose c={c} n={n} />} name={name} />
        </Match>
        <Match when={isImage()}>
          <div class="mg-cands" style={{ "grid-template-columns": `repeat(${columns()}, minmax(0, 1fr))` }}>
            <For each={images()}>
              {(c, i) => (
                <div class="mg-cand" data-on={won(c) ? "" : undefined}>
                  <div class="mg-stage" data-back={backdrop()} style={{ height: `${room().h + 28}px` }}>
                    <Texture candidate={c} zoom={zoom() * (widest() / (c.width ?? 16))} playing={playing()} label={name(c)} />
                  </div>
                  <Label c={c} n={i()} />
                  <Choose c={c} n={i()} />
                </div>
              )}
            </For>
          </div>
        </Match>
        <Match when={true}>
          <div class="list">
            <For each={a().candidates}>
              {(c, i) => (
                <div class="list-row mg-file" data-on={won(c) ? "" : undefined}>
                  <Label c={c} n={i()} />
                  <Show when={a().path.endsWith(".ogg")}>
                    <Listen url={c.url} />
                  </Show>
                  <Choose c={c} n={i()} />
                </div>
              )}
            </For>
          </div>
        </Match>
      </Switch>

      <footer class="mg-compare-foot">
        <Button icon="arrow-left" tip={t("tools.merge.previous")} disabled={props.index === 0} onClick={() => props.go(-1)} />
        <span class="num muted">{t("tools.merge.position", { n: props.index + 1, total: props.total })}</span>
        <Button icon="arrow-right" tip={t("common.next")} disabled={props.index >= props.total - 1} onClick={() => props.go(1)} />
        <code class="mono muted truncate grow selectable" title={a().path}>
          {a().path}
        </code>
        <Show when={!out()}>
          <Button size="s" tone="ghost" icon="eye-off" onClick={() => void m.exclude(a().path, true)}>
            {t("tools.merge.leaveOut")}
          </Button>
        </Show>
      </footer>
    </div>
  );
}

function Blink(props: {
  images: RespackCandidate[];
  zoom: number;
  playing: boolean;
  name: (c: RespackCandidate) => string;
  label: (c: RespackCandidate, n: number) => import("solid-js").JSX.Element;
  choose: (c: RespackCandidate, n: number) => import("solid-js").JSX.Element;
}) {
  const [at, setAt] = createSignal(0);
  const [auto, setAuto] = createSignal(true);
  createEffect(() => {
    if (!auto()) return;
    const id = setInterval(() => document.visibilityState === "visible" && setAt((n) => (n + 1) % props.images.length), 800);
    onCleanup(() => clearInterval(id));
  });
  createEffect(() => at() >= props.images.length && setAt(0));
  const widest = () => Math.max(...props.images.map((c) => c.width ?? 16));
  return (
    <div class="mg-blink">
      <div class="mg-stage" data-back={backdrop()} style={{ height: "358px" }}>
        {/* All versions stay mounted, so that switching is instant and animations keep their pace. */}
        <For each={props.images}>
          {(c, i) => (
            <div class="mg-layer" style={{ visibility: i() === at() ? "visible" : "hidden" }}>
              <Texture candidate={c} zoom={props.zoom * (widest() / (c.width ?? 16))} playing={props.playing} label={props.name(c)} />
            </div>
          )}
        </For>
      </div>
      <div class="row wrap">
        <Button size="s" icon={auto() ? "pause" : "play"} onClick={() => void setAuto(!auto())}>
          {auto() ? t("tools.merge.hold") : t("tools.merge.blinkGo")}
        </Button>
        <For each={props.images}>
          {(c, i) => (
            <button
              type="button"
              class="chip"
              aria-pressed={i() === at()}
              onClick={() => {
                setAuto(false);
                setAt(i());
              }}
            >
              {c.source + 1}. {props.name(c)}
            </button>
          )}
        </For>
      </div>
      <Show when={props.images[at()]}>
        {(c) => (
          <div class="row">
            <div class="grow">{props.label(c(), at())}</div>
            {props.choose(c(), at())}
          </div>
        )}
      </Show>
    </div>
  );
}

function Listen(props: { url: string }) {
  const [state, setState] = createSignal<"idle" | "on" | "failed">("idle");
  let audio: HTMLAudioElement | undefined;
  onCleanup(() => audio?.pause());
  const toggle = () => {
    if (state() === "on") {
      audio?.pause();
      return setState("idle");
    }
    audio = new Audio(assetUrl(props.url));
    audio.onended = () => setState("idle");
    audio.onerror = () => setState("failed");
    setState("on");
    void audio.play().catch(() => setState("failed"));
  };
  return (
    <Show when={state() !== "failed"} fallback={<span class="muted">{t("tools.merge.noSound")}</span>}>
      <Button size="s" tone="ghost" icon={state() === "on" ? "circle-stop" : "volume-2"} onClick={() => void toggle()}>
        {state() === "on" ? t("common.stop") : t("tools.merge.listen")}
      </Button>
    </Show>
  );
}

