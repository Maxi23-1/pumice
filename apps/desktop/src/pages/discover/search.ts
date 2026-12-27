// A search that stays alive while people look at projects and come back.
//
// Every catalogue is asked on its own, so that a slow one never holds back the others. The answers are
// merged here with the same rules the core uses: by turns, or by the sort order when the values compare,
// with the same project on two sites shown once.
import { type Accessor, createSignal } from "solid-js";
import { ApiError, call } from "../../api/client";
import type { ProviderReport, SearchHit, SearchParams } from "../../api/types";
import type { Sort } from "./model";
import { compare, squash } from "./twins";

interface Lane {
  provider: string;
  all: SearchHit[];
  /** Next one to show. */
  at: number;
  cursor?: string | null;
  busy: boolean;
  first: boolean;
  /** The last page did not arrive. It is asked for again only when somebody says so. */
  broken: boolean;
}

export interface Report extends Partial<ProviderReport> {
  provider: string;
  busy: boolean;
}

export interface Session {
  hits: Accessor<SearchHit[]>;
  reports: Accessor<Report[]>;
  busy: Accessor<boolean>;
  /** Every catalogue has given all it had. */
  done: Accessor<boolean>;
  /** Several pages gave nothing that passes the filters checked here. */
  paused: Accessor<boolean>;
  more: (insist?: boolean) => void;
  retry: () => void;
  /** Once somebody is reading, a late answer goes below instead of moving things around. */
  touched: boolean;
}

const PAGE = 30;
const TRIES = 4;

/** One entry for a project that is on two sites. */
const joined = (o: SearchHit, h: SearchHit): SearchHit => ({
  ...o,
  alsoOn: [...o.alsoOn, { provider: h.provider, projectId: h.projectId, slug: h.slug, url: h.url, downloads: h.downloads }],
});

function create(params: SearchParams, providers: string[]): Session {
  const sort = (params.sort ?? "relevance") as Sort;
  const text = squash(params.query ?? "");
  const value = (h: SearchHit) => (sort === "downloads" ? h.downloads : sort === "newest" ? h.createdAt : h.updatedAt);
  const comparable = sort === "downloads" || sort === "newest" || sort === "updated";

  const lanes: Lane[] = providers.map((provider) => ({ provider, all: [], at: 0, busy: false, first: true, broken: false }));
  let out: SearchHit[] = [];
  let turn = 0;
  let target = PAGE;
  let tries = 0;
  const [hits, setHits] = createSignal<SearchHit[]>([]);
  const [reports, setReports] = createSignal<Report[]>(providers.map((provider) => ({ provider, busy: true })));
  const [busy, setBusy] = createSignal(true);
  const [done, setDone] = createSignal(false);
  const [paused, setPaused] = createSignal(false);

  // Same name, different author: lists do not tell where the code lives, and that decides it.
  const id = (h: { provider: string; projectId: string }) => `${h.provider}:${h.projectId}`;
  const code = new Map<string, string | null>();
  let unsure: [SearchHit, SearchHit][] = [];
  const known = (h: SearchHit): SearchHit => ({ ...h, sourceUrl: h.sourceUrl ?? code.get(id(h)) ?? null });
  const twins = (o: SearchHit, h: SearchHit) => (o.alsoOn.some((x) => x.provider === h.provider) ? "different" : compare(known(o), known(h)));

  async function settle() {
    const pairs = unsure;
    unsure = [];
    const ask = new Map<string, Set<string>>();
    for (const h of pairs.flat()) if (!h.sourceUrl && !code.has(id(h))) ask.set(h.provider, (ask.get(h.provider) ?? new Set()).add(h.projectId));
    if (!ask.size) return;
    for (const [provider, ids] of ask) for (const p of ids) code.set(`${provider}:${p}`, null);
    await Promise.all(
      [...ask].map(async ([provider, ids]) => {
        // Without an answer they simply stay two entries.
        const cards = await call("content.cards", { provider, projectIds: [...ids] }).catch(() => []);
        for (const c of cards) code.set(id(c), c.sourceUrl ?? null);
      }),
    );
    const before = out.length;
    for (const [a, b] of pairs) {
      const [x, y] = [a, b].map((h) => out.findIndex((o) => id(o) === id(h))) as [number, number];
      if (x < 0 || y < 0 || twins(out[x]!, out[y]!) !== "same") continue;
      out[x] = joined(out[x]!, out[y]!);
      out.splice(y, 1);
    }
    if (out.length < before) setHits([...out]);
  }

  const hungry = (l: Lane) => l.at >= l.all.length && !!l.cursor && !l.broken;

  /** Move results from the lanes to the list, until one that still has pages runs dry. */
  function pump() {
    while (out.length < target) {
      if (lanes.some((l) => !l.first && hungry(l))) break;
      const live = lanes.filter((l) => l.at < l.all.length);
      if (!live.length) break;
      let lane = live[0]!;
      if (comparable) for (const l of live) lane = value(l.all[l.at]!) > value(lane.all[lane.at]!) ? l : lane;
      else for (let n = 0; n < lanes.length; n++) {
        const l = lanes[(turn + n) % lanes.length]!;
        if (l.at < l.all.length) {
          lane = l;
          turn = lanes.indexOf(l) + 1;
          break;
        }
      }
      const h = lane.all[lane.at++]!;
      if (out.some((o) => o.provider === h.provider && o.projectId === h.projectId)) continue;
      const twin = out.findIndex((o) => twins(o, h) === "same");
      if (twin >= 0) out[twin] = joined(out[twin]!, h);
      else {
        for (const o of out) if (twins(o, h) === "unsure") unsure.push([o, h]);
        out.push(h);
      }
    }
    void settle();
    setHits([...out]);
    setBusy(lanes.some((l) => l.busy));
    setDone(lanes.every((l) => !l.busy && l.at >= l.all.length && (!l.cursor || l.broken)));
  }

  function rebuild() {
    out = [];
    for (const l of lanes) l.at = 0;
    const exact = lanes.findIndex((l) => l.all[0] && text && (squash(l.all[0].title) === text || squash(l.all[0].slug) === text));
    turn = Math.max(0, exact);
    pump();
  }

  const report = (provider: string, patch: Partial<Report>) => setReports((l) => l.map((r) => (r.provider === provider ? { ...r, ...patch } : r)));

  async function fetch(l: Lane) {
    if (l.busy) return;
    l.busy = true;
    setBusy(true);
    report(l.provider, { busy: true });
    try {
      const r = await call("content.search", { ...params, providers: [l.provider], limit: PAGE, cursor: l.cursor ?? null });
      l.all.push(...r.hits);
      l.cursor = r.next;
      const rep = r.providers.find((x) => x.provider === l.provider);
      report(l.provider, { ...rep, error: rep?.error ?? null, busy: false });
    } catch (e) {
      l.broken = true;
      report(l.provider, { busy: false, error: (e instanceof ApiError ? e : { code: "internal", message: String(e) }) as Report["error"] });
    }
    l.busy = false;
    const late = l.first;
    l.first = false;
    const before = out.length;
    if (late && !session.touched) rebuild();
    else pump();
    if (out.length > before) tries = 0;
    fill();
  }

  /** Ask for more pages while the list is shorter than wanted. */
  function fill() {
    if (out.length >= target) return;
    const next = lanes.filter((l) => !l.busy && hungry(l));
    if (!next.length) return;
    if (tries >= TRIES) {
      setPaused(true);
      return;
    }
    tries++;
    for (const l of next) void fetch(l);
  }

  const session: Session = {
    hits,
    reports,
    busy,
    done,
    paused,
    touched: false,
    more(insist) {
      if (done() || (paused() && !insist)) return;
      if (insist) {
        tries = 0;
        setPaused(false);
      }
      if (out.length >= target || insist) target = out.length + PAGE;
      pump();
      fill();
    },
    retry() {
      for (const l of lanes) {
        if (!reports().find((r) => r.provider === l.provider)?.error) continue;
        l.broken = false;
        void fetch(l);
      }
    },
  };
  for (const l of lanes) void fetch(l);
  if (!lanes.length) {
    setBusy(false);
    setDone(true);
  }
  return session;
}

const KEEP_FOR = 10 * 60_000;
const cache = new Map<string, { at: number; session: Session }>();

export function search(params: SearchParams, providers: string[]): Session {
  const key = JSON.stringify([params, providers]);
  const hit = cache.get(key);
  const fresh = hit && Date.now() - hit.at < KEEP_FOR && !hit.session.reports().some((r) => r.error);
  const session = fresh ? hit.session : create(params, providers);
  cache.delete(key);
  cache.set(key, { at: fresh ? hit.at : Date.now(), session });
  // Oldest first in the map.
  for (const k of cache.keys()) {
    if (cache.size <= 40) break;
    cache.delete(k);
  }
  return session;
}
