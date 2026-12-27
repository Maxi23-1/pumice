import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { assetUrl, call } from "../../api/client";
import type { GameMode, NbtDocument, NbtEdit, NbtNode, NbtTarget, WorldPlayer } from "../../api/types";
import { ago, t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { instances } from "../../lib/state";
import { Button, Empty, ErrorNote, Icon, type MenuEntry, openMenu, Select, Setting, Skeleton, Slider, TextField, toast, tooltip } from "../../ui/kit";
import { dimensionName, MODES, pretty, worldPath } from "./shared";
import type { TabProps } from "./World";

// ---- reading items out of the tree ------------------------------------------------------------

const child = (n: NbtNode | undefined, name: string) => n?.children?.find((c) => c.name === name);
const number = (n: NbtNode | undefined) => (n ? Number(n.preview.replace(/[bsldf]$/i, "")) : undefined);

interface Item {
  path: string;
  slot: number | string;
  id: string;
  count: number;
  /** Name of the count tag, which changed in 1.20.5. Missing when the item leaves it out because it is 1. */
  countTag?: NbtNode;
  modern: boolean;
  title?: string;
  enchantments: { id: string; level: number }[];
}

/** Item names are text components: JSON until 1.21.4, NBT since then. */
function plainText(n: NbtNode | undefined): string | undefined {
  if (!n) return undefined;
  if (n.kind === "compound") return child(n, "text")?.preview || undefined;
  if (n.kind !== "string") return undefined;
  const flat = (v: unknown): string => (typeof v === "string" ? v : Array.isArray(v) ? v.map(flat).join("") : v && typeof v === "object" ? `${(v as { text?: string }).text ?? ""}${flat((v as { extra?: unknown }).extra ?? "")}` : "");
  try {
    return flat(JSON.parse(n.preview)) || undefined;
  } catch {
    return n.preview.replace(/§./g, "") || undefined;
  }
}

function toItem(n: NbtNode, slot?: string): Item | undefined {
  const id = child(n, "id")?.preview;
  if (!id || id === "minecraft:air") return undefined;
  const [tag, comps] = [child(n, "tag"), child(n, "components")];
  const list = child(tag, "Enchantments") ?? child(tag, "StoredEnchantments");
  const map = child(comps, "minecraft:enchantments") ?? child(comps, "minecraft:stored_enchantments");
  const levels = child(map, "levels") ?? map;
  const countTag = child(n, "count") ?? child(n, "Count");
  return {
    path: n.path,
    slot: slot ?? number(child(n, "Slot")) ?? 0,
    id: id.replace(/s$/, (c) => (/^\d+s$/.test(id) ? "" : c)),
    count: number(countTag) ?? 1,
    countTag,
    modern: !child(n, "Count"),
    title: plainText(child(comps, "minecraft:custom_name") ?? child(child(tag, "display"), "Name")),
    enchantments: [
      ...(list?.children ?? []).map((e) => ({ id: child(e, "id")?.preview ?? "", level: number(child(e, "lvl")) ?? 1 })),
      ...(levels?.children ?? []).filter((e) => e.kind === "int").map((e) => ({ id: e.name!, level: number(e) ?? 1 })),
    ].filter((e) => e.id),
  };
}
const ROMAN = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
const nameOf = (i: Item) => i.title ?? (/^\d+$/.test(i.id) ? t("worlds.oldItem", { id: i.id }) : pretty(i.id));

// Pictures come from the player's own copy of the game, so there are none until a version is installed.
const [pictures, setPictures] = createSignal<boolean>();
let probing = false;
function wantPictures() {
  if (probing || !instances().some((i) => i.state === "ready")) return;
  probing = true;
  const img = new Image();
  img.onload = () => setPictures(true);
  img.onerror = () => setPictures(false);
  img.src = assetUrl("/game-texture/item/diamond.png");
}

const FACES = ["item/#.png", "block/#.png", "block/#_side.png", "block/#_front.png", "block/#_top.png"];
function ItemPicture(props: { id: string }) {
  const [tried, setTried] = createSignal(0);
  createEffect(on(() => props.id, () => setTried(0), { defer: true }));
  const name = () => (props.id.startsWith("minecraft:") ? props.id.slice(10) : undefined);
  const hue = () => [...props.id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const letters = () =>
    pretty(props.id)
      .split(" ")
      .slice(0, 2)
      .map((w) => w[0])
      .join("");
  return (
    <Show when={pictures() && name() && tried() < FACES.length} fallback={<span class="pl-tile" style={{ "--h": hue() }}>{letters()}</span>}>
      <img class="pixelated" src={assetUrl(`/game-texture/${FACES[tried()]!.replace("#", name()!)}`)} width={32} height={32} alt="" loading="lazy" decoding="async" onError={() => setTried(tried() + 1)} />
    </Show>
  );
}

// ---- page -------------------------------------------------------------------------------------

export default function Players(props: TabProps) {
  const list = () => props.details.players;
  const [at, setAt] = createSignal(0);
  const who = () => list()[at()] ?? list()[0];
  const nameOfPlayer = (p: WorldPlayer) => p.name ?? (p.owner ? t("worlds.you") : t("worlds.playerN", { id: p.id?.slice(0, 4) ?? "?" }));
  return (
    <Show when={who()} fallback={<Empty icon="users" title={t("worlds.noPlayers")}>{t("worlds.noPlayersBody")}</Empty>}>
      <div class="pl">
        <Show when={list().length > 1}>
          <div class="pl-list" role="tablist" aria-label={t("worlds.tab_players")}>
            <For each={list()}>
              {(p, i) => (
                <button type="button" role="tab" class="pl-who" aria-selected={who() === p} onClick={() => setAt(i())}>
                  <span class="pl-face">{nameOfPlayer(p).charAt(0).toUpperCase()}</span>
                  <span class="grow">
                    <b class="truncate">{nameOfPlayer(p)}</b>
                    <span class="muted wl-small truncate">{p.owner && p.name ? t("worlds.owner") : p.lastSeen ? ago(p.lastSeen) : ""}</span>
                  </span>
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={`${who()!.id}`} keyed>
          {(_) => <Player {...props} player={who()!} name={nameOfPlayer(who()!)} />}
        </Show>
      </div>
    </Show>
  );
}

function Player(props: TabProps & { player: WorldPlayer; name: string }) {
  wantPictures();
  const p = () => props.player;
  // Until 26.1 the owner lives in level.dat, and that copy wins over the file.
  const home = { instance: props.world.instance, world: props.world.folder };
  const [where, setWhere] = createSignal<{ target: NbtTarget; prefix: string }>();
  const [root, setRoot] = createSignal<NbtDocument>();
  const [bags, setBags] = createSignal<{ inventory: Item[]; ender: Item[] }>();
  const [error, setError] = createSignal<unknown>();
  const load = async () => {
    try {
      const tries = [...(p().owner && !props.details.newLayout ? [{ target: home, prefix: "Data.Player" }] : []), ...(p().id ? [{ target: { ...home, player: p().id }, prefix: "" }] : [])];
      let found: NbtDocument | undefined;
      let from = tries[0]!;
      for (const x of tries) {
        try {
          found = await call("nbt.read", { ...x.target, at: x.prefix, depth: 1 });
          from = x;
          break;
        } catch (e) {
          if (x === tries.at(-1)) throw e;
        }
      }
      const has = (n: string) => found!.root.children?.some((c) => c.name === n && c.count);
      const read = async (n: string) => (has(n) ? ((await call("nbt.read", { ...from.target, at: `${from.prefix}${from.prefix ? "." : ""}${n}`, depth: 5, limit: 120 })).root.children ?? []) : []);
      const [inventory, ender, worn] = await Promise.all([read("Inventory"), read("EnderItems"), read("equipment")]);
      setWhere(from);
      setBags({
        inventory: [...inventory.map((n) => toItem(n)), ...worn.map((n) => toItem(n, n.name!))].filter((i): i is Item => !!i),
        ender: ender.map((n) => toItem(n)).filter((i): i is Item => !!i),
      });
      setRoot(found);
      setError();
    } catch (e) {
      setError(e);
    }
  };
  createEffect(on(() => props.details, () => void load()));

  const field = (n: string) => root()?.root.children?.find((c) => c.name === n);
  const path = (n: string) => `${where()!.prefix}${where()!.prefix ? "." : ""}${n}`;
  const apply = async (edits: NbtEdit[]) => {
    const target = where()!.target;
    const r = await call("nbt.apply", { ...target, edits });
    if (!r.changed) return;
    await props.refresh();
    toast({
      tone: "ok",
      title: t("worlds.playerSaved", { name: props.name }),
      action: {
        label: t("common.undo"),
        run: async () => {
          await call("nbt.undo", target);
          await props.refresh();
        },
      },
    });
  };
  const set = (n: string, type: "int" | "float", value: number) => apply([{ op: "set", path: path(n), value: { type, value } }]);
  const dimEdit = (id: string): NbtEdit | undefined => {
    const now = field("Dimension");
    if (!now) return undefined;
    // Before 1.16 dimensions were numbers.
    if (now.kind === "int") return { op: "set", path: path("Dimension"), value: { type: "int", value: { "minecraft:the_nether": -1, "minecraft:the_end": 1 }[id] ?? 0 } };
    return { op: "set", path: path("Dimension"), value: { type: "string", value: id } };
  };
  const move = (x: number, y: number, z: number, dimension?: string) => {
    const dim = dimension && dimEdit(dimension);
    return apply([{ op: "set", path: path("Pos"), value: { type: "list", value: [x, y, z].map((value) => ({ type: "double", value })) } }, ...(dim ? [dim] : [])]);
  };
  const toSpawn = () => {
    const s = props.details.spawn!;
    return move(s.x + 0.5, s.y, s.z + 0.5, s.dimension);
  };
  const [picked, setPicked] = createSignal<string>();
  const item = createMemo(() => [...(bags()?.inventory ?? []), ...(bags()?.ender ?? [])].find((i) => i.path === picked()));
  const setCount = (i: Item, v: string) => {
    const n = Number(v);
    if (!Number.isInteger(n) || n < 1 || n > 99) return void (toast({ tone: "warn", title: t("worlds.countRange") }), load());
    const name = i.countTag?.name ?? (i.modern ? "count" : "Count");
    return apply([{ op: "set", path: `${i.path}.${name}`, value: { type: i.modern ? "int" : "byte", value: n } }]);
  };
  const removeItem = (i: Item) => {
    setPicked();
    return apply([{ op: "remove", path: i.path }]);
  };
  const data = () => navigate(`${worldPath(props.world, "data")}${p().id && !where()?.prefix ? `?player=${p().id}` : ""}`);
  const itemMenu = (i: Item): MenuEntry[] => [
    { title: nameOf(i) },
    { label: t("worlds.lookInside"), icon: "braces", onSelect: data },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", disabled: props.world.open, onSelect: () => removeItem(i) },
  ];
  const Slots = (s: { items: Item[]; slots: (number | string)[]; icons?: (string | undefined)[] }) => (
    <For each={s.slots}>
      {(slot, n) => {
        const i = () => s.items.find((x) => x.slot === slot);
        return (
          <button
            type="button"
            class="pl-slot"
            aria-pressed={!!i() && picked() === i()!.path}
            aria-label={i() ? `${nameOf(i()!)} × ${i()!.count}` : t("worlds.emptySlot")}
            disabled={!i()}
            data-magic={i()?.enchantments.length ? "" : undefined}
            onClick={() => setPicked(picked() === i()!.path ? undefined : i()!.path)}
            onContextMenu={(e) => i() && openMenu(e, itemMenu(i()!))}
            ref={(el) => tooltip(el, () => i() && `${nameOf(i()!)}${i()!.enchantments.length ? `\n${i()!.enchantments.map(enchant).join(", ")}` : ""}`)}
          >
            <Show when={i()} fallback={<Show when={s.icons?.[n()]}>{(x) => <Icon name={x() as "shield"} size={17} />}</Show>}>
              {(x) => (
                <>
                  <ItemPicture id={x().id} />
                  <Show when={x().count > 1}>
                    <span class="pl-count num">{x().count}</span>
                  </Show>
                </>
              )}
            </Show>
          </button>
        );
      }}
    </For>
  );
  const range = (a: number, b: number) => Array.from({ length: b - a }, (_, i) => a + i);
  const armour = () => (bags()?.inventory.some((i) => typeof i.slot === "string") || field("equipment") ? ["head", "chest", "legs", "feet", "offhand"] : [103, 102, 101, 100, -106]);
  const hasOther = () => bags()!.inventory.filter((i) => typeof i.slot === "number" && !((i.slot >= 0 && i.slot < 36) || (i.slot >= 100 && i.slot < 104) || i.slot === -106));
  const pos = () => p().position?.map((v) => String(Math.round(v * 10) / 10)) ?? ["0", "0", "0"];
  const [draft, setDraft] = createSignal<string[]>();
  createEffect(on(() => p().position?.join(), () => setDraft()));
  const spot = () => draft() ?? pos();
  const spotOk = () => spot().every((v) => v.trim() && Number.isFinite(Number(v))) && Math.abs(Number(spot()[0])) < 3e7 && Math.abs(Number(spot()[2])) < 3e7;

  return (
    <Show when={root() && bags()} fallback={<Show when={error()} fallback={<Skeleton h="380px" r="var(--p-radius-l)" />}>{(e) => <ErrorNote error={e()} retry={load} />}</Show>}>
      <div class="pl-main">
        <section class="card col" data-pad>
          <h2 class="wd-h2">{t("worlds.inventory")}</h2>
          <div class="pl-bag">
            <div class="pl-armour">
              <Slots items={bags()!.inventory} slots={armour()} icons={[undefined, "shirt", undefined, undefined, "shield"]} />
            </div>
            <div class="pl-grid">
              <Slots items={bags()!.inventory} slots={range(9, 36)} />
              <i class="pl-gap" />
              <Slots items={bags()!.inventory} slots={range(0, 9)} />
            </div>
          </div>
          <Show when={hasOther().length}>
            <span class="hint">{t("worlds.otherItems", { count: hasOther().length })}</span>
          </Show>
          <Show when={item()} fallback={<p class="hint">{bags()!.inventory.length || bags()!.ender.length ? t("worlds.pickItem") : t("worlds.nothingCarried")}</p>}>
            {(i) => (
              <div class="pl-item">
                <span class="pl-slot" data-static>
                  <ItemPicture id={i().id} />
                </span>
                <div class="grow">
                  <b class="truncate" style={{ display: "block" }}>
                    {nameOf(i())}
                  </b>
                  <span class="muted wl-small">{[i().title && pretty(i().id), !i().id.startsWith("minecraft:") && i().id.includes(":") && t("worlds.ruleFrom", { mod: pretty(i().id.split(":")[0]!) }), ...i().enchantments.map(enchant)].filter(Boolean).join(" · ")}</span>
                </div>
                <TextField size="s" inputmode="numeric" aria-label={t("worlds.count")} fieldStyle={{ width: "62px" }} value={String(i().count)} disabled={props.world.open} onCommit={(v) => void setCount(i(), v)} />
                <Button size="s" tone="ghost" icon="trash-2" tip={t("common.remove")} disabled={props.world.open} onClick={() => removeItem(i())} />
              </div>
            )}
          </Show>
          <h2 class="wd-h2">{t("worlds.enderChest")}</h2>
          <Show when={bags()!.ender.length} fallback={<p class="hint">{t("worlds.enderEmpty")}</p>}>
            <div class="pl-grid">
              <Slots items={bags()!.ender} slots={range(0, 27)} />
            </div>
          </Show>
        </section>

        <section class="card" inert={props.world.open}>
          <Show when={field("Health")}>
            <Setting title={t("worlds.health")} hint={t("worlds.hearts", { n: Math.round((p().health ?? 0) * 5) / 10 })}>
              <div class="pl-slider">
                <Icon name="heart" size={17} />
                <Slider label={t("worlds.health")} min={1} max={Math.max(20, Math.ceil(p().health ?? 20))} value={Math.max(1, Math.round(p().health ?? 20))} onCommit={(v) => void set("Health", "float", v)} />
              </div>
            </Setting>
          </Show>
          <Show when={field("foodLevel")}>
            <Setting title={t("worlds.food")} hint={t("worlds.foodHint", { n: p().food ?? 0 })}>
              <div class="pl-slider">
                <Icon name="drumstick" size={17} />
                <Slider label={t("worlds.food")} min={0} max={20} value={p().food ?? 20} onCommit={(v) => void set("foodLevel", "int", v)} />
              </div>
            </Setting>
          </Show>
          <Show when={field("XpLevel")}>
            <Setting title={t("worlds.xp")} hint={t("worlds.xpHint")}>
              <TextField
                size="s"
                inputmode="numeric"
                fieldStyle={{ width: "90px" }}
                aria-label={t("worlds.xp")}
                value={String(p().level ?? 0)}
                onCommit={(v) => (/^\d{1,6}$/.test(v.trim()) ? void set("XpLevel", "int", Number(v)) : void (toast({ tone: "warn", title: t("worlds.wholeNumber") }), props.refresh()))}
              />
            </Setting>
          </Show>
          <Show when={field("playerGameType")}>
            <Setting title={t("worlds.gameMode")} hint={t("worlds.playerModeHint")}>
              <Select<GameMode> size="s" label={t("worlds.gameMode")} value={p().gameMode ?? "survival"} onChange={(v) => set("playerGameType", "int", MODES.indexOf(v))} options={MODES.map((v) => ({ value: v, label: t(`worlds.mode_${v}`) }))} />
            </Setting>
          </Show>
          <Show when={p().position}>
            <Setting title={t("worlds.place")} hint={dimensionName(p().dimension)} stack>
              <div class="pl-pos">
                <For each={["X", "Y", "Z"]}>
                  {(axis, i) => <TextField size="s" class="num" aria-label={axis} value={spot()[i()]!} invalid={!Number.isFinite(Number(spot()[i()]))} onInput={(v) => setDraft(spot().map((x, k) => (k === i() ? v : x)))} end={<span class="muted wl-small">{axis}</span>} />}
                </For>
              </div>
              <Show
                when={draft()}
                fallback={
                  <Show when={props.details.spawn}>
                    <Button size="s" icon="map-pin" onClick={toSpawn}>
                      {t("worlds.toSpawn")}
                    </Button>
                  </Show>
                }
              >
                <Button size="s" tone="primary" disabled={!spotOk()} onClick={() => move(...(spot().map(Number) as [number, number, number]))}>
                  {t("worlds.moveHere")}
                </Button>
                <Button size="s" tone="ghost" onClick={() => setDraft()}>
                  {t("common.cancel")}
                </Button>
              </Show>
            </Setting>
          </Show>
          <Setting title={t("worlds.everything")} hint={t("worlds.everythingHint")}>
            <Button size="s" icon="braces" onClick={data}>
              {t("worlds.openData")}
            </Button>
          </Setting>
        </section>
      </div>
    </Show>
  );
}

const enchant = (e: { id: string; level: number }) => `${/^\d+s?$/.test(e.id) ? `#${e.id}` : pretty(e.id)} ${ROMAN[e.level] ?? e.level}`.trim();
