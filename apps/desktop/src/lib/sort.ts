// Reorder rows by dragging, with pointer events. The app turns the drag and drop of HTML off,
// because files dropped from the desktop need it.

export interface DragSort {
  /** The row moves while the pointer does: `to` is its new place. */
  move: (from: number, to: number) => void;
  /** True when a drag begins, false when it ends. */
  drag: (on: boolean) => void;
  disabled?: () => boolean;
}

/** Give the result to `onPointerDown` of each row. All rows must be children of one element. */
export const dragSort = (o: DragSort) => (e: PointerEvent & { currentTarget: HTMLElement }) => {
  if (e.button || o.disabled?.() || (e.target as Element).closest("button, input, a, label, [role=switch]")) return;
  const row = e.currentTarget;
  const list = row.parentElement!;
  const y = e.clientY;
  let on = false;
  const move = (e: PointerEvent) => {
    // A click with a shaky hand is still a click.
    if (!on && Math.abs(e.clientY - y) < 4) return;
    if (!on) o.drag((on = true));
    const rows = [...list.children];
    const from = rows.indexOf(row);
    const below = rows.findIndex((r) => e.clientY < r.getBoundingClientRect().bottom);
    const to = below < 0 ? rows.length - 1 : below;
    if (from < 0 || to === from) return;
    // Past the middle only, or rows of different heights would swap back and forth.
    const box = rows[to]!.getBoundingClientRect();
    const middle = box.top + box.height / 2;
    if (to > from ? e.clientY > middle : e.clientY < middle) o.move(from, to);
  };
  const end = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", end);
    if (on) o.drag(false);
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", end);
  addEventListener("pointercancel", end);
};
