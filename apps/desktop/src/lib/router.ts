import { createMemo, createRoot, createSignal } from "solid-js";

// A small router on top of an in-memory stack. The app has no address bar, so all it needs is a
// path, query parameters, and working back and forward buttons.

interface Entry {
  path: string;
  scroll: number;
}

declare global {
  interface Window {
    /** Set by the native side: a page to open, and whether the window is waking from hibernation. */
    __PUMICE__?: { route?: string | null; resume?: boolean; settings?: unknown };
    __PUMICE_GO__?: (path: string) => void;
  }
}

function initialPath(): string {
  if (typeof window === "undefined") return "/";
  const boot = window.__PUMICE__;
  if (boot?.route) return boot.route;
  if (location.hash.startsWith("#/")) return location.hash.slice(1);
  try {
    if (boot?.resume) return localStorage.getItem("pumice.route") ?? "/";
  } catch {
    /* storage can be unavailable */
  }
  return "/";
}
const initial = initialPath();
const [stack, setStack] = createSignal<Entry[]>([{ path: initial, scroll: 0 }]);
const [index, setIndex] = createSignal(0);

export const location_ = createRoot(() => createMemo(() => stack()[index()]!.path));
export const pathname = createRoot(() => createMemo(() => location_().split("?")[0]!));
export const segments = createRoot(() => createMemo(() => pathname().split("/").filter(Boolean).map(decodeURIComponent)));
export const query = createRoot(() => createMemo(() => new URLSearchParams(location_().split("?")[1] ?? "")));
export const canBack = () => index() > 0;
export const canForward = () => index() < stack().length - 1;

export function navigate(path: string, opts: { replace?: boolean } = {}) {
  if (path === location_()) return;
  const at = index();
  if (opts.replace) {
    setStack((s) => s.map((e, i) => (i === at ? { ...e, path } : e)));
  } else {
    setStack((s) => [...s.slice(Math.max(0, at - 49), at + 1), { path, scroll: 0 }]);
    setIndex(stack().length - 1);
  }
  mirror();
}

export function back() {
  if (canBack()) setIndex(index() - 1);
  mirror();
}

export function forward() {
  if (canForward()) setIndex(index() + 1);
  mirror();
}

/** Change query parameters without adding a history entry. `null` removes one. */
export function setQuery(patch: Record<string, string | null>) {
  const q = new URLSearchParams(query());
  for (const [k, v] of Object.entries(patch)) v === null || v === "" ? q.delete(k) : q.set(k, v);
  const s = q.toString();
  navigate(pathname() + (s ? `?${s}` : ""), { replace: true });
}

// Remember the page, for reloads during development and for waking from hibernation.
function mirror() {
  try {
    history.replaceState(null, "", `#${location_()}`);
    localStorage.setItem("pumice.route", location_());
  } catch {
    /* not in a browser */
  }
}

if (typeof window !== "undefined") window.__PUMICE_GO__ = (path) => navigate(path);
