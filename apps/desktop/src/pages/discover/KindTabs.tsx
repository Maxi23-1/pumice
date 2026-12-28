// The bar of kinds. Kinds that make no sense for the chosen instance leave it, and the others close the gap.
import { createEffect, createSignal, on, onCleanup } from "solid-js";
import { t } from "../../lib/i18n";
import { type Option, Tabs } from "../../ui/kit";
import { type Kind, KIND_ICON } from "./model";

/** The same object for the same kind, so that a tab that stays is not made again. */
const options = new Map<Kind, Option<Kind>>();
function option(kind: Kind): Option<Kind> {
  let o = options.get(kind);
  if (!o) {
    o = { value: kind, icon: KIND_ICON[kind], get label() { return t(`discover.kind_${kind}`); } };
    options.set(kind, o);
  }
  return o;
}

/** A duration of the theme. It is 0 where people want no movement. */
function lasting(token: string): number {
  const v = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
  return Number.parseFloat(v) * (v.endsWith("ms") ? 1 : 1000) || 0;
}

export function KindTabs(props: { kinds: Kind[]; value: Kind; onChange: (k: Kind) => void }) {
  let box!: HTMLDivElement;
  const [shown, setShown] = createSignal(props.kinds);
  const tabs = () => new Map([...box.querySelectorAll<HTMLElement>("[data-tab]:not([hidden])")].map((x) => [x.dataset.tab as Kind, x]));
  let turn = 0;
  onCleanup(() => turn++);

  createEffect(
    on(
      () => props.kinds,
      async (next) => {
        const mine = ++turn;
        const time = lasting("--p-med");
        const how: KeyframeAnimationOptions = { duration: time, easing: "cubic-bezier(0.2, 0.75, 0.25, 1)" };
        const gone = shown().filter((k) => !next.includes(k));
        if (time && gone.length) {
          const now = tabs();
          const out = gone.flatMap((k) => now.get(k)?.animate({ opacity: [1, 0], transform: ["none", "scale(0.9)"] }, { ...how, fill: "forwards" }) ?? []);
          await Promise.all(out.map((a) => a.finished.catch(() => {})));
          if (mine !== turn) return out.forEach((a) => a.cancel());
        }
        const before = new Map([...tabs()].map(([k, x]) => [k, x.offsetLeft]));
        setShown(next);
        if (!time) return;
        for (const [k, x] of tabs()) {
          const from = before.get(k);
          if (from === undefined) x.animate({ opacity: [0, 1], transform: ["scale(0.9)", "none"] }, how);
          else if (from !== x.offsetLeft) x.animate({ transform: [`translateX(${from - x.offsetLeft}px)`, "none"] }, how);
        }
      },
      { defer: true },
    ),
  );
  return (
    <div ref={box}>
      <Tabs label={t("discover.kinds")} value={props.value} onChange={props.onChange} tabs={shown().map(option)} />
    </div>
  );
}
