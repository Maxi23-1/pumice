import { type Accessor, createEffect, createSignal, on, onCleanup, untrack } from "solid-js";
import { ApiError, call, type Method, onEvent, type Params, type Result } from "../api/client";
import type { ApiEvent } from "../api/types";

export interface Query<T> {
  /** Last good value. Stays visible while a refresh runs, so pages never flash. */
  (): T | undefined;
  loading: Accessor<boolean>;
  error: Accessor<ApiError | undefined>;
  refetch: () => Promise<void>;
  set: (v: T) => void;
}

interface Options {
  /** Refetch when one of these events arrives. A function can narrow it further. */
  on?: ApiEvent["type"][] | ((e: ApiEvent) => boolean);
  /** Milliseconds to wait before a changed parameter triggers a request. */
  debounce?: number;
  /** Refetch on this interval, only while the window is visible. */
  every?: number;
}

/**
 * Reactive call to the core. `params` may return `undefined` or `false` to pause.
 *
 * Late answers are dropped: only the newest request may set the value.
 */
export function useQuery<M extends Method>(
  method: M,
  params: () => Params<M> | undefined | false | null = () => ({}) as Params<M>,
  opts: Options = {},
): Query<Result<M>> {
  const [value, setValue] = createSignal<Result<M>>();
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal<ApiError>();
  let ticket = 0;
  let newest: Promise<void> = Promise.resolve();
  let timer: ReturnType<typeof setTimeout> | undefined;

  const run = (p: Params<M>) => (newest = ask(p));
  const ask = async (p: Params<M>) => {
    const mine = ++ticket;
    setLoading(true);
    try {
      const v = await (call as (m: M, p: Params<M>) => Promise<Result<M>>)(method, p);
      if (mine !== ticket) return;
      setValue(() => v);
      setError(undefined);
    } catch (e) {
      if (mine !== ticket) return;
      setError(e instanceof ApiError ? e : new ApiError({ code: "internal", message: String(e) }));
    } finally {
      if (mine === ticket) setLoading(false);
    }
  };

  const refetch = async () => {
    const p = untrack(params);
    if (!p) return;
    let mine = run(p);
    await mine;
    // An event may have started a newer request meanwhile. Whoever waits wants its answer.
    while (mine !== newest) await (mine = newest);
  };

  let first = true;
  let last = "";
  createEffect(
    on(params, (p) => {
      clearTimeout(timer);
      if (!p) {
        ticket++;
        setLoading(false);
        return;
      }
      // Signals fire on identity; requests should only repeat when the content changed.
      const key = JSON.stringify(p);
      if (key === last && !first) return;
      last = key;
      if (opts.debounce && !first) timer = setTimeout(() => void run(p), opts.debounce);
      else void run(p);
      first = false;
    }),
  );

  if (opts.on) {
    const match = opts.on;
    let pending: ReturnType<typeof setTimeout> | undefined;
    const off = onEvent((e) => {
      const hit = typeof match === "function" ? match(e) : match.includes(e.type);
      if (!hit) return;
      clearTimeout(pending);
      pending = setTimeout(() => void refetch(), 40);
    });
    onCleanup(() => {
      off();
      clearTimeout(pending);
    });
  }
  if (opts.every) {
    const id = setInterval(() => document.visibilityState === "visible" && void refetch(), opts.every);
    onCleanup(() => clearInterval(id));
  }
  onCleanup(() => {
    ticket++;
    clearTimeout(timer);
  });

  return Object.assign(() => value(), {
    loading,
    error,
    refetch,
    set: (v: Result<M>) => setValue(() => v),
  });
}

export function useEvent(fn: (e: ApiEvent) => void) {
  onCleanup(onEvent(fn));
}

/** `useQuery` for methods whose types are declared where they are used. */
export const useRaw = <T>(method: string, params: () => unknown = () => ({}), opts: Options = {}): Query<T> =>
  (useQuery as unknown as (m: string, p: () => unknown, o: Options) => Query<T>)(method, params, opts);
