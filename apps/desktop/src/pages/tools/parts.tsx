// Pieces shared by the tools.
import { For, type JSX, Show, createSignal } from "solid-js";
import { t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { Button } from "../../ui/kit";

/** Title row of a tool, with the way back. */
export const ToolHead = (props: { title: JSX.Element; hint?: JSX.Element; back?: string; end?: JSX.Element }) => (
  <header class="page-head tl-head">
    <Button tone="ghost" icon="arrow-left" tip={t("common.back")} onClick={() => navigate(props.back ?? "/tools")} />
    <div class="grow">
      <h1 class="truncate">{props.title}</h1>
      <Show when={props.hint}>
        <p>{props.hint}</p>
      </Show>
    </div>
    <Show when={props.end}>
      <div class="row gap-s">{props.end}</div>
    </Show>
  </header>
);

/**
 * A list that is reordered by dragging. Pointer events instead of the drag and drop of HTML,
 * which the webview takes away to report dropped files. Rows have one fixed height.
 */
export function Reorder<T extends { id: string }>(props: {
  items: T[];
  rowHeight: number;
  onMove: (from: number, to: number) => void;
  children: (item: T, index: () => number, grip: { onPointerDown: (e: PointerEvent) => void; onKeyDown: (e: KeyboardEvent) => void }) => JSX.Element;
  label: string;
}) {
  const [drag, setDrag] = createSignal<{ from: number; to: number; dy: number }>();
  let box!: HTMLDivElement;
  const start = (e: PointerEvent, from: number) => {
    if (e.button !== 0 || props.items.length < 2) return;
    e.preventDefault();
    const y0 = e.clientY;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const last = props.items.length - 1;
    const h = props.rowHeight;
    const move = (m: PointerEvent) => {
      const dy = Math.max(-from * h, Math.min((last - from) * h, m.clientY - y0));
      setDrag({ from, dy, to: Math.round((from * h + dy) / h) });
    };
    const end = (m: PointerEvent) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      const d = drag();
      setDrag();
      if (m.type === "pointerup" && d && d.to !== d.from) props.onMove(d.from, d.to);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  };
  const key = (e: KeyboardEvent, from: number) => {
    const to = e.key === "ArrowUp" ? from - 1 : e.key === "ArrowDown" ? from + 1 : -1;
    if (to < 0 || to >= props.items.length) return;
    e.preventDefault();
    const id = props.items[from]!.id;
    props.onMove(from, to);
    // The row moved; the focus goes with it.
    requestAnimationFrame(() => box.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"] [data-grip]`)?.focus());
  };
  const shift = (i: number) => {
    const d = drag();
    if (!d) return undefined;
    if (i === d.from) return `translateY(${d.dy}px)`;
    if (d.from < i && i <= d.to) return `translateY(${-props.rowHeight}px)`;
    if (d.to <= i && i < d.from) return `translateY(${props.rowHeight}px)`;
    return "translateY(0)";
  };
  return (
    <div ref={box} class="tl-reorder" role="list" aria-label={props.label} data-dragging={drag() ? "" : undefined}>
      <For each={props.items}>
        {(it, i) => (
          <div role="listitem" data-row={it.id} data-drag={drag()?.from === i() ? "" : undefined} style={{ height: `${props.rowHeight}px`, transform: shift(i()) }}>
            {props.children(it, i, { onPointerDown: (e) => start(e, i()), onKeyDown: (e) => key(e, i()) })}
          </div>
        )}
      </For>
    </div>
  );
}
