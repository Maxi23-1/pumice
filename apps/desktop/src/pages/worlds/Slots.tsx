// Items in slots, drawn with the pictures of the game that are on this computer.
import { createEffect, createSignal, For, type JSX, on, Show } from "solid-js";
import { assetUrl, call } from "../../api/client";
import type { TextureStatus } from "../../api/types";
import { t } from "../../lib/i18n";
import { runTask, taskFor } from "../../lib/state";
import { Button, Icon, openMenu, type MenuEntry, Progress, toastError, tooltip } from "../../ui/kit";
import { type Item, shines } from "./items";
import { pretty } from "./shared";
import "./items.css";

/** The world an item lies in, which decides the version and the mods its picture comes from. */
export interface Origin {
  instance?: string;
  version?: string | null;
}

const [known, setKnown] = createSignal<Record<string, TextureStatus>>({});
const asked = new Set<string>();
const keyOf = (o: Origin) => `${o.instance ?? ""}|${o.version ?? ""}`;
async function ask(o: Origin, again = false) {
  const key = keyOf(o);
  if (asked.has(key) && !again) return;
  asked.add(key);
  try {
    const s = await call("textures.status", { instance: o.instance, version: o.version ?? undefined });
    setKnown((k) => ({ ...k, [key]: s }));
  } catch {
    asked.delete(key);
  }
}
/** Where the pictures come from. Undefined until the core answered. */
export function pictures(o: Origin): TextureStatus | undefined {
  void ask(o);
  return known()[keyOf(o)];
}

export function pictureUrl(o: Origin, id: string, look: Record<string, string> = {}, size = 64): string | undefined {
  const s = pictures(o);
  if (!s?.version) return undefined;
  const [ns, path] = id.includes(":") ? id.split(":") : ["minecraft", id];
  const q = new URLSearchParams({ s: String(size), ...(o.instance && { instance: o.instance }), ...(o.version && { version: o.version }), ...look, r: s.revision });
  return assetUrl(`/item-icon/${encodeURIComponent(ns!)}/${path!.split("/").map(encodeURIComponent).join("/")}.png?${q}`);
}

/** The picture of an item. Without one: a quiet box, or what `fallback` says. */
export function ItemPicture(props: { of: Origin; id: string; look?: Record<string, string>; shine?: boolean; size?: number; fallback?: JSX.Element }) {
  const url = () => pictureUrl(props.of, props.id, props.look, props.size);
  const [broken, setBroken] = createSignal(false);
  createEffect(on(url, () => setBroken(false), { defer: true }));
  return (
    <Show when={!broken() && url()} fallback={<Show when={pictures(props.of)}>{props.fallback ?? <Icon name="box" class="it-none" />}</Show>}>
      {(u) => (
        <span class="it-pic">
          <img src={u()} width={32} height={32} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setBroken(true)} />
          <Show when={props.shine}>
            <span class="it-glint" style={{ "mask-image": `url("${u()}")` }}>
              <i style={{ "background-image": `url("${assetUrl("/game-texture/misc/enchanted_glint_item.png")}")` }} />
            </span>
          </Show>
        </span>
      )}
    </Show>
  );
}

const ROMAN = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
export const enchant = (e: { id: string; level: number }) => `${/^\d+s?$/.test(e.id) ? `#${e.id}` : pretty(e.id)} ${ROMAN[e.level] ?? e.level}`.trim();
export const nameOf = (i: Item) => i.title ?? (/^\d+$/.test(i.id) ? t("worlds.oldItem", { id: i.id }) : pretty(i.id));

/** Outlines of what belongs into an empty slot, as the game draws them. */
const SHADES: Record<string, string> = { head: "helmet", chest: "chestplate", legs: "leggings", feet: "boots", offhand: "shield", "103": "helmet", "102": "chestplate", "101": "leggings", "100": "boots", "-106": "shield" };
function Shade(props: { slot: number | string }) {
  const [tried, setTried] = createSignal(0);
  const name = () => SHADES[String(props.slot)];
  const paths = () => [`gui/sprites/container/slot/${name()}.png`, `item/empty_armor_slot_${name()}.png`];
  return (
    <Show when={name() && tried() < 2}>
      <img class="it-shade pixelated" src={assetUrl(`/game-texture/${paths()[tried()]}`)} alt="" onError={() => setTried(tried() + 1)} />
    </Show>
  );
}

export function Slots(props: { of: Origin; items: Item[]; slots: (number | string)[]; picked?: string; onPick?: (i: Item) => void; menu?: (i: Item) => MenuEntry[] }) {
  return (
    <For each={props.slots}>
      {(slot) => {
        const i = () => props.items.find((x) => x.slot === slot);
        return (
          <button
            type="button"
            class="it-slot"
            aria-pressed={!!i() && !!props.picked && props.picked === i()!.path}
            aria-label={i() ? `${nameOf(i()!)} × ${i()!.count}` : t("worlds.emptySlot")}
            disabled={!i()}
            onClick={() => props.onPick?.(i()!)}
            onContextMenu={(e) => i() && props.menu && openMenu(e, props.menu(i()!))}
            ref={(el) => tooltip(el, () => i() && [nameOf(i()!), i()!.enchantments.map(enchant).join(", ")].filter(Boolean).join("\n"))}
          >
            <Show when={i()} fallback={<Shade slot={slot} />}>
              {(x) => (
                <>
                  <ItemPicture of={props.of} id={x().id} look={x().look} shine={shines(x())} />
                  <Show when={x().count > 1}>
                    <span class="it-count num">{x().count}</span>
                  </Show>
                </>
              )}
            </Show>
          </button>
        );
      }}
    </For>
  );
}

export const range = (a: number, b: number) => Array.from({ length: Math.max(0, b - a) }, (_, i) => a + i);

/** One quiet line for people without any game files: get the pictures from Mojang. */
export function PicturesOffer(props: { of: Origin }) {
  const s = () => pictures(props.of);
  const version = () => s()?.offer ?? "";
  const task = () => taskFor(version(), "textures.download");
  const get = async () => {
    try {
      await runTask("textures.download", { version: version() });
      await ask(props.of, true);
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Show when={s() && !s()!.version && s()!.offer}>
      <div class="it-offer">
        <Icon name="image-down" size={18} />
        <span class="grow">{t("worlds.picturesOffer")}</span>
        <Show when={!task()} fallback={<Progress value={task()?.progress} label={t("worlds.picturesGet")} />}>
          <Button size="s" tone="ghost" onClick={get}>
            {t("worlds.picturesGet")}
          </Button>
        </Show>
      </div>
    </Show>
  );
}
