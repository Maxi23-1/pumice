// Turns the list of sessions into a year: totals, days, streaks, weeks, habits and favourites.
// Everything is computed here from the same list, so the numbers on the page always add up.
import { createSignal, onCleanup } from "solid-js";
import { call } from "../../api/client";
import type { SessionItem } from "../../api/types";
import { useEvent } from "../../lib/query";

/** A session as the core sends it. The generated types mark every field as optional. */
export type Run = SessionItem & Required<Pick<SessionItem, "session" | "instance" | "startedAt" | "activeSecs" | "modCount" | "contentHash" | "mcVersion" | "loader">>;

const PAGE = 500;
export function useRuns() {
  const [runs, setRuns] = createSignal<Run[]>();
  const [error, setError] = createSignal<unknown>();
  let ticket = 0;
  const load = async () => {
    const mine = ++ticket;
    try {
      const all: Run[] = [];
      for (;;) {
        const page = await call("stats.sessions", { offset: all.length, limit: PAGE });
        if (mine !== ticket) return;
        all.push(...(page.items as Run[]));
        if (!page.items.length || all.length >= page.total) break;
      }
      setRuns(all);
      setError();
    } catch (e) {
      if (mine === ticket) setError(e);
    }
  };
  void load();
  useEvent((e) => e.type === "game" && ["exited", "crashed"].includes(e.state.phase) && void load());
  onCleanup(() => ticket++);
  return { runs, error, reload: load };
}

// ---- days ------------------------------------------------------------------------------------

const two = (n: number) => String(n).padStart(2, "0");
export const dayKey = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
};
/** Noon, so that clock changes never move it to another day. */
export const dayTime = (key: string) => new Date(`${key}T12:00:00`).getTime();
const nextDay = (key: string) => dayKey(dayTime(key) + 86_400_000);
/** Monday is 0. */
export const weekday = (ms: number) => (new Date(ms).getDay() + 6) % 7;

/** Cut a session at every full hour. */
export function* hoursOf(run: Pick<Run, "startedAt" | "activeSecs">): Generator<{ at: number; secs: number }> {
  let at = run.startedAt;
  const end = at + run.activeSecs * 1000;
  while (at < end) {
    const full = new Date(at);
    full.setMinutes(60, 0, 0);
    const stop = Math.min(end, full.getTime());
    yield { at, secs: (stop - at) / 1000 };
    at = stop;
  }
}

export interface Rank {
  id: string;
  secs: number;
  count: number;
  /** Instance where most of the time was spent, for worlds and servers. */
  instance: string;
}
export interface Span {
  days: number;
  from: string;
  to: string;
}
export interface Year {
  year: number;
  secs: number;
  sessions: number;
  crashes: number;
  /** Seconds by day, only for days with play time. */
  days: Map<string, number>;
  /** Seconds by week of the calendar, first column first. */
  weeks: number[];
  /** Column of today, or undefined when the year is over. */
  now?: number;
  busiest?: { day: string; secs: number };
  month?: { month: number; secs: number };
  streak?: Span;
  hours: number[];
  weekdays: number[];
  instances: Rank[];
  worlds: Rank[];
  servers: Rank[];
  longest?: Run;
}

export const yearsOf = (runs: Run[]) => [...new Set(runs.map((r) => new Date(r.startedAt).getFullYear()))].sort((a, b) => b - a);

/** Column of the calendar in which a day of the year stands. */
export const weekOf = (key: string) => {
  const first = dayTime(`${key.slice(0, 4)}-01-01`);
  return Math.floor((Math.round((dayTime(key) - first) / 86_400_000) + weekday(first)) / 7);
};

export function yearOf(runs: Run[], year: number, today = Date.now()): Year {
  const own = runs.filter((r) => new Date(r.startedAt).getFullYear() === year);
  const days = new Map<string, number>();
  const weeks = Array<number>(weekOf(`${year}-12-31`) + 1).fill(0);
  const months = Array<number>(12).fill(0);
  const hours = Array<number>(24).fill(0);
  const weekdays = Array<number>(7).fill(0);
  let secs = 0;
  // A session on New Year's Eve counts for both years, each with its own part.
  for (const r of runs)
    for (const h of hoursOf(r)) {
      const d = new Date(h.at);
      if (d.getFullYear() !== year) continue;
      const key = dayKey(h.at);
      days.set(key, (days.get(key) ?? 0) + h.secs);
      weeks[weekOf(key)]! += h.secs;
      months[d.getMonth()]! += h.secs;
      hours[d.getHours()]! += h.secs;
      weekdays[weekday(h.at)]! += h.secs;
      secs += h.secs;
    }
  const best = months.indexOf(Math.max(...months));
  const visits = (kind: string) =>
    own.flatMap((r) =>
      r.visits.filter((v) => v.kind === kind).map((v) => ({ id: v.name, instance: r.instance, secs: Math.max(0, ((v.endedAt ?? r.endedAt ?? v.startedAt) - v.startedAt) / 1000) })),
    );
  return {
    year,
    secs,
    sessions: own.length,
    crashes: own.filter((r) => r.crashed).length,
    days,
    weeks,
    now: new Date(today).getFullYear() === year ? weekOf(dayKey(today)) : undefined,
    busiest: [...days].reduce<Year["busiest"]>((a, [day, s]) => (a && a.secs >= s ? a : { day, secs: s }), undefined),
    month: months[best] ? { month: best, secs: months[best]! } : undefined,
    streak: streaks(days.keys())[0],
    hours,
    weekdays,
    instances: rank(own.map((r) => ({ id: r.instance, instance: r.instance, secs: r.activeSecs }))),
    worlds: rank(visits("world")),
    servers: rank(visits("server")),
    longest: own.reduce<Run | undefined>((a, r) => (a && a.activeSecs >= r.activeSecs ? a : r), undefined),
  };
}

function rank(list: { id: string; instance: string; secs: number }[]): Rank[] {
  const by = new Map<string, { secs: number; count: number; at: Map<string, number> }>();
  for (const x of list) {
    const e = by.get(x.id) ?? { secs: 0, count: 0, at: new Map() };
    e.secs += x.secs;
    e.count++;
    e.at.set(x.instance, (e.at.get(x.instance) ?? 0) + x.secs);
    by.set(x.id, e);
  }
  return [...by]
    .map(([id, e]) => ({ id, secs: e.secs, count: e.count, instance: [...e.at].sort((a, b) => b[1] - a[1])[0]![0] }))
    .sort((a, b) => b.secs - a.secs || a.id.localeCompare(b.id));
}

/** Days in a row, longest first and the newest of equals first. */
export function streaks(keys: Iterable<string>): Span[] {
  const out: Span[] = [];
  for (const k of [...keys].sort()) {
    const last = out[out.length - 1];
    if (last && nextDay(last.to) === k) {
      last.to = k;
      last.days++;
    } else out.push({ days: 1, from: k, to: k });
  }
  return out.reverse().sort((a, b) => b.days - a.days);
}

/** The streak that is still alive: it ends today or yesterday. */
export function currentStreak(runs: Run[], today = Date.now()): number {
  const days = new Set(runs.flatMap((r) => [...hoursOf(r)].map((h) => dayKey(h.at))));
  let at = dayKey(today);
  if (!days.has(at)) at = dayKey(dayTime(at) - 86_400_000);
  let n = 0;
  for (; days.has(at); at = dayKey(dayTime(at) - 86_400_000)) n++;
  return n;
}

/** Part of the day in which most of the time was played. */
export function favouriteTime(hours: number[]): "morning" | "afternoon" | "evening" | "night" {
  const sum = (from: number, to: number) => hours.slice(from, to).reduce((a, b) => a + b, 0);
  const parts = { morning: sum(5, 12), afternoon: sum(12, 18), evening: sum(18, 23), night: sum(23, 24) + sum(0, 5) };
  return (Object.keys(parts) as (keyof typeof parts)[]).reduce((a, b) => (parts[b] > parts[a] ? b : a));
}

export const median = (v: number[]) => {
  const s = [...v].sort((a, b) => a - b);
  const m = s.length >> 1;
  return s.length ? (s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2) : 0;
};
