// Small pieces shared by the worlds and servers pages.
import { createSignal, type JSX, onCleanup, Show } from "solid-js";
import { render } from "solid-js/web";
import { assetUrl, call } from "../../api/client";
import type { Difficulty, GameMode, WorldInfo } from "../../api/types";
import { t } from "../../lib/i18n";
import { onEvent } from "../../api/client";
import { Icon } from "../../ui/kit";

export const worldPath = (w: Pick<WorldInfo, "instance" | "folder">, tab = "") =>
  `/worlds/${encodeURIComponent(w.instance)}/${encodeURIComponent(w.folder)}${tab ? `/${tab}` : ""}`;

export const MODES: GameMode[] = ["survival", "creative", "adventure", "spectator"];
export const DIFFICULTIES: Difficulty[] = ["peaceful", "easy", "normal", "hard"];

/** `minecraft:the_nether` to "The Nether", `aether:the_aether` to "The Aether". */
export function pretty(id: string): string {
  const name = id.slice(id.indexOf(":") + 1).split("/").pop()!;
  return name.replace(/[_.-]+/g, " ").replace(/(^|\s)\p{L}/gu, (c) => c.toUpperCase());
}
export function dimensionName(id: string | null | undefined): string {
  if (!id || id === "minecraft:overworld") return t("worlds.dim_overworld");
  if (id === "minecraft:the_nether") return t("worlds.dim_nether");
  if (id === "minecraft:the_end") return t("worlds.dim_end");
  return pretty(id);
}

/** Open a dialog from anywhere, without a host component. `body` receives the function that closes it. */
export function openDialog(body: (close: () => void) => JSX.Element) {
  const host = document.createElement("div");
  document.body.append(host);
  const dispose = render(
    () => body(() => queueMicrotask(() => (dispose(), host.remove()))),
    host,
  );
}

/** Run at most `n` jobs at once. Jobs whose turn comes after `stop()` never start. */
export function pool(n: number) {
  let busy = 0;
  let queue: (() => Promise<unknown>)[] = [];
  let stopped = false;
  const next = () => {
    while (!stopped && busy < n && queue.length) {
      busy++;
      void queue.shift()!()
        .catch(() => {})
        .finally(() => (busy--, next()));
    }
  };
  return {
    add: (job: () => Promise<unknown>) => (queue.push(job), next()),
    clear: () => void (queue = []),
    stop: () => ((stopped = true), (queue = [])),
  };
}

export function WorldIcon(props: { world: Pick<WorldInfo, "icon">; size: number }) {
  const [bad, setBad] = createSignal(false);
  return (
    <span class="tile-icon wl-icon" style={{ width: `${props.size}px`, height: `${props.size}px` }}>
      <Show when={props.world.icon && !bad()} fallback={<Icon name="globe" size={props.size * 0.45} />}>
        <img class="pixelated" src={assetUrl(props.world.icon!)} width={props.size} height={props.size} alt="" loading="lazy" decoding="async" onError={() => setBad(true)} />
      </Show>
    </span>
  );
}

// ---- sizes -----------------------------------------------------------------------------------
// Measuring a world walks all its files, so it happens once per world, a few at a time, and only
// for worlds that are on screen.

const [sizes, setSizes] = createSignal<Record<string, number>>({});
const asked = new Set<string>();
const sizePool = pool(3);
const keyOf = (w: Pick<WorldInfo, "instance" | "folder">) => `${w.instance}/${w.folder}`;
let watching = false;

export const sizeOf = (w: Pick<WorldInfo, "instance" | "folder">): number | undefined => sizes()[keyOf(w)];
export function measure(w: Pick<WorldInfo, "instance" | "folder">) {
  if (!watching) {
    watching = true;
    onEvent((e) => {
      if (e.type === "worldsChanged") for (const k of asked) if (k.startsWith(`${e.instance}/`)) asked.delete(k);
    });
  }
  const k = keyOf(w);
  if (asked.has(k)) return;
  asked.add(k);
  sizePool.add(async () => {
    const { bytes } = await call("worlds.size", { instance: w.instance, world: w.folder });
    setSizes((s) => ({ ...s, [k]: bytes }));
  });
}

/** `ref={(el) => onVisible(el, fn)}`: call once, when the element first comes near the screen. */
export function onVisible(el: Element, fn: () => void) {
  const io = new IntersectionObserver(
    ([e]) => {
      if (!e!.isIntersecting) return;
      io.disconnect();
      fn();
    },
    { rootMargin: "200px" },
  );
  io.observe(el);
  onCleanup(() => io.disconnect());
}

/** Compare release numbers such as `1.21.4` and `26.1`. Undefined when either is a snapshot or unknown. */
export function compareVersions(a: string | null | undefined, b: string | null | undefined): number | undefined {
  const nums = (s: string | null | undefined) => (s && /^\d+(\.\d+)*$/.test(s) ? s.split(".").map(Number) : undefined);
  const [x, y] = [nums(a), nums(b)];
  if (!x || !y) return undefined;
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d) return Math.sign(d);
  }
  return 0;
}

/** World names may hold the old colour codes of the game. */
export const cleanName = (s: string) => s.replace(/§./g, "");
