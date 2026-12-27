// Shade square, rainbow and code of one colour, plus swatches.
import { createEffect, createSignal, For, on, Show } from "solid-js";
import { t } from "../../../lib/i18n";
import { TextField } from "../../../ui/kit";
import { fromHex, fromHsv, toHex, toHsv } from "./pixels";

export function Colours(props: { value: string; onChange: (hex: string) => void; picture: string[]; recent: string[] }) {
  const [hsv, setHsv] = createSignal(toHsv(fromHex(props.value)));
  // Greys have no hue and black has no shade: keep what the sliders said unless the colour came from elsewhere.
  createEffect(on(() => props.value, (v) => v !== toHex(fromHsv(...hsv())) && setHsv(toHsv(fromHex(v)))));
  const put = (h: number, s: number, v: number) => {
    setHsv([h, s, v]);
    props.onChange(toHex(fromHsv(h, s, v)));
  };
  const limit = (x: number) => Math.min(1, Math.max(0, x));
  /** Pointer and arrow keys for a surface with a value from 0 to 1 along both sides. */
  const surface = (value: () => [number, number], set: (x: number, y: number) => void) => {
    const point = (e: PointerEvent & { currentTarget: HTMLElement }) => {
      const r = e.currentTarget.getBoundingClientRect();
      set(limit((e.clientX - r.left) / r.width), limit((e.clientY - r.top) / r.height));
    };
    return {
      role: "slider" as const,
      tabindex: 0,
      onPointerDown: (e: PointerEvent & { currentTarget: HTMLElement }) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        point(e);
      },
      onPointerMove: (e: PointerEvent & { currentTarget: HTMLElement }) => void (e.buttons && point(e)),
      onKeyDown: (e: KeyboardEvent) => {
        const d = { ArrowLeft: [-0.03, 0], ArrowRight: [0.03, 0], ArrowUp: [0, -0.03], ArrowDown: [0, 0.03] }[e.key];
        if (!d) return;
        e.preventDefault();
        e.stopPropagation();
        set(limit(value()[0] + d[0]!), limit(value()[1] + d[1]!));
      },
    };
  };
  const Swatches = (p: { title: string; list: string[] }) => (
    <Show when={p.list.length}>
      <div class="tx-swatches">
        <span>{p.title}</span>
        <div>
          <For each={p.list}>
            {(c) => <button type="button" style={{ background: c }} aria-label={c} aria-pressed={c === props.value} title={c} onClick={() => props.onChange(c)} />}
          </For>
        </div>
      </div>
    </Show>
  );
  return (
    <div class="tx-colours">
      <div
        class="tx-shades"
        aria-label={t("tools.tex.shade")}
        aria-valuenow={Math.round(hsv()[2] * 100)}
        aria-valuetext={props.value}
        style={{ "--hue": `hsl(${hsv()[0]} 100% 50%)` }}
        {...surface(
          () => [hsv()[1], 1 - hsv()[2]],
          (x, y) => put(hsv()[0], x, 1 - y),
        )}
      >
        <i style={{ left: `${hsv()[1] * 100}%`, top: `${(1 - hsv()[2]) * 100}%`, background: props.value }} />
      </div>
      <div
        class="tx-rainbow"
        aria-label={t("tools.tex.hue")}
        aria-valuemin={0}
        aria-valuemax={359}
        aria-valuenow={Math.round(hsv()[0])}
        {...surface(
          () => [hsv()[0] / 359, 0],
          (x) => put(x * 359, hsv()[1], hsv()[2]),
        )}
      >
        <i style={{ left: `${(hsv()[0] / 359) * 100}%`, background: `hsl(${hsv()[0]} 100% 50%)` }} />
      </div>
      <TextField
        size="s"
        value={props.value}
        aria-label={t("tools.tex.code")}
        maxLength={7}
        onInput={(v) => /^#[0-9a-f]{6}$/i.test(v) && props.onChange(v.toLowerCase())}
        end={<span class="tx-dot" style={{ background: props.value }} />}
      />
      <Swatches title={t("tools.tex.coloursHere")} list={props.picture} />
      <Swatches title={t("tools.tex.coloursRecent")} list={props.recent} />
    </div>
  );
}
