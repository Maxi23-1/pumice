// The full window view behind the viewer and the comparison, and the strip of pictures below it.
import { createMemo, For, type JSX, onCleanup, onMount } from "solid-js";
import { Portal } from "solid-js/web";
import { assetUrl } from "../../api/client";
import type { Screenshot } from "../../api/types";
import { dateTime } from "../../lib/i18n";
import { useWidth } from "../../ui/kit";
import { aspect } from "./layout";
import { keyOf } from "./shots";

export function Overlay(props: { label: string; onKey: (e: KeyboardEvent) => boolean; onClose: () => void; children: JSX.Element }) {
  let el!: HTMLDivElement;
  // A native listener, so that keys inside menus and dialogs opened from here do not arrive.
  const key = (e: KeyboardEvent) => {
    if (e.key === "Tab") {
      const list = [...el.querySelectorAll<HTMLElement>("button:not(:disabled):not([tabindex='-1']), [tabindex='0'], a[href]")].filter((n) => n.offsetParent);
      const edge = e.shiftKey ? list[0] : list[list.length - 1];
      if (document.activeElement !== edge && el.contains(document.activeElement)) return;
      (e.shiftKey ? list[list.length - 1] : list[0])?.focus();
    } else if (e.key === "Escape") props.onClose();
    else if (!props.onKey(e)) return;
    e.preventDefault();
    e.stopPropagation();
  };
  onMount(() => {
    // Below the title bar, whose height depends on the theme.
    el.style.top = `${(document.querySelector("[data-tauri-drag-region]")?.getBoundingClientRect().bottom ?? 1) - 1}px`;
    el.focus({ preventScroll: true });
    el.addEventListener("keydown", key);
    onCleanup(() => el.removeEventListener("keydown", key));
  });
  return (
    <Portal>
      <div ref={el} class="gl-over" role="dialog" aria-modal="true" aria-label={props.label} tabindex={-1}>
        {props.children}
      </div>
    </Portal>
  );
}

const STEP = 86;
export function Strip(props: { list: Screenshot[]; index: number; also?: number; onPick: (i: number) => void }) {
  const [measure, width] = useWidth();
  // The current picture is in the middle, except near the two ends of the list.
  const from = () => {
    const all = props.list.length * STEP;
    return all <= width() ? (all - width()) / 2 : Math.min(all - width(), Math.max(0, props.index * STEP + STEP / 2 - width() / 2));
  };
  const first = () => Math.max(0, Math.floor(from() / STEP) - 2);
  const near = createMemo(() => props.list.slice(first(), first() + Math.ceil(width() / STEP) + 5));
  return (
    <div ref={measure} class="gl-strip" onWheel={(e) => props.onPick(Math.min(props.list.length - 1, Math.max(0, props.index + Math.sign(e.deltaY || e.deltaX))))}>
      <For each={near()}>
        {(s, i) => {
          const at = () => first() + i();
          return (
            <button
              type="button"
              tabindex={-1}
              aria-label={dateTime(s.takenAt)}
              aria-current={at() === props.index ? "true" : undefined}
              data-also={at() === props.also ? "" : undefined}
              style={{ transform: `translateX(${at() * STEP - from() + 3}px)` }}
              onClick={() => props.onPick(at())}
            >
              <img src={assetUrl(`${s.url}&w=160`)} alt="" decoding="async" draggable={false} />
            </button>
          );
        }}
      </For>
    </div>
  );
}

/** The largest size of a picture inside a box. Small pictures are not blown up more than twice. */
export function fit(s: Screenshot, w: number, h: number): [number, number] {
  const a = s.width && s.height ? s.width / s.height : aspect(s);
  const width = Math.min(w, h * a, (s.width || w) * 2);
  return [Math.max(0, Math.round(width)), Math.max(0, Math.round(width / a))];
}

/** The picture taken closest in time, preferring the same instance and shape. */
export function nearest(list: Screenshot[], s: Screenshot): Screenshot | undefined {
  const score = (x: Screenshot) => Math.abs(x.takenAt - s.takenAt) + (x.instance === s.instance ? 0 : 1e13) + (Math.abs(aspect(x) - aspect(s)) < 0.02 ? 0 : 1e12);
  return list.reduce<Screenshot | undefined>((best, x) => (keyOf(x) !== keyOf(s) && (!best || score(x) < score(best)) ? x : best), undefined);
}
