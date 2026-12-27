// Covers: block landscapes made by `art/covers.py`, in `public/art/covers`.
import { createMemo } from "solid-js";
import { assetUrl } from "../api/client";
import type { Instance } from "../api/types";
import { defaultBlock, splitIcon } from "./art";

export const COVERS = ["meadow", "lagoon", "sakura", "islands", "castle", "harvest", "autumn", "alpine", "aurora", "village", "canyon", "jungle", "mushrooms", "crystal", "ember", "rift"] as const;
export type CoverName = (typeof COVERS)[number];

/** Icons that clearly belong to a place. The others get one by chance, always the same. */
const PLACE: Record<string, CoverName> = {
  meadow: "meadow",
  petal: "sakura",
  island: "islands",
  frost: "alpine",
  dune: "canyon",
  ember: "ember",
  flame: "ember",
  tide: "lagoon",
  timber: "autumn",
  castle: "castle",
  shield: "castle",
  crown: "castle",
  camp: "village",
  lantern: "village",
  mushroom: "mushrooms",
  gem: "crystal",
  geode: "crystal",
  void: "rift",
  moon: "aurora",
  rocket: "rift",
  potion: "mushrooms",
  bee: "harvest",
  apple: "harvest",
  map: "jungle",
};

const pick = (seed: string) => {
  let h = 5381;
  for (let i = 0; i < seed.length; i++) h = (Math.imul(h, 33) ^ seed.charCodeAt(i)) >>> 0;
  return COVERS[h % COVERS.length]!;
};

export const coverUrl = (name: CoverName, small?: boolean) => `art/covers/${name}${small ? "-s" : ""}.webp`;

/** The scenery that goes with an icon, or with a seed when the icon says nothing. */
export const placeFor = (seed: string, block?: string): CoverName => (block && PLACE[splitIcon(block).icon]) || pick(seed);

export function Landscape(props: { seed: string; block?: string; class?: string; small?: boolean; cover?: CoverName }) {
  const name = createMemo(() => props.cover ?? placeFor(props.seed, props.block));
  return <img src={coverUrl(name(), props.small)} class={`landscape ${props.class ?? ""}`} alt="" decoding="async" draggable={false} />;
}

type Dressed = Pick<Instance, "id" | "look">;
const iconOf = (i: Dressed) => (i.look?.icon?.startsWith("block:") ? i.look.icon.slice(6) : i.look?.icon ? undefined : defaultBlock(i.id));

/** The built-in cover of an instance: the chosen one, or the one that suits its icon. */
export const coverOf = (i: Dressed): CoverName => {
  const chosen = i.look?.banner?.startsWith("art:") ? i.look.banner.slice(4) : "";
  return (COVERS as readonly string[]).includes(chosen) ? (chosen as CoverName) : placeFor(i.id, iconOf(i));
};

/** Cover of an instance: its own picture, a chosen landscape, or a fitting one. */
export function Cover(props: { instance: Dressed; class?: string; small?: boolean }) {
  const src = () => {
    const b = props.instance.look?.banner;
    return b?.startsWith("file:") ? assetUrl(`/instance/${encodeURIComponent(props.instance.id)}/${encodeURIComponent(b.slice(5))}`) : coverUrl(coverOf(props.instance), props.small);
  };
  return <img src={src()} class={`landscape ${props.class ?? ""}`} alt="" decoding="async" loading={props.small ? "lazy" : undefined} draggable={false} />;
}
