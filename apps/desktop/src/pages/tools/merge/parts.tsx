import { createEffect, createSignal, on, Show } from "solid-js";
import { assetUrl } from "../../../api/client";
import { Icon, tooltip } from "../../../ui/kit";
import { type Merge, packName } from "./model";

/** The picture of a pack, with its place in the list. */
export function PackIcon(props: { merge: Merge; source: number; size?: number; badge?: boolean }) {
  const s = () => props.merge.plan()?.sources[props.source];
  return <PackPicture url={s()?.iconUrl} size={props.size} n={props.badge === false ? undefined : props.source + 1} tip={packName(s()?.name ?? "")} />;
}

export function PackPicture(props: { url: string | null | undefined; size?: number; n?: number; tip?: string }) {
  const size = () => props.size ?? 40;
  // Packs without a picture of their own show a box.
  const [broken, setBroken] = createSignal(false);
  createEffect(on(() => props.url, () => setBroken(false), { defer: true }));
  return (
    <span class="mg-pack" style={{ width: `${size()}px`, height: `${size()}px` }} ref={(el) => props.tip && tooltip(el, () => props.tip)}>
      <Show when={!broken() && props.url} fallback={<Icon name="package" size={size() * 0.5} />}>
        {(u) => <img class="pixelated" src={assetUrl(`${u()}${u().includes("?") ? "&" : "?"}size=128`)} alt="" loading="lazy" decoding="async" onError={() => setBroken(true)} />}
      </Show>
      <Show when={props.n}>
        <i class="num">{props.n}</i>
      </Show>
    </span>
  );
}

/** The packs of a project at a glance: their pictures fanned out like cards. */
export const PackFan = (props: { urls: (string | null | undefined)[]; size?: number }) => (
  <span class="mg-fan" style={{ "--s": `${props.size ?? 44}px`, "--n": Math.min(4, Math.max(1, props.urls.length)) }}>
    {(props.urls.length ? props.urls : [undefined]).slice(0, 4).map((u) => (
      <PackPicture url={u} size={props.size ?? 44} />
    ))}
  </span>
);
