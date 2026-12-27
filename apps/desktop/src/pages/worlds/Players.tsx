import { createEffect, createMemo, createSignal, For, on, Show } from "solid-js";
import { call } from "../../api/client";
import type { GameMode, NbtDocument, NbtEdit, NbtTarget, WorldPlayer } from "../../api/types";
import { ago, t } from "../../lib/i18n";
import { navigate } from "../../lib/router";
import { Button, Empty, ErrorNote, Icon, type MenuEntry, Select, Setting, Skeleton, Slider, TextField, toast } from "../../ui/kit";
import { type Item, shines, toItem } from "./items";
import { dimensionName, MODES, pretty, worldPath } from "./shared";
import { enchant, ItemPicture, nameOf, type Origin, PicturesOffer, range, Slots } from "./Slots";
import type { TabProps } from "./World";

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
      const read = async (n: string) => (has(n) ? ((await call("nbt.read", { ...from.target, at: `${from.prefix}${from.prefix ? "." : ""}${n}`, depth: 8, limit: 120 })).root.children ?? []) : []);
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
  const of = (): Origin => ({ instance: props.world.instance, version: props.world.version });
  const Bag = (b: { items: Item[]; slots: (number | string)[] }) => <Slots of={of()} items={b.items} slots={b.slots} picked={picked()} onPick={(i) => setPicked(picked() === i.path ? undefined : i.path)} menu={itemMenu} />;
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
          <PicturesOffer of={of()} />
          <div class="it-panel">
            <div class="it-worn">
              <Bag items={bags()!.inventory} slots={armour()} />
            </div>
            <div class="it-grid">
              <Bag items={bags()!.inventory} slots={range(9, 36)} />
              <i class="it-gap" />
              <Bag items={bags()!.inventory} slots={range(0, 9)} />
            </div>
          </div>
          <Show when={hasOther().length}>
            <span class="hint">{t("worlds.otherItems", { count: hasOther().length })}</span>
          </Show>
          <Show when={item()} fallback={<p class="hint">{bags()!.inventory.length || bags()!.ender.length ? t("worlds.pickItem") : t("worlds.nothingCarried")}</p>}>
            {(i) => (
              <>
              <div class="pl-item">
                <span class="pl-item-pic">
                  <ItemPicture of={of()} id={i().id} look={i().look} shine={shines(i())} size={128} />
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
              <Show when={i().holds.length}>
                <div class="it-panel" aria-label={t("worlds.inside")}>
                  <div class="it-grid">
                    <Slots of={of()} items={i().holds} slots={range(0, Math.max(27, ...i().holds.map((x) => Number(x.slot) + 1)))} />
                  </div>
                </div>
              </Show>
              </>
            )}
          </Show>
          <h2 class="wd-h2">{t("worlds.enderChest")}</h2>
          <Show when={bags()!.ender.length} fallback={<p class="hint">{t("worlds.enderEmpty")}</p>}>
            <div class="it-panel">
              <div class="it-grid">
                <Bag items={bags()!.ender} slots={range(0, 27)} />
              </div>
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
