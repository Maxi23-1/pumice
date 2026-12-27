// The data editor: every value of level.dat, players, chunks and other files as a tree.
import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from "solid-js";
import { call } from "../../api/client";
import type { NbtNode, NbtTarget, TagKind } from "../../api/types";
import { copyText } from "../../lib/files";
import { bytes, dateTime, num, t } from "../../lib/i18n";
import { useEvent } from "../../lib/query";
import { query, setQuery } from "../../lib/router";
import { Badge, Button, Callout, confirm, Dialog, Empty, ErrorNote, Icon, type MenuEntry, MenuButton, openMenu, prompt, SearchField, Select, Skeleton, Spinner, Switch, TextField, toast, toastError, VirtualList } from "../../ui/kit";
import { type Change, countOf, Doc, isMore, type Node, pathOf, type Row, short } from "./doc";
import { type Item, shines, SLOTS, toItem } from "./items";
import { about, isSwitch, meaning } from "./meaning";
import { dimensionName, openDialog } from "./shared";
import { check, isContainer, itemKindOf, parseSnbt, printSnbt, RANGE, SnbtError, type Tag } from "./snbt";
import { ItemPicture, nameOf, type Origin, PicturesOffer, range, Slots } from "./Slots";
import type { TabProps } from "./World";
import "./data.css";

const ROW = 32;
const KINDS: TagKind[] = ["byte", "short", "int", "long", "float", "double", "string", "compound", "list", "byte_array", "int_array", "long_array"];
const KNOWN_NEW = ["game_rules", "weather", "world_clocks", "world_gen_settings", "scoreboard", "scheduled_events", "custom_boss_events", "wandering_trader", "random_sequences"];
const KNOWN_OLD = ["scoreboard", "raids", "random_sequences", "idcounts"];

/** Documents with unsaved edits stay here when the tab is left. */
const parked = new Map<string, Doc>();

export default function Data(props: TabProps) {
  const base = () => ({ instance: props.world.instance, world: props.world.folder });
  const folder = () => `saves/${props.world.folder}`;
  const [picked, setPicked] = createSignal(query().get("chunk") ? `chunk:${query().get("chunk")}:${query().get("dim") ?? "minecraft:overworld"}` : query().get("player") ? `player:${query().get("player")}` : "level");
  const target = (id: string): NbtTarget => {
    if (id === "level") return base();
    if (id.startsWith("player:")) return { ...base(), player: id.slice(7) };
    if (id.startsWith("chunk:")) {
      const [, at, ...dim] = id.split(":");
      return { ...base(), chunk: at!.split(",").map(Number) as [number, number], dimension: dim.join(":") };
    }
    return { instance: props.world.instance, path: id.slice(5) };
  };
  const [extra, setExtra] = createSignal<string[]>([]);
  const options = createMemo(() => {
    const files = props.details.newLayout ? KNOWN_NEW.map((f) => `${folder()}/data/minecraft/${f}.dat`) : KNOWN_OLD.map((f) => `${folder()}/data/${f}.dat`);
    const list = [
      { value: "level", label: t("worlds.nbtLevel"), hint: "level.dat", group: t("worlds.nbtWorld") },
      ...props.details.players.filter((p) => p.id).map((p) => ({ value: `player:${p.id}`, label: p.name ?? t(p.owner ? "worlds.you" : "worlds.somePlayer"), hint: p.name ? undefined : p.id!.slice(0, 8), group: t("worlds.tab_players") })),
      ...[...files, ...extra()].map((f) => ({ value: `file:${f}`, label: f.split("/").pop()!, hint: undefined, group: t("worlds.nbtFiles") })),
    ];
    if (picked().startsWith("chunk:")) {
      const [, at, ...dim] = picked().split(":");
      list.push({ value: picked(), label: t("worlds.chunkTitle", { x: at!.split(",")[0]!, z: at!.split(",")[1]! }), hint: dimensionName(dim.join(":")), group: t("worlds.nbtChunks") });
    }
    return list;
  });
  const choose = (id: string) => {
    setPicked(id);
    setQuery({ chunk: null, dim: null, player: null });
  };
  const openChunk = async () => {
    const v = await prompt({
      title: t("worlds.nbtOpenChunk"),
      label: t("worlds.nbtChunkLabel"),
      placeholder: "120, -340",
      confirm: t("common.open"),
      validate: (s) => (/^\s*-?\d+\s*[, ]\s*-?\d+\s*$/.test(s) ? undefined : t("worlds.nbtTwoNumbers")),
    });
    if (!v) return;
    const [x, z] = v.match(/-?\d+/g)!.map((n) => Math.floor(Number(n) / 16));
    choose(`chunk:${x},${z}:minecraft:overworld`);
  };
  const openFile = async () => {
    const v = await prompt({ title: t("worlds.nbtOpenFile"), label: t("worlds.nbtFileLabel"), placeholder: "data/map_0.dat", confirm: t("common.open"), validate: (s) => (/\.(dat|dat_old|nbt)$/i.test(s.trim()) ? undefined : t("worlds.nbtFileEnds")) });
    if (!v) return;
    const path = `${folder()}/${v.replace(/\\/g, "/").replace(/^\/+/, "")}`;
    if (!options().some((o) => o.value === `file:${path}`)) setExtra((l) => [...l, path]);
    choose(`file:${path}`);
  };
  return (
    <div class="nb">
      <div class="nb-files">
        <Select icon="file-code" label={t("worlds.nbtFile")} value={picked()} onChange={choose} options={options()} searchable={options().length > 14} style={{ width: "250px" }} />
        <MenuButton
          icon="folder-open"
          tip={t("worlds.nbtOther")}
          align="start"
          items={() => [
            { label: t("worlds.nbtOpenChunk"), icon: "grid-3x3", onSelect: openChunk },
            { label: t("worlds.nbtOpenFile"), icon: "file-code", onSelect: openFile },
          ]}
        />
      </div>
      <Show when={picked()} keyed>
        {(id) => <Editor target={target(id)} locked={props.world.open} world={props.world.instance} version={props.world.version} />}
      </Show>
    </div>
  );
}

function Editor(props: { target: NbtTarget; locked: boolean; world: string; version?: string | null }) {
  const of = (): Origin => ({ instance: props.world, version: props.version });
  const id = JSON.stringify(props.target);
  const doc = parked.get(id) ?? new Doc(props.target);
  const [ready, setReady] = createSignal(parked.has(id));
  const [error, setError] = createSignal<unknown>();
  const [selected, setSelected] = createSignal<Node>();
  const [editing, setEditing] = createSignal<{ node: Node; part: "value" | "name" }>();
  const [stale, setStale] = createSignal(false);
  let tree!: HTMLDivElement;
  let saving = false;

  const load = async (keep = false) => {
    try {
      const at = keep ? { open: doc.openPaths(), selected: selected() && pathOf(selected()!) } : undefined;
      await doc.load(at?.open);
      const again = at?.selected ? await doc.find(at.selected, false) : undefined;
      setSelected(again ?? doc.root);
      setError();
      setStale(false);
      setReady(true);
      // A document that is nothing but one wrapper opens with its contents in view.
      if (!keep && doc.root.kids.length === 1 && isContainer(doc.root.kids[0]!.kind)) await doc.open(doc.root.kids[0]!);
    } catch (e) {
      setError(e);
    }
  };
  if (ready()) setSelected(doc.root);
  else void load();
  onCleanup(() => (doc.root && doc.dirty ? parked.set(id, doc) : parked.delete(id)));
  let timer: ReturnType<typeof setTimeout> | undefined;
  useEvent((e) => {
    if (e.type !== "worldsChanged" || e.instance !== props.world || saving || !ready()) return;
    clearTimeout(timer);
    timer = setTimeout(() => (doc.dirty ? setStale(true) : void load(true)), 80);
  });
  onCleanup(() => clearTimeout(timer));

  const rows = createMemo<Row[]>(() => (doc.version(), ready() ? doc.rows() : []));
  const changes = createMemo(() => (doc.version(), ready() ? doc.changes() : []));
  const live = <T,>(fn: () => T) => () => (doc.version(), fn());

  // ---- focus ----
  const reveal = (n: Node | undefined) => {
    if (!n) return;
    // Undo and redo may point at something that is gone again; its parent is the next best place.
    for (let k: Node = n; k.parent; k = k.parent) if (!k.parent.kids.includes(k)) n = k.parent;
    setSelected(n);
    queueMicrotask(() => {
      const i = rows().indexOf(n);
      if (i < 0) return;
      const y = i * ROW;
      if (y < tree.scrollTop + ROW) tree.scrollTop = Math.max(0, y - ROW * 3);
      else if (y > tree.scrollTop + tree.clientHeight - ROW * 2) tree.scrollTop = y - tree.clientHeight + ROW * 4;
    });
  };
  const focusTree = () => tree.focus({ preventScroll: true });
  const step = (by: number) => {
    const list = rows();
    let i = list.indexOf(selected()!) + by;
    while (list[i] && isMore(list[i]!)) i += Math.sign(by);
    const n = list[Math.max(0, Math.min(list.length - 1, i))];
    if (n && !isMore(n)) reveal(n);
  };

  // ---- commands ----
  const startEdit = async (n: Node) => {
    if (props.locked) return;
    if (isContainer(n.kind)) return editText(n);
    if (n.kind === "string" && (n.cut || n.value.includes("\n"))) {
      const value = await doc.full(n);
      if (value.length > 160 || value.includes("\n")) return editText(n);
    }
    setEditing({ node: n, part: "value" });
  };
  const copy = async (n: Node) => {
    await copyText(printSnbt(await doc.tag(n)));
    toast({ tone: "ok", title: t("worlds.nbtCopied"), ms: 2000 });
  };
  const remove = (n: Node) => {
    if (!n.parent || props.locked) return;
    const list = n.parent.kids;
    const i = list.indexOf(n);
    const next = list[i + 1] ?? list[i - 1] ?? n.parent;
    doc.remove(n);
    reveal(next);
  };
  const holder = (n: Node) => (isContainer(n.kind) ? n : n.parent!);
  const add = (n: Node) => {
    const into = holder(n);
    openDialog((close) => (
      <AddDialog
        into={into}
        close={close}
        done={async (tag, name) => {
          reveal(await doc.add(into, tag, name));
          focusTree();
        }}
      />
    ));
  };
  const editText = async (n: Node) => {
    const text = printSnbt(await doc.tag(n));
    openDialog((close) => <TextDialog title={n.name ?? (n.parent ? pathOf(n) : t("worlds.nbtAll"))} text={text} kind={n.kind} root={!n.parent} close={close} done={(tag) => (reveal(doc.replace(n, tag)), focusTree())} />);
  };
  const paste = async (n: Node) => {
    const into = holder(n);
    const tag = parseSnbt(await navigator.clipboard.readText());
    if (into.kind !== "compound") return reveal(await doc.add(into, tag));
    // One entry copied as `{name: value}` goes in as that entry.
    const entries = tag.kind === "compound" ? (tag.value as [string, Tag][]) : [];
    const only = entries.length === 1 && !into.kids.some((k) => k.name === entries[0]![0]) ? entries[0]! : undefined;
    if (only) return reveal(await doc.add(into, only[1], only[0]));
    const name = await prompt({ title: t("worlds.nbtPasteName"), label: t("worlds.name"), confirm: t("common.add"), validate: (v) => (into.kids.some((k) => k.name === v.trim()) ? t("worlds.nbtNameTaken") : undefined) });
    if (name) reveal(await doc.add(into, tag, name));
  };
  const menu = (n: Node): MenuEntry[] => [
    !props.locked && { label: isContainer(n.kind) ? t("worlds.nbtEditText") : t("common.edit"), icon: isContainer(n.kind) ? "code" : "pencil", end: "Enter", onSelect: () => startEdit(n) },
    !props.locked && !isContainer(n.kind) && !!n.parent && !n.parent.kind.endsWith("_array") && { label: t("worlds.nbtEditText"), icon: "code", onSelect: () => editText(n) },
    !props.locked && n.parent?.kind === "compound" && { label: t("common.rename"), icon: "type", end: "F2", onSelect: () => void setEditing({ node: n, part: "name" }) },
    !props.locked && { label: t("worlds.nbtAddHere"), icon: "plus", end: "Insert", onSelect: () => add(n) },
    !props.locked && { label: t("worlds.nbtPaste"), icon: "clipboard-paste", end: "Ctrl V", onSelect: () => paste(n) },
    { separator: true },
    { label: t("worlds.nbtCopy"), icon: "copy", end: "Ctrl C", onSelect: () => copy(n) },
    !!n.parent && { label: t("worlds.nbtCopyPath"), icon: "link", onSelect: async () => (await copyText(pathOf(n)), void toast({ tone: "ok", title: t("common.copied"), ms: 2000 })) },
    !!n.parent && !props.locked && { separator: true },
    !!n.parent && !props.locked && { label: t("common.delete"), icon: "trash-2", tone: "danger", end: "Del", onSelect: () => remove(n) },
  ];

  const save = async () => {
    saving = true;
    try {
      const r = await call("nbt.apply", { ...props.target, edits: doc.edits() });
      await load(true);
      toast({ tone: "ok", title: t("worlds.nbtSaved"), action: r.backup ? { label: t("common.undo"), run: () => takeBack(1) } : undefined });
    } finally {
      setTimeout(() => (saving = false), 300);
    }
  };
  /** Undo the last `n` saves of this file. */
  const takeBack = async (n: number) => {
    let force = false;
    for (let i = 0; i < n; i++) {
      try {
        await call("nbt.undo", { ...props.target, force });
      } catch (e) {
        if ((e as { key?: string }).key !== "error.nbt.changedSince") throw e;
        if (!(await confirm({ title: t("worlds.undoAnywayTitle"), body: t("worlds.undoAnywayBody"), confirm: t("common.undo"), tone: "danger" }))) return;
        force = true;
        i--;
      }
    }
    await load(true);
    toast({ tone: "ok", title: t("worlds.undone") });
  };
  const review = () => changes().length && openDialog((close) => <Review changes={changes()} close={close} save={async () => (await save(), close())} show={(n) => (close(), reveal(n))} />);
  const discard = async () => {
    if (await confirm({ title: t("worlds.nbtDiscardTitle"), body: t("worlds.nbtDiscardBody", { count: changes().length }), confirm: t("worlds.nbtDiscard"), tone: "danger" })) await load(true);
  };

  const keys = (e: KeyboardEvent) => {
    if (e.target !== tree) return;
    const n = selected();
    if (!n) return;
    const ctrl = e.ctrlKey || e.metaKey;
    const k = ctrl ? `^${e.key.toLowerCase()}` : e.key;
    const acts: Record<string, () => unknown> = {
      ArrowDown: () => step(1),
      ArrowUp: () => step(-1),
      PageDown: () => step(Math.floor(tree.clientHeight / ROW) - 1),
      PageUp: () => step(1 - Math.floor(tree.clientHeight / ROW)),
      Home: () => reveal(doc.root),
      End: () => step(rows().length),
      ArrowRight: () => (isContainer(n.kind) && !n.open ? doc.open(n) : step(1)),
      ArrowLeft: () => (isContainer(n.kind) && n.open && n.parent ? doc.open(n, false) : reveal(n.parent)),
      Enter: () => startEdit(n),
      " ": () => (isContainer(n.kind) ? doc.open(n, !n.open) : isSwitch(n) && !props.locked ? doc.setValue(n, n.value === "1" ? "0" : "1") : undefined),
      F2: () => !props.locked && n.parent?.kind === "compound" && setEditing({ node: n, part: "name" }),
      Insert: () => !props.locked && add(n),
      Delete: () => remove(n),
      "^c": () => copy(n),
      "^v": () => !props.locked && paste(n),
      "^z": () => reveal(e.shiftKey ? doc.redo() : doc.undo()),
      "^y": () => reveal(doc.redo()),
      "^s": review,
      "^f": () => (tree.closest(".nb-edit")!.querySelector(".nb-search input") as HTMLElement).focus(),
    };
    const act = acts[k];
    if (!act) return;
    e.preventDefault();
    e.stopPropagation();
    const r = act();
    if (r instanceof Promise) r.catch((err) => (err instanceof SnbtError ? toast({ tone: "warn", title: t("worlds.nbtNotSnbt"), body: explain(err) }) : toastError(err)));
  };

  // ---- search ----
  const [text, setText] = createSignal("");
  const [hits, setHits] = createSignal<NbtNode[]>();
  const [hit, setHit] = createSignal(-1);
  const LIMIT = 300;
  let ticket = 0;
  createEffect(
    on(text, (q) => {
      const mine = ++ticket;
      clearTimeout(searchTimer);
      if (!q.trim()) return void (setHits(), setHit(-1));
      searchTimer = setTimeout(async () => {
        const found = await call("nbt.search", { ...props.target, query: q, limit: LIMIT }).catch(() => []);
        if (mine === ticket) (setHits(found), setHit(-1));
      }, 220);
    }),
  );
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(searchTimer));
  const goHit = async (i: number) => {
    const list = hits();
    if (!list?.length) return;
    const at = (i + list.length) % list.length;
    setHit(at);
    const n = await doc.find(list[at]!.path);
    if (n) reveal(n);
    else toast({ tone: "info", title: t("worlds.nbtGone") });
  };
  const crumbs = createMemo(() => {
    doc.version();
    const out: Node[] = [];
    for (let n = selected(); n; n = n.parent) out.unshift(n);
    return out;
  });

  return (
    <Show
      when={ready()}
      fallback={
        <Show when={error()} fallback={<Skeleton h="420px" r="var(--p-radius-l)" />}>
          <Show when={(error() as { code?: string }).code === "not_found"} fallback={<ErrorNote error={error()} retry={() => load()} />}>
            <Empty icon="file-code" title={t("worlds.nbtNoFile")}>
              {t("worlds.nbtNoFileBody")}
            </Empty>
          </Show>
        </Show>
      }
    >
      <div class="nb-edit" data-part="nbt-editor">
        <Show when={stale()}>
          <Callout
            tone="warn"
            title={t("worlds.nbtStale")}
            actions={
              <Button size="s" onClick={() => load(true)}>
                {t("worlds.nbtReload")}
              </Button>
            }
          >
            {t("worlds.nbtStaleBody")}
          </Callout>
        </Show>
        <div class="nb-bar">
          <SearchField
            value={text()}
            onInput={setText}
            placeholder={t("worlds.nbtSearch")}
            fieldClass="nb-search"
            onKeyDown={(e: KeyboardEvent) => {
              if (e.key === "Enter") void goHit(hit() + (e.shiftKey ? -1 : 1));
              if (e.key === "ArrowDown") (e.preventDefault(), void goHit(hit() + 1));
              if (e.key === "ArrowUp") (e.preventDefault(), void goHit(hit() - 1));
              if (e.key === "Escape") focusTree();
            }}
            end={
              <Show when={hits()}>
                <span class="muted num wl-small">{hits()!.length ? `${hit() + 1}/${hits()!.length}${hits()!.length === LIMIT ? "+" : ""}` : "0"}</span>
              </Show>
            }
          />
          <Show when={!props.locked}>
            <Button icon="undo-2" tone="ghost" tip={`${t("common.undo")} (Ctrl Z)`} disabled={!live(() => doc.dirty)()} onClick={() => reveal(doc.undo())} />
            <Button icon="redo-2" tone="ghost" tip={`${t("worlds.redo")} (Ctrl Y)`} disabled={!live(() => doc.canRedo)()} onClick={() => reveal(doc.redo())} />
            <Button icon="plus" onClick={() => add(selected() ?? doc.root)}>
              {t("common.add")}
            </Button>
          </Show>
          <Button icon="history" tip={t("worlds.nbtHistory")} disabled={!live(() => doc.backups)()} onClick={() => openDialog((close) => <History target={props.target} locked={props.locked || doc.dirty} close={close} back={async (n) => (await takeBack(n), close())} />)} />
        </div>
        <Show when={hits() && text().trim()}>
          <div class="nb-hits">
            <For each={hits()!.slice(0, 60)} fallback={<span class="hint">{t("common.noResults")}</span>}>
              {(h, i) => (
                <button type="button" data-active={i() === hit() ? "" : undefined} onClick={() => goHit(i())}>
                  <KindBadge kind={h.kind} />
                  <span class="mono truncate">{h.path}</span>
                  <span class="muted truncate">{h.preview}</span>
                </button>
              )}
            </For>
          </div>
        </Show>
        <div class="nb-tree" ref={tree} tabindex="0" role="tree" aria-label={t("worlds.tab_data")} aria-activedescendant={selected() ? `nb${selected()!.id}` : undefined} onKeyDown={keys}>
          <VirtualList items={rows()} rowHeight={ROW} overscan={8}>
            {(r) => (
              <Show
                when={!isMore(r) && r}
                fallback={
                  <button type="button" class="nb-row nb-more" style={{ "--d": depthOf((r as { more: Node }).more) + 1 }} onClick={() => doc.more((r as { more: Node }).more).catch(toastError)}>
                    <Show when={live(() => (r as { more: Node }).more.loading)()} fallback={<Icon name="chevron-down" size={15} />}>
                      <Spinner size={15} />
                    </Show>
                    {t("worlds.nbtMore", { count: live(() => (r as { more: Node }).more.total - (r as { more: Node }).more.fetched)() })}
                  </button>
                }
              >
                {(n) => (
                  <TreeRow
                    doc={doc}
                    of={of()}
                    node={n()}
                    selected={selected() === n()}
                    editing={editing()?.node === n() ? editing()!.part : undefined}
                    locked={props.locked}
                    onSelect={() => (setSelected(n()), focusTree())}
                    onEdit={() => void startEdit(n()).catch(toastError)}
                    onMenu={(e) => (setSelected(n()), openMenu(e, menu(n())))}
                    menu={() => menu(n())}
                    finish={(move) => {
                      setEditing();
                      focusTree();
                      if (move) step(move);
                    }}
                  />
                )}
              </Show>
            )}
          </VirtualList>
        </div>
        <Contents doc={doc} node={selected()} of={of()} onShow={(path) => void doc.find(path).then((n) => reveal(n), toastError)} />
        <footer class="nb-foot">
          <nav class="nb-crumbs mono" aria-label={t("worlds.nbtPath")}>
            <For each={crumbs()}>
              {(n, i) => (
                <>
                  <Show when={i()}>
                    <Icon name="chevron-right" size={13} class="muted" />
                  </Show>
                  <button type="button" onClick={() => (reveal(n), focusTree())}>
                    {n.name ?? (n.parent ? `[${n.parent.kids.indexOf(n)}]` : doc.file.split("/").pop())}
                  </button>
                </>
              )}
            </For>
          </nav>
          <Show when={live(() => doc.dirty)()} fallback={<span class="muted wl-small num">{live(() => bytes(doc.size))()}</span>}>
            <Button size="s" tone="ghost" onClick={discard}>
              {t("worlds.nbtDiscard")}
            </Button>
            <Button size="s" tone="primary" icon="save" disabled={!changes().length || props.locked} onClick={() => void review()}>
              {t("worlds.nbtReview", { count: changes().length })}
            </Button>
          </Show>
        </footer>
      </div>
    </Show>
  );
}

const ID = /^[a-z0-9_.-]+:[a-z0-9_./-]+$/;
/** The item or block a row is about, to show its picture: a tag with its name, or a group that holds one. */
function itemIn(n: Node): string | undefined {
  if (n.kind === "string") return /^(id|Name|item|block|material|icon)$/i.test(n.name ?? "") && ID.test(n.value) ? n.value : undefined;
  if (n.kind !== "compound" || n.open) return undefined;
  const id = n.kids.length ? n.kids.find((k) => k.name === "id" && k.kind === "string")?.value : n.preview.match(/(?:^|[{,\s])id:\s*"?([a-z0-9_.-]+:[a-z0-9_./-]+)/)?.[1];
  return id && ID.test(id) ? id : undefined;
}

/** The items of the open container by the place of their data, for the rows of the tree. */
const [around, setAround] = createSignal<ReadonlyMap<string, Item>>(new Map());

const HOLDERS = /^(Items|Inventory|EnderItems|minecraft:container|minecraft:bundle_contents)$/;
/** The items around the selected row, in slots as the game shows them. Click one to go to its data. */
function Contents(props: { doc: Doc; node?: Node; of: Origin; onShow: (path: string) => void }) {
  const holder = createMemo(() => {
    props.doc.version();
    for (let n = props.node; n; n = n.parent) if (n.kind === "list" && n.origin !== undefined && HOLDERS.test(n.name ?? "")) return n;
    return undefined;
  });
  const [items, setItems] = createSignal<Item[]>([]);
  createEffect(
    on([holder, () => props.doc.version()], ([h]) => {
      if (!h) return void setItems([]);
      void call("nbt.read", { ...props.doc.target, at: h.origin, depth: 7, limit: 120 }).then(
        (d) => {
          if (holder() !== h) return;
          const boxed = h.name === "minecraft:container";
          const rows = (d.root.children ?? []).map((n) => {
            if (!boxed) return toItem(n);
            const inner = n.children?.find((c) => c.name === "item");
            const i = inner && toItem(inner);
            return i && { ...i, slot: Number(n.children?.find((c) => c.name === "slot")?.preview ?? 0) };
          });
          setItems(rows.filter((i): i is Item => !!i).map((i, k) => (h.name === "minecraft:bundle_contents" ? { ...i, slot: k } : i)));
        },
        () => setItems([]),
      );
    }),
  );
  createEffect(() => setAround(new Map(items().map((i) => [i.path, i]))));
  onCleanup(() => setAround(new Map()));
  const block = () => holder()?.parent?.kids.find((k) => k.name === "id")?.value.split(":")[1] ?? "";
  const size = () => Math.max(holder()?.name === "Inventory" ? 36 : (SLOTS[block()] ?? 27), ...items().map((i) => (typeof i.slot === "number" && i.slot < 200 ? i.slot + 1 : 0)));
  const slots = () => (holder()?.name === "Inventory" ? [...range(9, 36), ...range(0, 9)] : range(0, Math.min(size(), 108)));
  return (
    <Show when={items().length}>
      <div class="nb-inside">
        <div class="it-panel">
          <div class="it-grid" style={{ "--columns": size() % 9 ? Math.min(9, size()) : 9 }}>
            <Slots of={props.of} items={items()} slots={slots()} onPick={(i) => props.onShow(i.path)} />
          </div>
        </div>
        <div class="col grow">
          <b>{t("worlds.itemsHere", { count: items().length })}</b>
          <span class="muted wl-small">{items().slice(0, 6).map(nameOf).join(", ")}</span>
          <PicturesOffer of={props.of} />
        </div>
      </div>
    </Show>
  );
}

const depthOf = (n: Node): number => (n.parent ? depthOf(n.parent) + 1 : 0);

const TONE: Partial<Record<TagKind, string>> = { compound: "group", list: "list", string: "text", byte_array: "list", int_array: "list", long_array: "list" };
const SHORT: Partial<Record<TagKind, string>> = { compound: "{ }", list: "[ ]", string: "Aa", byte: "b", short: "s", int: "i", long: "L", float: "f", double: "d", byte_array: "[b]", int_array: "[i]", long_array: "[L]" };
const KindBadge = (props: { kind: TagKind }) => (
  <span class="nb-kind mono" data-tone={TONE[props.kind] ?? "number"} title={t(`worlds.kind_${props.kind}`)}>
    {SHORT[props.kind] ?? "?"}
  </span>
);

function TreeRow(props: {
  doc: Doc;
  of: Origin;
  node: Node;
  selected: boolean;
  editing?: "value" | "name";
  locked: boolean;
  onSelect: () => void;
  onEdit: () => void;
  onMenu: (e: MouseEvent) => void;
  menu: () => MenuEntry[];
  finish: (move?: number) => void;
}) {
  const n = props.node;
  const v = <T,>(fn: () => T) => (props.doc.version(), fn());
  const box = isContainer(n.kind);
  const label = () => v(() => n.name ?? (n.parent ? String(n.parent.kids.indexOf(n)) : props.doc.file.split("/").pop()!));
  const setName = (name: string) => props.doc.rename(n, name);
  return (
    <div
      id={`nb${n.id}`}
      class="nb-row"
      role="treeitem"
      aria-level={depthOf(n) + 1}
      aria-expanded={box ? v(() => n.open) : undefined}
      aria-selected={props.selected}
      data-status={v(() => props.doc.status(n))}
      style={{ "--d": depthOf(n) }}
      onPointerDown={(e) => e.button === 0 && !(e.target as Element).closest("button, input") && (e.preventDefault(), props.onSelect())}
      onDblClick={(e) => !(e.target as Element).closest("button, input") && (box ? void props.doc.open(n, !n.open) : props.onEdit())}
      onContextMenu={props.onMenu}
    >
      <Show when={box} fallback={<span class="nb-twist" />}>
        <button type="button" class="nb-twist" tabindex={-1} aria-label={t(n.open ? "worlds.nbtClose" : "worlds.nbtOpen")} onClick={() => (props.onSelect(), void props.doc.open(n, !n.open).catch(toastError))}>
          <Show when={v(() => n.loading && !n.kids.length)} fallback={<Icon name={v(() => n.open) ? "chevron-down" : "chevron-right"} size={16} />}>
            <Spinner size={14} />
          </Show>
        </button>
      </Show>
      <KindBadge kind={n.kind} />
      <Show when={v(() => (n.kind === "compound" && n.origin !== undefined ? around().get(n.origin) : undefined))} fallback={
        <Show when={v(() => itemIn(n))}>
          {(id) => (
            <span class="nb-item">
              <ItemPicture of={props.of} id={id()} size={32} fallback={<></>} />
            </span>
          )}
        </Show>
      }>
        {(i) => (
          <span class="nb-item" title={nameOf(i())}>
            <ItemPicture of={props.of} id={i().id} look={i().look} shine={shines(i())} size={32} fallback={<></>} />
          </span>
        )}
      </Show>
      <Show when={props.editing === "name"} fallback={<span class="nb-name truncate" data-index={n.name === undefined && n.parent ? "" : undefined}>{label()}</span>}>
        <Inline value={n.name ?? ""} problem={(x) => (n.parent!.kids.some((k) => k !== n && k.name === x) ? t("worlds.nbtNameTaken") : undefined)} done={(x, move) => (x !== undefined && setName(x), props.finish(move))} />
      </Show>
      <Show when={props.editing !== "name"}>
        <Show
          when={props.editing === "value"}
          fallback={
            <>
              <Show
                when={!box}
                fallback={
                  <span class="nb-count muted num">
                    {v(() => t(n.kind === "compound" ? "worlds.nbtEntries" : "worlds.nbtItems", { count: countOf(n) }))}
                    <Show when={v(() => !n.open)}>
                      <span class="nb-preview mono">{v(() => n.preview || short(n))}</span>
                    </Show>
                  </span>
                }
              >
                <Show when={v(() => isSwitch(n)) && !props.locked}>
                  <Switch checked={v(() => n.value) === "1"} label={label()} onChange={(x) => (props.onSelect(), props.doc.setValue(n, x ? "1" : "0"))} />
                </Show>
                <span class="nb-value mono truncate" data-kind={n.kind === "string" ? "text" : "number"}>
                  {v(() => (n.kind === "string" ? n.value || '""' : n.value))}
                </span>
              </Show>
              <Show when={v(() => meaning(n))}>
                <span class="nb-mean truncate">{v(() => meaning(n))}</span>
              </Show>
              <Show when={props.selected || !box}>
                <span class="nb-about muted truncate">{about(n)}</span>
              </Show>
            </>
          }
        >
          <Inline
            value={n.value}
            mono
            problem={(x) => {
              const bad = check(n.kind, x.trim());
              return n.kind === "string" || !bad ? undefined : bad === "number" ? t(n.kind === "float" || n.kind === "double" ? "worlds.nbtNumber" : "worlds.wholeNumber") : t("worlds.nbtRange", { low: String(RANGE[n.kind]![0]), high: String(RANGE[n.kind]![1]) });
            }}
            done={(x, move) => (x !== undefined && props.doc.setValue(n, n.kind === "string" ? x : x.trim()), props.finish(move))}
          />
        </Show>
      </Show>
      <Show when={props.selected && !props.editing}>
        <span class="nb-act">
          <Show when={!box && !props.locked}>
            <Button size="s" tone="ghost" icon="pencil" tip={t("common.edit")} tabindex={-1} onClick={props.onEdit} />
          </Show>
          <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} tabindex={-1} items={props.menu} />
        </span>
      </Show>
    </div>
  );
}

/** Edit in place. Enter saves, Tab saves and goes on, Escape leaves it as it was. */
function Inline(props: { value: string; mono?: boolean; problem: (v: string) => string | undefined; done: (v: string | undefined, move?: number) => void }) {
  const [v, setV] = createSignal(props.value);
  const problem = () => props.problem(v());
  let over = false;
  const end = (save: boolean, move?: number) => {
    if (over || (save && problem())) return;
    over = true;
    props.done(save ? v() : undefined, move);
  };
  return (
    <span class="nb-inline">
      <TextField
        size="s"
        value={v()}
        onInput={setV}
        invalid={!!problem()}
        class={props.mono ? "mono" : undefined}
        ref={(el: HTMLInputElement) => queueMicrotask(() => (el.focus(), el.select()))}
        onKeyDown={(e: KeyboardEvent) => {
          e.stopPropagation();
          if (e.key === "Enter") end(true);
          else if (e.key === "Escape") end(false);
          else if (e.key === "Tab") (e.preventDefault(), end(true, e.shiftKey ? -1 : 1));
        }}
        onFocusOut={() => end(!problem())}
      />
      <Show when={problem()}>
        <span class="nb-problem">{problem()}</span>
      </Show>
    </span>
  );
}

const explain = (e: SnbtError) => t(`worlds.snbt_${e.reason}`, { at: e.at + 1, what: e.what });
const empty = (kind: TagKind): string => (kind === "string" ? "" : "0");

function AddDialog(props: { into: Node; close: () => void; done: (tag: Tag, name?: string) => Promise<void> }) {
  const named = props.into.kind === "compound";
  const forced = itemKindOf(props.into.kind) ?? (props.into.kind === "list" && props.into.itemKind && props.into.itemKind !== "end" ? props.into.itemKind : undefined);
  const [name, setName] = createSignal("");
  const [kind, setKind] = createSignal<TagKind>(forced ?? "int");
  const [value, setValue] = createSignal(empty(kind()));
  const taken = () => named && props.into.kids.some((k) => k.name === name());
  const bad = () => !isContainer(kind()) && check(kind(), value());
  const ok = () => (!named || (!!name() && !taken())) && !bad();
  const go = async () => {
    if (!ok()) return;
    props.close();
    await props.done({ kind: kind(), value: isContainer(kind()) ? [] : value() }, named ? name() : undefined);
  };
  return (
    <Dialog
      open
      width={460}
      title={t("worlds.nbtAddTitle", { name: props.into.name ?? t("worlds.nbtAll") })}
      onClose={props.close}
      footer={
        <>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="plus" disabled={!ok()} onClick={go}>
            {t("common.add")}
          </Button>
        </>
      }
    >
      <form class="col gap-l" onSubmit={(e) => (e.preventDefault(), void go())}>
        <Show when={named}>
          <div class="label">
            <span>{t("worlds.name")}</span>
            <TextField value={name()} onInput={setName} invalid={taken()} aria-label={t("worlds.name")} autofocus />
            <Show when={taken()}>
              <span class="hint" data-tone="danger">
                {t("worlds.nbtNameTaken")}
              </span>
            </Show>
          </div>
        </Show>
        <div class="label">
          <span>{t("worlds.nbtKind")}</span>
          <Select
            label={t("worlds.nbtKind")}
            value={kind()}
            disabled={!!forced}
            onChange={(k) => {
              setKind(k);
              if (check(k, value())) setValue(empty(k));
            }}
            options={KINDS.map((k) => ({ value: k, label: t(`worlds.kind_${k}`), hint: k.replace("_", " ") }))}
          />
        </div>
        <Show when={!isContainer(kind())}>
          <div class="label">
            <span>{t("worlds.nbtValue")}</span>
            <TextField value={value()} onInput={setValue} invalid={!!bad()} aria-label={t("worlds.nbtValue")} />
          </div>
        </Show>
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

function TextDialog(props: { title: string; text: string; kind: TagKind; root: boolean; close: () => void; done: (t: Tag) => void }) {
  const [text, setText] = createSignal(props.text);
  const parsed = createMemo(() => {
    try {
      const tag = parseSnbt(text());
      return props.root && tag.kind !== "compound" ? { error: t("worlds.nbtRootKind") } : { tag };
    } catch (e) {
      return { error: e instanceof SnbtError ? explain(e) : String(e), at: e instanceof SnbtError ? e.at : undefined };
    }
  });
  let area!: HTMLTextAreaElement;
  const go = () => {
    const tag = parsed().tag;
    if (!tag || text() === props.text) return props.close();
    props.close();
    props.done(tag);
  };
  return (
    <Dialog
      open
      width={760}
      title={props.title}
      onClose={props.close}
      footer={
        <>
          <span class="nb-check grow" data-bad={parsed().error ? "" : undefined}>
            <Icon name={parsed().error ? "circle-alert" : "circle-check"} size={17} />
            <Show when={parsed().error} fallback={t("worlds.nbtTextOk")}>
              <button
                type="button"
                onClick={() => {
                  const at = parsed().at ?? 0;
                  area.focus();
                  area.setSelectionRange(at, at + 1);
                }}
              >
                {parsed().error}
              </button>
            </Show>
          </span>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!parsed().tag} onClick={go}>
            {t("worlds.nbtApply")}
          </Button>
        </>
      }
    >
      <textarea
        ref={area}
        class="field mono nb-text"
        spellcheck={false}
        aria-label={props.title}
        value={text()}
        onInput={(e) => setText(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) go();
        }}
      />
    </Dialog>
  );
}

const CHANGE_TONE = { added: "ok", removed: "danger", changed: "info", renamed: "info" } as const;
const ChangeList = (props: { changes: { path: string; kind: string; before?: string | null; after?: string | null; node?: Node }[]; show?: (n: Node) => void }) => (
  <div class="nb-changes">
    <For each={props.changes}>
      {(c) => (
        <div class="nb-change" onClick={() => c.node && props.show?.(c.node)}>
          <Badge tone={CHANGE_TONE[c.kind as "added"]}>{t(`worlds.change_${c.kind}`)}</Badge>
          <div class="grow">
            <b class="mono">{c.path || t("worlds.nbtAll")}</b>
            <div class="nb-beforeafter mono">
              <Show when={c.before != null}>
                <del>{c.before || '""'}</del>
              </Show>
              <Show when={c.before != null && c.after != null}>
                <Icon name="arrow-right" size={14} class="muted" />
              </Show>
              <Show when={c.after != null}>
                <ins>{c.after || '""'}</ins>
              </Show>
            </div>
          </div>
        </div>
      )}
    </For>
  </div>
);

function Review(props: { changes: Change[]; close: () => void; save: () => Promise<void>; show: (n: Node) => void }) {
  return (
    <Dialog
      open
      width={680}
      title={t("worlds.nbtReviewTitle")}
      onClose={props.close}
      footer={
        <>
          <span class="hint grow">{t("worlds.nbtReviewHint")}</span>
          <Button onClick={props.close}>{t("worlds.nbtKeepEditing")}</Button>
          <Button tone="primary" icon="save" onClick={props.save}>
            {t("common.save")}
          </Button>
        </>
      }
    >
      <ChangeList changes={props.changes} show={props.show} />
    </Dialog>
  );
}

function History(props: { target: NbtTarget; locked: boolean; close: () => void; back: (n: number) => Promise<void> }) {
  const [list, setList] = createSignal<{ id: string; createdAt: number; label: string }[]>();
  const [open, setOpen] = createSignal<string>();
  const [diff, setDiff] = createSignal<{ id: string; changes: Parameters<typeof ChangeList>[0]["changes"]; more: boolean }>();
  void call("nbt.backups", props.target).then((l) => (setList(l), l[0] && look(l[0].id)), toastError);
  const look = async (id: string) => {
    if (open() === id) return setOpen();
    setOpen(id);
    try {
      const d = await call("nbt.diff", { ...props.target, backup: id, limit: 200 });
      if (open() === id) setDiff({ id, ...d });
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Dialog open width={680} title={t("worlds.nbtHistory")} onClose={props.close}>
      <p class="soft">{t("worlds.nbtHistoryBody")}</p>
      <Show when={list()} fallback={<Skeleton h="160px" />}>
        <div class="list nb-history">
          <For each={list()}>
            {(b, i) => (
              <div>
                <div class="list-row" data-hover onClick={() => look(b.id)}>
                  <Icon name={open() === b.id ? "chevron-down" : "chevron-right"} size={16} class="muted" />
                  <span class="grow">
                    <b>{t("worlds.nbtBefore", { when: dateTime(b.createdAt) })}</b>
                  </span>
                  <Button size="s" icon="undo-2" disabled={props.locked} onClick={(e) => (e.stopPropagation(), props.back(i() + 1))}>
                    {t("worlds.nbtGoBack")}
                  </Button>
                </div>
                <Show when={open() === b.id}>
                  <div class="nb-diff">
                    <span class="hint">{t("worlds.nbtSince")}</span>
                    <Show when={diff()?.id === b.id} fallback={<Skeleton h="44px" />}>
                      <Show when={diff()!.changes.length} fallback={<span class="hint">{t("worlds.nbtSame")}</span>}>
                        <ChangeList changes={diff()!.changes} />
                        <Show when={diff()!.more}>
                          <span class="hint">{t("worlds.nbtMoreChanges", { n: num(200) })}</span>
                        </Show>
                      </Show>
                    </Show>
                  </div>
                </Show>
              </div>
            )}
          </For>
        </div>
      </Show>
    </Dialog>
  );
}
