import { createMemo, createSignal, For, Show } from "solid-js";
import { ApiError, assetUrl, call } from "../../api/client";
import type { Motd, ServerStatus } from "../../api/types";
import { t } from "../../lib/i18n";
import { errorText, Icon, tooltip } from "../../ui/kit";
import { compareVersions, pool } from "../worlds/shared";

/** The part of an address that may be shown. What follows `?` can be private. */
export const publicAddress = (a: string) => a.split("?")[0]!;

// ---- live status -----------------------------------------------------------------------------
// One ping per address, shared by every list, and repeated only when somebody asks or comes back later.

const FRESH = 90_000;
const [live, setLive] = createSignal<Record<string, { at: number; status?: ServerStatus }>>({});
const pings = pool(8);

export const statusOf = (address: string) => live()[address]?.status;
export const isPinging = (address: string) => !!live()[address] && !live()[address]!.at;

export function ping(address: string, force = false) {
  const known = live()[address];
  if (known && (!known.at || (!force && Date.now() - known.at < FRESH))) return;
  setLive((m) => ({ ...m, [address]: { at: 0, status: known?.status } }));
  pings.add(async () => {
    const status = await call("servers.pingMany", { addresses: [address] }).then(
      (r) => r[0],
      () => undefined,
    );
    setLive((m) => ({ ...m, [address]: { at: Date.now(), status } }));
  });
}

// ---- which versions a server takes -----------------------------------------------------------

/** People write "1.26.4" for 26.4. */
const release = (s: string) => s.replace(/^1\.(\d\d)\b/, (whole, n: string) => (+n >= 26 ? n : whole)).replace(/\.x$/i, "");

/**
 * Servers describe their versions in free text: "Paper 1.21.4", "Velocity 1.7.2-26.3", "1.20.x-26.x".
 * A range is trusted; a single other version only means "maybe", because many servers accept more than they say.
 */
export function accepts(text: string | null | undefined, versions: string[] | undefined, mc: string): "yes" | "maybe" | "no" {
  if (versions?.length) {
    if (versions.includes(mc)) return "yes";
    if (!text) return "no";
  }
  const plain = (text ?? "").replace(/§./g, "");
  const v = String.raw`\d+(?:\.\d+)+(?:\.x)?|\d\d\.x`;
  const range = plain.match(new RegExp(`(${v})\\s*(?:-|–|to)\\s*(${v})`, "i"));
  if (range) {
    const low = compareVersions(mc, release(range[1]!));
    const topText = release(range[2]!);
    const high = compareVersions(mc, topText);
    if (low === undefined || high === undefined) return "maybe";
    return low >= 0 && (high <= 0 || mc.startsWith(`${topText}.`)) ? "yes" : "no";
  }
  const listed = (plain.match(new RegExp(v, "gi")) ?? []).map(release);
  return listed.some((x) => x === mc || (x.split(".").length < 3 && mc.startsWith(`${x}.`) && /\.x/i.test(plain))) ? "yes" : "maybe";
}

// ---- pieces ----------------------------------------------------------------------------------

export function ServerIcon(props: { src?: string | null; size: number }) {
  const [bad, setBad] = createSignal<string>();
  return (
    <span class="tile-icon sv-icon" style={{ width: `${props.size}px`, height: `${props.size}px` }}>
      <Show when={props.src && props.src !== bad()} fallback={<Icon name="server" size={props.size * 0.42} />}>
        <img class="pixelated" src={props.src!.startsWith("data:") ? props.src! : assetUrl(props.src!)} width={props.size} height={props.size} alt="" loading="lazy" decoding="async" onError={() => setBad(props.src!)} />
      </Show>
    </span>
  );
}

/** The message of a server with its colours. Text only: nothing in it is ever treated as markup. */
export function MotdView(props: { motd: Motd }) {
  const lines = createMemo(() => {
    const out: Motd["spans"][] = [[]];
    for (const s of props.motd.spans)
      s.text.split("\n").forEach((text, i) => {
        if (i) out.push([]);
        if (text) out[out.length - 1]!.push({ ...s, text });
      });
    return out.slice(0, 2);
  });
  const color = (c: string | null | undefined) => (c && /^#[0-9a-f]{6}$/i.test(c) && c.toLowerCase() !== "#ffffff" ? c : undefined);
  return (
    <div class="sv-motd">
      <For each={lines()}>
        {(line) => (
          <div>
            <For each={line}>
              {(s) => (
                <span
                  style={{
                    color: color(s.color),
                    "font-weight": s.bold ? 700 : undefined,
                    "font-style": s.italic ? "italic" : undefined,
                    "text-decoration": [s.underlined && "underline", s.strikethrough && "line-through"].filter(Boolean).join(" ") || undefined,
                    filter: s.obfuscated ? "blur(2px)" : undefined,
                  }}
                >
                  {s.text}
                </span>
              )}
            </For>
          </div>
        )}
      </For>
    </div>
  );
}

/** Signal bars like in the game. The number is in the tooltip. */
export function Latency(props: { ms?: number | null }) {
  const level = () => (props.ms == null ? 0 : props.ms < 80 ? 4 : props.ms < 160 ? 3 : props.ms < 300 ? 2 : 1);
  return (
    <span class="sv-bars" data-level={level()} role="img" aria-label={t("servers.latency", { ms: props.ms ?? 0 })} ref={(el) => tooltip(el, () => t("servers.latency", { ms: props.ms ?? 0 }))}>
      <For each={[1, 2, 3, 4]}>{(i) => <i data-on={i <= level() ? "" : undefined} />}</For>
    </span>
  );
}

/** Why a ping failed, in words. */
export const pingError = (e: unknown) => errorText(e && typeof e === "object" ? new ApiError(e as never) : e);
