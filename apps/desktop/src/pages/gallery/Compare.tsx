// Two screenshots on top of each other with a slider between them, for example before and after a shader pack.
import { createEffect, createMemo, createSignal, onCleanup, onMount, Show } from "solid-js";
import { assetUrl } from "../../api/client";
import type { Screenshot } from "../../api/types";
import { dateTime, percent, t } from "../../lib/i18n";
import { Button, Icon, Segmented } from "../../ui/kit";
import { fit, Overlay, Strip } from "./Overlay";
import { keyOf } from "./shots";

export function Compare(props: { list: Screenshot[]; before?: Screenshot; after?: Screenshot; onChange: (before: Screenshot, after: Screenshot) => void; onClose: () => void }) {
  const [split, setSplit] = createSignal(0.5);
  const [mode, setMode] = createSignal<"slider" | "beside">("slider");
  /** The side that a click in the strip replaces. */
  const [side, setSide] = createSignal<"before" | "after">("after");
  const [box, setBox] = createSignal<[number, number]>([0, 0]);
  let stage!: HTMLDivElement;
  let photo: HTMLDivElement | undefined;
  onMount(() => {
    const ro = new ResizeObserver(() => setBox([stage.clientWidth, stage.clientHeight]));
    ro.observe(stage);
    onCleanup(() => ro.disconnect());
  });
  // One of them was deleted somewhere else.
  createEffect(() => (!props.before || !props.after) && props.onClose());

  const size = createMemo(() => (props.before ? fit(props.before, ...box()) : [0, 0]));
  const at = (s?: Screenshot) => (s ? props.list.findIndex((x) => keyOf(x) === keyOf(s)) : -1);
  const pick = (i: number) => {
    const s = props.list[i];
    if (!s || !props.before || !props.after) return;
    if (side() === "before") keyOf(s) !== keyOf(props.after) && props.onChange(s, props.after);
    else keyOf(s) !== keyOf(props.before) && props.onChange(props.before, s);
  };
  /** The next picture for the chosen side, skipping the one on the other side. */
  const step = (d: number) => {
    const [own, other] = side() === "before" ? [at(props.before), at(props.after)] : [at(props.after), at(props.before)];
    pick(own + d === other ? own + 2 * d : own + d);
  };
  const slide = (e: PointerEvent) => {
    if (e.button || mode() !== "slider" || !photo) return;
    const el = photo;
    const put = (m: PointerEvent) => {
      const r = el.getBoundingClientRect();
      setSplit(Math.min(1, Math.max(0, (m.clientX - r.left) / r.width)));
    };
    stage.setPointerCapture(e.pointerId);
    put(e);
    stage.addEventListener("pointermove", put);
    stage.addEventListener("lostpointercapture", () => stage.removeEventListener("pointermove", put), { once: true });
  };
  const keys = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return false;
    const onHandle = (e.target as Element).getAttribute("role") === "slider";
    if (onHandle && (e.key === "ArrowLeft" || e.key === "ArrowRight")) setSplit(Math.min(1, Math.max(0, split() + (e.key === "ArrowRight" ? 0.02 : -0.02))));
    else if (e.key === "ArrowLeft") step(-1);
    else if (e.key === "ArrowRight") step(1);
    else return false;
    return true;
  };
  const Side = (p: { of: "before" | "after" }) => (
    <button type="button" class="gl-side" aria-pressed={side() === p.of} onClick={() => setSide(p.of)}>
      <b>{t(`gallery.${p.of}`)}</b>
      <span class="muted num truncate">{dateTime(props[p.of]?.takenAt ?? 0)}</span>
    </button>
  );
  const Photo = (p: { shot: Screenshot; clip?: string }) => (
    <img crossorigin="anonymous" src={assetUrl(p.shot.url)} alt={dateTime(p.shot.takenAt)} draggable={false} style={{ "clip-path": p.clip }} />
  );
  return (
    <Overlay label={t("gallery.compareTitle")} onKey={keys} onClose={props.onClose}>
      <header class="gl-top">
        <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={props.onClose} />
        <div class="grow">
          <b>{t("gallery.compareTitle")}</b>
          <div class="muted truncate">{t(mode() === "slider" ? "gallery.compareHint" : "gallery.besideHint")}</div>
        </div>
        <Segmented
          label={t("gallery.compareTitle")}
          value={mode()}
          onChange={setMode}
          options={[
            { value: "slider", label: t("gallery.modeSlider") },
            { value: "beside", label: t("gallery.modeBeside") },
          ]}
        />
      </header>
      <div class="gl-body">
        <div ref={stage} class="gl-stage" data-mode={mode()} onPointerDown={slide}>
          <Show when={props.before && props.after}>
            <Show
              when={mode() === "slider"}
              fallback={
                <div class="gl-beside">
                  <Photo shot={props.before!} />
                  <Photo shot={props.after!} />
                </div>
              }
            >
              <div ref={photo} class="gl-photo" style={{ width: `${size()[0]}px`, height: `${size()[1]}px`, transform: "translate(-50%, -50%)" }}>
                <Photo shot={props.before!} />
                <Photo shot={props.after!} clip={`inset(0 0 0 ${split() * 100}%)`} />
                <div
                  class="gl-handle"
                  role="slider"
                  tabindex={0}
                  aria-label={t("gallery.divider")}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={Math.round(split() * 100)}
                  aria-valuetext={percent(split())}
                  style={{ left: `${split() * 100}%` }}
                >
                  <span>
                    <Icon name="arrow-left-right" size={18} />
                  </span>
                </div>
              </div>
            </Show>
          </Show>
        </div>
      </div>
      <div class="gl-sides">
        <Side of="before" />
        <Button tone="ghost" icon="arrow-left-right" tip={t("gallery.swap")} onClick={() => props.before && props.after && props.onChange(props.after, props.before)} />
        <Side of="after" />
      </div>
      <Strip list={props.list} index={Math.max(0, at(props[side()]))} also={at(props[side() === "before" ? "after" : "before"])} onPick={pick} />
    </Overlay>
  );
}
