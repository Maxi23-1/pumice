// The justified grid: rows that fill the width, grouped by month and day. Pure arithmetic, so that
// thousands of pictures are placed in a few milliseconds and only the visible ones are drawn.
import type { Screenshot } from "../../api/types";

export interface Cell {
  shot: Screenshot;
  /** Place in the whole list. */
  index: number;
  x: number;
  w: number;
}
export interface Row {
  top: number;
  height: number;
  cells: Cell[];
  /** Days that begin in this row, written above their first picture. */
  days: { at: number; x: number; w: number }[];
}
export interface Section {
  key: string;
  /** A moment of the month, or undefined when the list is not sorted by time. */
  at?: number;
  count: number;
  first: number;
  top: number;
  height: number;
  rows: Row[];
}

export const HEAD = 54;
const DAY = 30;
const GAP = 6;
/** Space between two days that share a row. */
const DAY_GAP = 22;
const BELOW = 22;

const monthKey = (d: Date) => `${d.getFullYear()}-${d.getMonth()}`;

/** Extreme pictures are cropped a little, and files without a known size count as 16:9. */
export const aspect = (s: Pick<Screenshot, "width" | "height">) => (s.width && s.height ? Math.min(3, Math.max(0.6, s.width / s.height)) : 16 / 9);

function groupBy<T>(list: T[], key: (x: T) => string): T[][] {
  const out: T[][] = [];
  let last: string | undefined;
  for (const x of list) {
    const k = key(x);
    if (k !== last) out.push([]);
    out[out.length - 1]!.push(x);
    last = k;
  }
  return out;
}

type Item = { shot: Screenshot; index: number };
const wide = (list: Item[]) => list.reduce((n, x) => n + aspect(x.shot), 0);

/** `height` is what a row aims for; it stretches or shrinks a little to fill the width. */
export function arrange(shots: readonly Screenshot[], width: number, height: number, byTime: boolean): Section[] {
  if (width <= 0) return [];
  const items = shots.map((shot, index) => ({ shot, index }));
  const months = byTime ? groupBy(items, (x) => monthKey(new Date(x.shot.takenAt))) : items.length ? [items] : [];
  let top = 0;
  return months.map((list) => {
    const rows: Row[] = [];
    let y = byTime ? HEAD : 0;

    const put = (groups: Item[][], h: number, titles: boolean) => {
      const row: Row = { top: y + (titles ? DAY : 0), height: h, cells: [], days: [] };
      let x = 0;
      for (const g of groups) {
        const from = x;
        for (const c of g) {
          const w = aspect(c.shot) * h;
          row.cells.push({ ...c, x, w });
          x += w + GAP;
        }
        if (titles) row.days.push({ at: g[0]!.shot.takenAt, x: from, w: x - GAP - from });
        x += DAY_GAP - GAP;
      }
      rows.push(row);
      y = row.top + h;
    };

    /** Pictures of one group in as many full rows as they need. */
    const fill = (group: Item[], titles: boolean) => {
      let line: Item[] = [];
      let first = true;
      const flush = (h: number) => {
        put([line], h, titles && first);
        y += GAP;
        first = false;
        line = [];
      };
      for (const c of group) {
        const without = line.length ? (width - GAP * (line.length - 1)) / wide(line) : Infinity;
        const withIt = (width - GAP * line.length) / (wide(line) + aspect(c.shot));
        // Close the row before this picture when that comes nearer to the wanted height.
        if (withIt < height && without - height < height - withIt) flush(without);
        line.push(c);
        if ((width - GAP * (line.length - 1)) / wide(line) <= height) flush((width - GAP * (line.length - 1)) / wide(line));
      }
      if (line.length) flush(height);
      y += BELOW - GAP;
    };

    if (!byTime) fill(list, false);
    else {
      let shared: Item[][] = [];
      const need = (groups: Item[][], h: number) => groups.reduce((n, g) => n + wide(g) * h + GAP * (g.length - 1), DAY_GAP * (groups.length - 1));
      const flush = () => {
        if (!shared.length) return;
        // A row that is not too empty is stretched until it ends with the others.
        const fixed = need(shared, 0);
        const full = (width - fixed) / shared.reduce((n, g) => n + wide(g), 0);
        put(shared, full < height * 1.5 ? full : height, true);
        y += BELOW;
        shared = [];
      };
      for (const day of groupBy(list, (x) => new Date(x.shot.takenAt).toDateString())) {
        if (need([day], height) > width) {
          flush();
          fill(day, true);
          continue;
        }
        if (shared.length && need([...shared, day], height * 0.8) > width) flush();
        shared.push(day);
      }
      flush();
    }

    const section: Section = {
      key: byTime ? monthKey(new Date(list[0]!.shot.takenAt)) : "all",
      at: byTime ? list[0]!.shot.takenAt : undefined,
      count: list.length,
      first: list[0]!.index,
      top,
      height: y,
      rows,
    };
    top += y;
    return section;
  });
}

/** Items of a list sorted by `top` that touch the span between two heights. */
export function between<T extends { top: number; height: number }>(list: T[], from: number, to: number): T[] {
  let lo = 0;
  let hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (list[mid]!.top + list[mid]!.height < from) lo = mid + 1;
    else hi = mid;
  }
  let end = lo;
  while (end < list.length && list[end]!.top <= to) end++;
  return list.slice(lo, end);
}

/** The picture above or below another one. */
export function neighbour(sections: Section[], index: number, down: boolean): number {
  const rows = sections.flatMap((s) => s.rows);
  const at = rows.findIndex((r) => r.cells.some((c) => c.index === index));
  const cell = rows[at]?.cells.find((c) => c.index === index);
  const next = rows[at + (down ? 1 : -1)];
  if (!cell || !next) return index;
  const middle = cell.x + cell.w / 2;
  return next.cells.reduce((a, b) => (Math.abs(b.x + b.w / 2 - middle) < Math.abs(a.x + a.w / 2 - middle) ? b : a)).index;
}
