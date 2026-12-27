// Transport. In the app, calls go through Tauri IPC. In a normal browser (development and
// automated UI checks) they go to `pumice serve`, which exposes the same registry over HTTP.
import type { ApiEvent, Methods } from "./types";

export type Method = keyof Methods;
export type Params<M extends Method> = Methods[M]["params"];
export type Result<M extends Method> = Methods[M]["result"];
/** What the background task started by `M` leaves behind. */
export type Yields<M extends Method> = Methods[M] extends { yields: infer Y } ? Y : unknown;

/** Error raised by the core. `code` is stable; `message` is English. */
export class ApiError extends Error {
  code: string;
  hint?: string;
  key?: string;
  details?: unknown;
  constructor(e: { code: string; message: string; hint?: string | null; key?: string | null; details?: unknown }) {
    super(e.message);
    this.code = e.code;
    this.hint = e.hint ?? undefined;
    this.key = e.key ?? undefined;
    this.details = e.details;
  }
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export const inApp = typeof window !== "undefined" && window.__TAURI_INTERNALS__ !== undefined;

const bridge = (() => {
  if (inApp || typeof location === "undefined") return { url: "", token: "" };
  const q = new URLSearchParams(location.search);
  const saved = (k: string) => {
    try {
      const v = q.get(k) ?? sessionStorage.getItem(`pumice.${k}`) ?? "";
      sessionStorage.setItem(`pumice.${k}`, v);
      return v;
    } catch {
      return q.get(k) ?? "";
    }
  };
  return { url: saved("bridge") || "http://127.0.0.1:4777", token: saved("token") };
})();

type Core = typeof import("@tauri-apps/api/core");
let core: Promise<Core> | undefined;
const tauri = () => (core ??= import("@tauri-apps/api/core"));

export async function call<M extends Method>(
  method: M,
  ...args: Record<string, never> extends Params<M> ? [params?: Params<M>] : [params: Params<M>]
): Promise<Result<M>> {
  return callRaw(method, args[0] ?? {}) as Promise<Result<M>>;
}

/** Untyped variant for methods chosen at run time (fix buttons, plugins, the command palette). */
export async function callRaw(method: string, params: unknown = {}): Promise<unknown> {
  if (inApp) {
    const { invoke } = await tauri();
    try {
      return await invoke("rpc", { method, params: params ?? {} });
    } catch (e) {
      throw toError(e);
    }
  }
  const r = await fetch(`${bridge.url}/rpc/${method}`, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${bridge.token}` },
    body: JSON.stringify(params ?? {}),
  }).catch((e) => {
    throw new ApiError({ code: "network", message: `The development bridge is not running: ${e}` });
  });
  const body = await r.json();
  if (!r.ok) throw new ApiError(body);
  return body;
}

function toError(e: unknown): ApiError {
  if (e && typeof e === "object" && "code" in e && "message" in e) return new ApiError(e as never);
  if (typeof e === "string") {
    try {
      return new ApiError(JSON.parse(e));
    } catch {
      /* plain text */
    }
  }
  return new ApiError({ code: "internal", message: String(e) });
}

type Listener = (e: ApiEvent) => void;
const listeners = new Set<Listener>();
let started = false;

/** Subscribe to core events. Returns the unsubscribe function. */
export function onEvent(fn: Listener): () => void {
  listeners.add(fn);
  if (!started) {
    started = true;
    void start();
  }
  return () => listeners.delete(fn);
}

const dispatch = (e: ApiEvent) => listeners.forEach((l) => l(e));

async function start() {
  if (inApp) {
    const { invoke, Channel } = await tauri();
    // The core batches events into one message per frame; see src-tauri/src/events.rs.
    const channel = new Channel<ApiEvent[]>();
    channel.onmessage = (batch) => batch.forEach(dispatch);
    await invoke("subscribe", { channel });
  } else {
    const es = new EventSource(`${bridge.url}/events?token=${encodeURIComponent(bridge.token)}`);
    es.onmessage = (m) => dispatch(JSON.parse(m.data));
  }
}

const windowsScheme = typeof navigator !== "undefined" && /Windows|Android/.test(navigator.userAgent);

/** Address of a binary resource of the core, such as `/screenshot/abc.png?w=320`. */
export function assetUrl(path: string): string {
  const p = path.startsWith("/") ? path : `/${path}`;
  if (!inApp) return `${bridge.url}/asset${p}${p.includes("?") ? "&" : "?"}token=${encodeURIComponent(bridge.token)}`;
  return windowsScheme ? `http://pumice-asset.localhost${p}` : `pumice-asset://localhost${p}`;
}

/** Images on the web are fetched, cached and resized by the core; the webview has no network. */
export function remoteImage(url: string | null | undefined, width?: number): string | undefined {
  if (!url) return undefined;
  return assetUrl(`/remote-icon?u=${encodeURIComponent(url)}${width ? `&w=${width}` : ""}`);
}
