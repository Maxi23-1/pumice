// One screenshot, as large as the window allows.
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { assetUrl } from "../../api/client";
import type { Screenshot } from "../../api/types";
import { bytes, date, num, percent, t, time } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { instanceById, instances } from "../../lib/state";
import { InstanceIcon } from "../../ui/art";
import { Button, Icon, type MenuEntry, MenuButton, openMenu, toastError } from "../../ui/kit";
import { fit, nearest, Overlay, Strip } from "./Overlay";
import { copyShot, exportShots, keyOf, placeOf, removeShots, setBanner, setFavourite, showFolder, type Shots } from "./shots";

const FIT = { k: 1, x: 0, y: 0 };

export function ShotViewer(props: {
  shots: Shots;
  index: number;
  onIndex: (i: number) => void;
  onClose: () => void;
  onTags: (s: Screenshot) => void;
  onCompare: (a: Screenshot, b: Screenshot) => void;
}) {
  const list = () => props.shots.items()!;
  const shot = createMemo(() => list()[props.index]!);
  const id = createMemo(() => keyOf(shot()));
  const [info, setInfo] = createSignal(innerWidth > 1100);
  const [box, setBox] = createSignal<[number, number]>([0, 0]);
  const [view, setView] = createSignal(FIT);
  const [ready, setReady] = createSignal<string>();
  let stage!: HTMLDivElement;

  const size = createMemo(() => fit(shot(), ...box()));
  /** Scale at which one pixel of the picture is one pixel of the screen. */
  const real = () => (shot().width || size()[0]) / Math.max(1, size()[0]) / devicePixelRatio;
  const most = () => Math.max(4, real() * 4);

  onMount(() => {
    const ro = new ResizeObserver(() => setBox([stage.clientWidth, stage.clientHeight]));
    ro.observe(stage);
    onCleanup(() => ro.disconnect());
  });
  createEffect(on(id, () => setView(FIT)));
  // The neighbours are fetched ahead, so that the arrows feel instant.
  createEffect(() => {
    for (const s of [list()[props.index + 1], list()[props.index - 1]]) if (s) Object.assign(new Image(), { crossOrigin: "anonymous", src: assetUrl(s.url) });
  });

  const go = (i: number) => props.onIndex(Math.min(list().length - 1, Math.max(0, i)));
  /** Zoom while the point under the pointer stays where it is. */
  const zoom = (k: number, x = 0, y = 0) => {
    const v = view();
    const next = Math.min(most(), Math.max(1, k));
    const f = next / v.k;
    setView(hold({ k: next, x: x - (x - v.x) * f, y: y - (y - v.y) * f }));
  };
  /** Keep the picture inside the stage. */
  const hold = (v: typeof FIT) => {
    const room = (i: 0 | 1) => Math.max(0, (size()[i] * v.k - box()[i]) / 2);
    return { k: v.k, x: Math.min(room(0), Math.max(-room(0), v.x)), y: Math.min(room(1), Math.max(-room(1), v.y)) };
  };
  const fromCentre = (e: MouseEvent): [number, number] => {
    const r = stage.getBoundingClientRect();
    return [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2];
  };
  const drag = (e: PointerEvent) => {
    if (e.button || view().k === 1 || (e.target as Element).closest("button")) return;
    const start = view();
    stage.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => setView(hold({ k: start.k, x: start.x + m.clientX - e.clientX, y: start.y + m.clientY - e.clientY }));
    stage.addEventListener("pointermove", move);
    stage.addEventListener("lostpointercapture", () => stage.removeEventListener("pointermove", move), { once: true });
  };

  const favourite = () => setFavourite(props.shots, [shot()], !shot().favorite);
  const drop = async () => {
    const next = list()[props.index + 1] ? props.index + 1 : props.index - 1;
    const key = next >= 0 ? list()[next]! : undefined;
    if (!(await removeShots([shot()]))) return;
    const i = key ? list().findIndex((s) => keyOf(s) === keyOf(key)) : -1;
    i >= 0 ? props.onIndex(i) : props.onClose();
  };
  const compare = () => {
    const other = nearest(list(), shot());
    if (other) props.onCompare(shot(), other);
  };
  const keys = (e: KeyboardEvent): boolean => {
    const run = (r: unknown) => (r instanceof Promise && r.catch(toastError), true);
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c") return run(copyShot(shot()));
    if (e.ctrlKey || e.metaKey || e.altKey) return false;
    const rtl = document.documentElement.dir === "rtl" ? -1 : 1;
    const act: Record<string, () => unknown> = {
      ArrowLeft: () => go(props.index - rtl),
      ArrowRight: () => go(props.index + rtl),
      Home: () => go(0),
      End: () => go(list().length - 1),
      "+": () => zoom(view().k * 1.4),
      "=": () => zoom(view().k * 1.4),
      "-": () => zoom(view().k / 1.4),
      "0": () => setView(FIT),
      i: () => setInfo(!info()),
      f: favourite,
      t: () => props.onTags(shot()),
      Delete: drop,
    };
    const f = act[e.key.length === 1 ? e.key.toLowerCase() : e.key];
    return f ? run(f()) : false;
  };

  const banners = (): MenuEntry[] => {
    const own = instanceById(shot().instance);
    const entry = (i: { id: string; name: string }): MenuEntry => ({ label: i.name, icon: "box", onSelect: () => setBanner(shot(), i.id) });
    return [{ title: t("gallery.bannerFor") }, own && entry(own), own && { separator: true }, ...instances().filter((i) => i.id !== own?.id).map(entry)];
  };

  return (
    <Overlay label={t("gallery.viewer")} onKey={keys} onClose={props.onClose}>
      <header class="gl-top">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={props.onClose} />
        <div class="grow">
          <b class="truncate">{placeOf(shot()) ?? instanceById(shot().instance)?.name ?? shot().instance}</b>
          <div class="muted num truncate">
            {date(shot().takenAt)} · {t("gallery.position", { n: num(props.index + 1), total: num(list().length) })}
          </div>
        </div>
        <Button tone="ghost" icon="heart" class="gl-fav" pressed={shot().favorite} tip={shot().favorite ? t("gallery.unfavourite") : t("gallery.favourite")} onClick={favourite} />
        <Button tone="ghost" icon="copy" tip={t("gallery.copy")} onClick={() => copyShot(shot())} />
        <Button tone="ghost" icon="columns-2" tip={t("gallery.compareTip")} disabled={list().length < 2} onClick={compare} />
        <Button tone="ghost" icon="folder-output" tip={t("gallery.export")} onClick={() => exportShots([shot()])} />
        <Button tone="ghost" icon="trash-2" tip={t("common.delete")} onClick={drop} />
        <Button tone="ghost" icon="info" pressed={info()} tip={t("common.details")} onClick={() => void setInfo(!info())} />
      </header>

      <div class="gl-body">
        <div
          ref={stage}
          class="gl-stage"
          data-zoomed={view().k > 1 ? "" : undefined}
          onPointerDown={drag}
          onDblClick={(e) => !(e.target as Element).closest("button") && (view().k > 1 ? setView(FIT) : zoom(Math.max(2, real()), ...fromCentre(e)))}
          onWheel={(e) => {
            e.preventDefault();
            zoom(view().k * Math.exp(-e.deltaY / 450), ...fromCentre(e));
          }}
          onContextMenu={(e) =>
            openMenu(e, [
              { label: t("gallery.copy"), icon: "copy", onSelect: () => copyShot(shot()) },
              { label: t("gallery.export"), icon: "folder-output", onSelect: () => exportShots([shot()]) },
              { label: t("common.openFolder"), icon: "folder-open", onSelect: () => showFolder(shot()) },
            ])
          }
        >
          <Show when={shot()} keyed>
            {(s) => (
              <div
                class="gl-photo"
                style={{ width: `${size()[0]}px`, height: `${size()[1]}px`, transform: `translate(-50%, -50%) translate(${view().x}px, ${view().y}px) scale(${view().k})` }}
              >
                <img src={assetUrl(`${s.url}&w=320`)} alt="" draggable={false} />
                {/* Asked for in the same way as by the copy button, so that it can use the cached file. */}
                <img
                  crossorigin="anonymous"
                  src={assetUrl(s.url)}
                  alt={t("gallery.shotOf", { place: placeOf(s) ?? instanceById(s.instance)?.name ?? "", when: date(s.takenAt) })}
                  draggable={false}
                  data-ready={ready() === keyOf(s) ? "" : undefined}
                  onLoad={() => setReady(keyOf(s))}
                />
              </div>
            )}
          </Show>
          <Show when={props.index > 0}>
            <button type="button" class="gl-arrow" data-side="start" tabindex={-1} aria-label={t("gallery.previous")} onClick={() => go(props.index - 1)}>
              <Icon name="chevron-left" size={26} />
            </button>
          </Show>
          <Show when={props.index < list().length - 1}>
            <button type="button" class="gl-arrow" data-side="end" tabindex={-1} aria-label={t("gallery.nextShot")} onClick={() => go(props.index + 1)}>
              <Icon name="chevron-right" size={26} />
            </button>
          </Show>
          <div class="gl-zoom" onDblClick={(e) => e.stopPropagation()}>
            <Button size="s" tone="ghost" icon="zoom-out" tip={t("gallery.zoomOut")} disabled={view().k <= 1} onClick={() => zoom(view().k / 1.5)} />
            <button type="button" class="num" onClick={() => (view().k > 1 ? setView(FIT) : zoom(real()))}>
              {percent(view().k / real())}
            </button>
            <Button size="s" tone="ghost" icon="zoom-in" tip={t("gallery.zoomIn")} disabled={view().k >= most()} onClick={() => zoom(view().k * 1.5)} />
          </div>
        </div>

        <Show when={info()}>
          <aside class="gl-info">
            <Show when={instanceById(shot().instance)}>
              {(i) => (
                <button type="button" class="gl-owner" onClick={() => navigate(`/instance/${encodeURIComponent(i().id)}`)}>
                  <InstanceIcon instance={i()} size={38} />
                  <span class="grow">
                    <b class="truncate">{i().name}</b>
                    <span class="muted">Minecraft {i().mcVersion}</span>
                  </span>
                  <Icon name="chevron-right" />
                </button>
              )}
            </Show>
            <dl>
              <Show when={shot().world}>
                <dt>{t("gallery.world")}</dt>
                <dd>{shot().world}</dd>
              </Show>
              <Show when={shot().server}>
                <dt>{t("gallery.server")}</dt>
                <dd>{shot().server}</dd>
              </Show>
              <dt>{t("gallery.taken")}</dt>
              <dd>
                {date(shot().takenAt)}, {time(shot().takenAt)}
              </dd>
              <Show when={shot().width}>
                <dt>{t("gallery.dimensions")}</dt>
                <dd class="num">
                  {num(shot().width)} × {num(shot().height)}
                </dd>
              </Show>
              <dt>{t("gallery.fileSize")}</dt>
              <dd class="num">{bytes(shot().size)}</dd>
              <dt>{t("gallery.file")}</dt>
              <dd class="gl-file">{shot().file}</dd>
            </dl>
            <div class="row wrap gap-s">
              <For each={shot().tags}>{(x) => <span class="chip">{x}</span>}</For>
              <button type="button" class="chip" onClick={() => props.onTags(shot())}>
                <Icon name="tag" />
                {shot().tags.length ? t("gallery.editTags") : t("gallery.newTag")}
              </button>
            </div>
            <div class="gl-acts">
              <MenuButton icon="image-plus" items={banners} align="start">
                {t("gallery.useBanner")}
              </MenuButton>
              <Button icon="folder-open" onClick={() => showFolder(shot())}>
                {t("common.openFolder")}
              </Button>
            </div>
          </aside>
        </Show>
      </div>
      <Strip list={list()} index={props.index} onPick={go} />
    </Overlay>
  );
}
