import { createEffect, createMemo, createSignal, For, lazy, Match, onCleanup, Show, Suspense, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import type { ContentEntry, ContentItem } from "../../../api/types";
import { copyText, openExternal, pickFiles, useFileDrop } from "../../../lib/files";
import { bytes, num, t } from "../../../lib/i18n";
import { navigate, query, segments, setQuery } from "../../../lib/router";
import { openFolder } from "../../../shell/actions";
import { Badge, Button, Checkbox, Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, SearchField, Segmented, Select, Skeleton, Switch as Toggle, toast, toastError, VirtualList } from "../../../ui/kit";
import { type InstData, useInst } from "../data";
import * as ops from "../ops";
import { EntryIcon, shortVersion, sourceName } from "../parts";
import { discover } from "../problems";
import { ProblemRow } from "../Overview";
import { mergePacks } from "../../tools/merge/from";
import { editCopy } from "../../tools/textures/model";
import { MoveDialog } from "./Move";
import { openVersions } from "./versions-state";

const Updates = lazy(() => import("./Updates"));
const GraphView = lazy(() => import("./Graph"));
const Overlaps = lazy(() => import("./Overlaps"));

type Kind = "mod" | "resourcepack" | "shaderpack" | "datapack";
const KINDS: Kind[] = ["mod", "resourcepack", "shaderpack", "datapack"];
const STATES = ["updates", "problems", "disabled", "client", "pack", "mine", "unknown"] as const;
type State = (typeof STATES)[number];
type Sort = "name" | "added" | "size" | "source";

export default function Content() {
  const sub = () => segments()[3] ?? "";
  return (
    <Suspense fallback={<Skeleton h="300px" r="18px" />}>
      <Switch fallback={<List />}>
        <Match when={sub() === "updates"}>
          <Updates />
        </Match>
        <Match when={sub() === "graph"}>
          <GraphView />
        </Match>
        <Match when={sub() === "overlaps"}>
          <Overlaps />
        </Match>
      </Switch>
    </Suspense>
  );
}

function List() {
  const d = useInst();
  const [text, setText] = createSignal("");
  const kind = () => (query().get("kind") as Kind | null) ?? undefined;
  const states = () => (query().get("show")?.split(",") ?? []) as State[];
  const sort = () => (query().get("sort") as Sort | null) ?? "name";
  const [picked, setPicked] = createSignal<ReadonlySet<string>>(new Set());
  const [moving, setMoving] = createSignal<ContentEntry[]>();
  const over = useFileDrop((paths) => void ops.addFiles(d, paths));
  const items = () => d.content() ?? [];
  const troubled = createMemo(() => new Set(d.problems().flatMap((p) => p.paths)));

  const has: Record<State, (i: ContentItem) => boolean> = {
    updates: (i) => !!d.updateFor(i.entry.path),
    problems: (i) => troubled().has(i.entry.path),
    disabled: (i) => !ops.enabledNow(d.id, i.entry),
    client: (i) => i.entry.side === "client",
    pack: (i) => !!i.entry.fromPack,
    mine: (i) => !i.entry.fromPack && !i.entry.dependency,
    unknown: (i) => !i.entry.origin,
  };
  const ofKind = createMemo(() => items().filter((i) => !kind() || i.entry.kind === kind()));
  const counts = createMemo(() => Object.fromEntries(STATES.map((s) => [s, ofKind().filter(has[s]).length])) as Record<State, number>);
  // Filters that would match everything or nothing are noise.
  const offered = createMemo(() => STATES.filter((s) => states().includes(s) || (counts()[s] > 0 && counts()[s] <= ofKind().length * 0.7)));
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    const list = ofKind().filter(
      (i) => states().every((s) => has[s]?.(i) ?? true) && (!f || `${i.entry.name} ${i.entry.path} ${(i.entry.modIds ?? []).join(" ")} ${(i.entry.authors ?? []).join(" ")} ${i.description}`.toLowerCase().includes(f)),
    );
    const by = sort();
    const name = (a: ContentItem, b: ContentItem) => a.entry.name.localeCompare(b.entry.name);
    return list.sort((a, b) =>
      by === "added" ? (b.entry.addedAt ?? 0) - (a.entry.addedAt ?? 0) || name(a, b) : by === "size" ? b.entry.size - a.entry.size : by === "source" ? (a.entry.origin?.provider ?? "~").localeCompare(b.entry.origin?.provider ?? "~") || name(a, b) : name(a, b),
    );
  });
  const chosen = createMemo(() => shown().filter((i) => picked().has(i.entry.path)).map((i) => i.entry));

  // Click selects one, shift extends from the last one, like in a file manager.
  let anchor = "";
  const pick = (path: string, on: boolean, shift: boolean) => {
    const list = shown().map((i) => i.entry.path);
    const [a, b] = [list.indexOf(anchor), list.indexOf(path)];
    setPicked((s) => {
      const next = new Set(s);
      const range = shift && a >= 0 ? list.slice(Math.min(a, b), Math.max(a, b) + 1) : [path];
      for (const p of range) on ? next.add(p) : next.delete(p);
      return next;
    });
    anchor = path;
  };
  const clear = () => setPicked(new Set<string>());
  const key = (e: KeyboardEvent) => {
    const typing = (e.target as Element).closest?.("input, textarea");
    if (e.key === "Escape" && picked().size && !document.querySelector(".popover, .dialog")) clear();
    if (typing) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a" && shown().length) {
      e.preventDefault();
      setPicked(new Set(shown().map((i) => i.entry.path)));
    }
    if (e.key === "Delete" && chosen().length) void removeChosen();
  };
  addEventListener("keydown", key);
  onCleanup(() => removeEventListener("keydown", key));
  // Files that went away must not stay selected.
  createEffect(() => {
    const here = new Set(items().map((i) => i.entry.path));
    setPicked((s) => ([...s].every((p) => here.has(p)) ? s : new Set([...s].filter((p) => here.has(p)))));
  });

  const removeChosen = async () => (await ops.remove(d, chosen())) && clear();
  const toggleState = (s: State) => {
    const next = states().includes(s) ? states().filter((x) => x !== s) : [...states(), s];
    setQuery({ show: next.join(",") || null });
  };
  const choose = async () => ops.addFiles(d, await pickFiles({ title: t("instance.addFiles"), extensions: ["jar", "zip", "litemod"] }));
  const kinds = createMemo(() => KINDS.map((k) => ({ k, n: items().filter((i) => i.entry.kind === k).length })));
  const packs = createMemo(() => items().filter((i) => i.entry.kind === "resourcepack").map((i) => i.entry));
  const allPicked = () => shown().length > 0 && shown().every((i) => picked().has(i.entry.path));

  return (
    <div class="ins-content">
      <div class="ins-tools">
        <Segmented
          label={t("instance.kinds")}
          value={kind() ?? "all"}
          onChange={(k) => setQuery({ kind: k === "all" ? null : k, show: null })}
          options={[{ value: "all", label: t("common.all") }, ...kinds().filter((x) => x.n || x.k === kind()).map(({ k, n }) => ({ value: k as string, label: `${t(`instance.kind_${k}`)} ${num(n)}` }))]}
        />
        <span class="grow" />
        <MenuButton
          icon="microscope"
          tone="ghost"
          tip={t("instance.expertViews")}
          items={() => [
            { title: t("instance.expertViews") },
            { label: t("instance.graph"), icon: "waypoints", onSelect: () => navigate(d.at("content/graph")) },
            { label: t("instance.overlaps"), icon: "layers", onSelect: () => navigate(d.at("content/overlaps")) },
            { separator: true },
            { label: t("instance.copyList"), icon: "clipboard", onSelect: () => copyList(items().map((i) => i.entry)) },
            { label: t("instance.identifyAll"), icon: "fingerprint", disabled: !items().some((i) => !i.entry.origin), onSelect: () => ops.identify(d) },
            { label: t("common.openFolder"), icon: "folder-open", onSelect: () => openFolder(d.id, FOLDER[kind() ?? "mod"]) },
          ]}
        />
        <Show when={kind() === "resourcepack"}>
          <Button icon="paintbrush" onClick={() => navigate(`/tools/textures?new=1&instance=${encodeURIComponent(d.id)}`)}>
            {t("instance.createPack")}
          </Button>
          <Show when={packs().length > 1}>
            <Button icon="layers" onClick={() => mergePacks(d.id, packs().filter((e) => ops.enabledNow(d.id, e)).length > 1 ? packs().filter((e) => ops.enabledNow(d.id, e)) : packs())}>
              {t("instance.mergePacks")}
            </Button>
          </Show>
        </Show>
        <Button icon="file-plus" tip={kind() === "resourcepack" ? t("instance.addFile") : undefined} onClick={choose}>
          {kind() === "resourcepack" ? undefined : t("instance.addFile")}
        </Button>
        <Button tone="primary" icon="plus" onClick={() => discover(d.id, kind() ?? "mod")}>
          {t("instance.browse")}
        </Button>
      </div>

      <Show when={d.content()} fallback={<Show when={d.content.error()} fallback={<Loading />}><ErrorNote error={d.content.error()} retry={d.content.refetch} /></Show>}>
        <Show when={items().length} fallback={<Nothing d={d} choose={choose} />}>
          <Notices d={d} />
          <div class="ins-filter">
            <Checkbox checked={allPicked() ? true : chosen().length ? "mixed" : false} label={t("instance.selectAll")} onChange={(on) => (on ? setPicked(new Set(shown().map((i) => i.entry.path))) : clear())} />
            <SearchField value={text()} onInput={setText} placeholder={t("instance.searchContent", { count: ofKind().length })} fieldClass="ins-search" size="s" />
            <div class="ins-chips">
              <For each={offered()}>
                {(s) => (
                  <button type="button" class="chip" aria-pressed={states().includes(s)} onClick={() => toggleState(s)}>
                    {t(`instance.show_${s}`)} <span class="num">{num(counts()[s])}</span>
                  </button>
                )}
              </For>
            </div>
            <Select
              size="s"
              icon="arrow-down-up"
              label={t("instance.sort")}
              value={sort()}
              onChange={(v) => setQuery({ sort: v === "name" ? null : v })}
              options={(["name", "added", "size", "source"] as Sort[]).map((v) => ({ value: v, label: t(`instance.sort_${v}`) }))}
            />
          </div>
          <Show
            when={shown().length}
            fallback={
              <Empty
                icon="search"
                title={t("common.noResults")}
                actions={
                  <>
                    <Button onClick={() => (setText(""), setQuery({ show: null, kind: null }))}>{t("instance.clearFilters")}</Button>
                    <Show when={text().trim()}>
                      <Button tone="soft" icon="compass" onClick={() => discover(d.id, kind() ?? "mod", text().trim())}>
                        {t("instance.searchOnline", { text: text().trim() })}
                      </Button>
                    </Show>
                  </>
                }
              />
            }
          >
            <div class="list ins-items" role="list">
              <VirtualList items={shown()} rowHeight={62} overscan={6}>
                {(i) => <Row d={d} item={i} picked={picked().has(i.entry.path)} picking={picked().size > 0} trouble={troubled().has(i.entry.path)} chosen={chosen} onPick={pick} onMove={(e) => setMoving([e])} />}
              </VirtualList>
            </div>
          </Show>
        </Show>
      </Show>

      <Show when={chosen().length}>
        <div class="ins-bulk" role="toolbar" aria-label={t("common.selected", { count: chosen().length })}>
          <b class="num">{t("common.selected", { count: chosen().length })}</b>
          <span class="grow" />
          <Button size="s" tone="ghost" icon="power" onClick={() => ops.toggle(d, chosen(), !chosen().every((e) => e.enabled))}>
            {t(chosen().every((e) => e.enabled) ? "common.disable" : "common.enable")}
          </Button>
          <Show when={chosen().some((e) => d.updateFor(e.path))}>
            <Button size="s" tone="ghost" icon="download" onClick={() => ops.update(d, chosen().filter((e) => d.updateFor(e.path)).map((e) => e.path))}>
              {t("common.update")}
            </Button>
          </Show>
          <Show when={chosen().length > 1 && chosen().every((e) => e.kind === "resourcepack")}>
            <Button size="s" tone="soft" icon="layers" onClick={() => mergePacks(d.id, chosen())}>
              {t("instance.mergeThese")}
            </Button>
          </Show>
          <Button size="s" tone="ghost" icon="arrow-left-right" onClick={() => void setMoving(chosen())}>
            {t("instance.moveTo")}
          </Button>
          <MenuButton
            size="s"
            tone="ghost"
            icon="ellipsis"
            tip={t("common.more")}
            items={() => [
              { label: t("common.enable"), icon: "circle-check", onSelect: () => ops.toggle(d, chosen(), true) },
              { label: t("common.disable"), icon: "power", onSelect: () => ops.toggle(d, chosen(), false) },
              { label: t("instance.pin"), icon: "pin", onSelect: () => ops.pin(d, chosen(), true) },
              { label: t("instance.unpin"), icon: "pin-off", onSelect: () => ops.pin(d, chosen(), false) },
              { label: t("instance.copyList"), icon: "clipboard", onSelect: () => copyList(chosen()) },
            ]}
          />
          <Button size="s" tone="danger" icon="trash-2" onClick={removeChosen}>
            {t("common.remove")}
          </Button>
          <Button size="s" tone="ghost" icon="x" tip={t("instance.clearSelection")} onClick={clear} />
        </div>
      </Show>
      <Show when={over()}>
        <Portal>
          <div class="ins-drop">
            <div class="dropzone" data-over="">
              <Icon name="file-down" size={34} />
              <b>{t("instance.dropHere", { name: d.inst().name })}</b>
            </div>
          </div>
        </Portal>
      </Show>
      <Show when={moving()}>{(list) => <MoveDialog d={d} entries={list()} onClose={() => setMoving()} />}</Show>
    </div>
  );
}

const FOLDER: Record<Kind, string> = { mod: "mods", resourcepack: "resourcepacks", shaderpack: "shaderpacks", datapack: "datapacks" };

const Loading = () => (
  <div class="list">
    <For each={Array.from({ length: 7 })}>
      {() => (
        <div class="list-row">
          <Skeleton h="38px" w="38px" r="10px" />
          <div class="grow col" style={{ gap: "6px" }}>
            <Skeleton h="13px" w="180px" />
            <Skeleton h="11px" w="300px" />
          </div>
        </div>
      )}
    </For>
  </div>
);

function Nothing(props: { d: InstData; choose: () => void }) {
  const vanilla = () => !props.d.inst().loader;
  return (
    <Empty
      icon="blocks"
      title={t(vanilla() ? "instance.emptyVanilla" : "instance.emptyMods")}
      actions={
        <>
          <Show when={vanilla()} fallback={<Button tone="soft" icon="compass" onClick={() => discover(props.d.id)}>{t("instance.browseMods")}</Button>}>
            <Button tone="soft" icon="wrench" onClick={() => navigate(props.d.at("settings/version"))}>
              {t("instance.addLoader")}
            </Button>
            <Button icon="palette" onClick={() => discover(props.d.id, "resourcepack")}>
              {t("instance.browsePacks")}
            </Button>
          </Show>
          <Button icon="file-plus" onClick={props.choose}>
            {t("instance.addFile")}
          </Button>
        </>
      }
    >
      {t(vanilla() ? "instance.emptyVanillaBody" : "instance.emptyModsBody")}
    </Empty>
  );
}

/** What needs fixing and what could be newer, in one line until somebody wants to know more. */
function Notices(props: { d: InstData }) {
  const d = props.d;
  const [open, setOpen] = createSignal(false);
  const list = () => d.problems().filter((p) => p.paths.length || p.id === "shaders");
  return (
    <Show when={list().length || d.updatable().length}>
      <div class="list ins-notices">
        <header>
          <Show when={list().length}>
            <button type="button" class="ins-problems-head" aria-expanded={open()} onClick={() => setOpen(!open())}>
              <Icon name="circle-alert" />
              <b class="grow truncate">{t("instance.problemsFound", { count: list().length })}</b>
              <span class="muted">{t(open() ? "instance.hide" : "instance.fixThem")}</span>
              <Icon name={open() ? "chevron-up" : "chevron-down"} size={17} />
            </button>
          </Show>
          <Show when={d.updatable().length}>
            <div class="ins-update-bar">
              <Icon name="download" />
              <b class="grow truncate">{t("instance.updatesReady", { count: d.updatable().length })}</b>
              <Button size="s" tone="ghost" onClick={() => navigate(d.at("content/updates"))}>
                {t("instance.whatsNew")}
              </Button>
              <Button size="s" tone="soft" onClick={() => ops.update(d)}>
                {t("instance.updateAll")}
              </Button>
            </div>
          </Show>
        </header>
        <Show when={open()}>
          <For each={list()}>{(p) => <ProblemRow p={p} />}</For>
        </Show>
      </div>
    </Show>
  );
}

export async function copyList(entries: ContentEntry[]) {
  const url = (e: ContentEntry) => {
    const o = e.origin;
    return o?.provider === "modrinth" ? ` https://modrinth.com/project/${o.slug ?? o.projectId}` : "";
  };
  await copyText(entries.map((e) => `${e.name} ${e.version ?? ""}${url(e)}`.trim()).join("\n"));
  toast({ tone: "ok", title: t("instance.listCopied", { count: entries.length }) });
}

export function rowMenu(d: InstData, i: ContentItem, onMove?: (e: ContentEntry) => void, chosen: ContentEntry[] = []): MenuEntry[] {
  const e = i.entry;
  // A right click on one of several chosen packs is about all of them.
  const packs = chosen.length > 1 && chosen.includes(e) && chosen.every((x) => x.kind === "resourcepack") ? chosen : [e];
  const up = d.updateFor(e.path);
  return [
    { label: t(e.enabled ? "common.disable" : "common.enable"), icon: "power", onSelect: () => ops.toggle(d, [e], !e.enabled) },
    up && { label: t("instance.updateTo", { version: shortVersion(up.version.number, d.inst().mcVersion) }), icon: "download", onSelect: () => ops.update(d, [e.path]) },
    e.origin
      ? { label: t("instance.changeVersion"), icon: "replace", onSelect: () => openVersions(e.path) }
      : { label: t("instance.identify"), icon: "fingerprint", onSelect: () => ops.identify(d, [e.path]) },
    { label: t(e.pinned ? "instance.unpin" : "instance.pin"), icon: e.pinned ? "pin-off" : "pin", onSelect: () => ops.pin(d, [e], !e.pinned) },
    e.kind === "resourcepack" && { separator: true },
    e.kind === "resourcepack" && { label: packs.length > 1 ? t("instance.mergeCount", { count: packs.length }) : t("instance.mergeWith"), icon: "layers", onSelect: () => mergePacks(d.id, packs) },
    e.kind === "resourcepack" && { label: t("instance.editCopy"), icon: "paintbrush", onSelect: () => editCopy(e.path.split("/").pop()!, { instance: d.id, name: e.name }).catch(toastError) },
    { separator: true },
    !!e.origin && { label: t("instance.aboutMod"), icon: "info", onSelect: () => navigate(`/project/${e.origin!.provider}/${encodeURIComponent(e.origin!.slug ?? e.origin!.projectId)}?instance=${encodeURIComponent(d.id)}`) },
    !!i.homepage?.startsWith("https://") && { label: t("instance.website"), icon: "external-link", onSelect: () => openExternal(i.homepage!) },
    e.kind === "mod" && { label: t("instance.whoNeeds"), icon: "waypoints", onSelect: () => navigate(`${d.at("content/graph")}?mod=${encodeURIComponent(e.modIds?.[0] ?? "")}`) },
    !!onMove && { label: t("instance.moveTo"), icon: "arrow-left-right", onSelect: () => onMove(e) },
    { separator: true },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => ops.remove(d, [e]) },
  ];
}

function Row(props: { d: InstData; item: ContentItem; picked: boolean; picking: boolean; trouble: boolean; chosen: () => ContentEntry[]; onPick: (path: string, on: boolean, shift: boolean) => void; onMove: (e: ContentEntry) => void }) {
  const e = () => props.item.entry;
  const up = () => props.d.updateFor(e().path);
  const on = () => ops.enabledNow(props.d.id, e());
  const mc = () => props.d.inst().mcVersion;
  const about = () => props.item.description.split("\n")[0] || (e().authors ?? []).join(", ") || e().path.split("/").pop();
  return (
    <div
      class="ins-row"
      role="listitem"
      data-part="content-row"
      data-off={on() ? undefined : ""}
      data-picked={props.picked ? "" : undefined}
      onContextMenu={(ev) => openMenu(ev, rowMenu(props.d, props.item, props.onMove, props.chosen()))}
      onClick={(ev) => {
        if ((ev.target as Element).closest("button")) return;
        if (props.picking || ev.shiftKey || ev.ctrlKey || ev.metaKey) props.onPick(e().path, !props.picked || ev.shiftKey, ev.shiftKey);
      }}
    >
      <Checkbox checked={props.picked} label={t("instance.select", { name: e().name })} onChange={(v, ev) => props.onPick(e().path, v, ev.shiftKey)} />
      <EntryIcon url={props.item.iconUrl} name={e().name} kind={e().kind} size={38} />
      <div class="ins-row-text">
        <div class="row gap-s">
          <b class="truncate">{e().name}</b>
          <Show when={props.trouble}>
            <Badge tone="danger" icon="circle-alert">{t("instance.b_problem")}</Badge>
          </Show>
          <Show when={e().pinned}>
            <Badge icon="pin" tip={t("instance.pinnedTip")}>{t("instance.b_pinned")}</Badge>
          </Show>
          <Show when={e().dependency}>
            <Badge tip={t("instance.libraryTip")}>{t("instance.b_library")}</Badge>
          </Show>
          <Show when={e().fromPack}>
            <Badge icon="package" tip={t("instance.packTip")}>{t("instance.b_pack")}</Badge>
          </Show>
          <Show when={props.item.performance === "improves"}>
            <Badge tone="ok" icon="zap" tip={t("instance.fasterTip")}>{t("instance.b_faster")}</Badge>
          </Show>
        </div>
        <span class="muted truncate">{about()}</span>
      </div>
      <div class="ins-row-version">
        <span class="truncate num" title={e().version}>
          {shortVersion(e().version ?? "", mc())}
        </span>
        <Show when={up()} fallback={<span class="muted truncate">{e().origin ? sourceName(e().origin!.provider) : t("instance.fromFile")} · {bytes(e().size)}</span>}>
          {(u) => (
            <button type="button" class="ins-up truncate" title={u().version.number} onClick={() => void ops.update(props.d, [e().path])}>
              <Icon name="arrow-up" size={13} />
              {shortVersion(u().version.number, mc())}
            </button>
          )}
        </Show>
      </div>
      <Toggle checked={on()} label={t(on() ? "instance.switchOff" : "instance.switchOn", { name: e().name })} onChange={(v) => ops.toggle(props.d, [e()], v)} />
      <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={() => rowMenu(props.d, props.item, props.onMove, props.chosen())} />
    </div>
  );
}
