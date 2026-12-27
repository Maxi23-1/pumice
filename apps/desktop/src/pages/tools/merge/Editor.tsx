// One merge project: packs on the left in order, every file and its winner on the right.
import { createEffect, createMemo, createSignal, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { useFileDrop } from "../../../lib/files";
import { bytes, compact, num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { query, setQuery } from "../../../lib/router";
import { useCommands } from "../../../shell/CommandPalette";
import { Badge, Button, Callout, Empty, ErrorNote, Icon, type MenuEntry, MenuButton, openMenu, prompt, SearchField, Segmented, Select, Skeleton, Switch as Toggle, Setting, Tabs, TextField, toastError, tooltip, useWidth, VirtualList } from "../../../ui/kit";
import type { RespackWarning } from "../../../api/types";
import { Reorder, ToolHead } from "../parts";
import { BuildDialog } from "./BuildDialog";
import { Compare, widerChoices } from "./Compare";
import { assetName, assetPlace, CATEGORIES, createMerge, type Merge, packName, type View } from "./model";
import { Easy } from "./Easy";
import { PackPicker } from "./PackPicker";
import { PackIcon, PackPicture } from "./parts";
import { Thumb } from "./Texture";

type Tab = "easy" | "files" | "choices" | "notes" | "result";

export function Editor(props: { id: string }) {
  const m = createMerge(() => props.id);
  const [picking, setPicking] = createSignal(query().has("add"));
  const [building, setBuilding] = createSignal<{ now?: { instance?: string } }>();
  const stopPicking = () => {
    setPicking(false);
    setQuery({ add: null });
  };
  const p = m.project;
  const tab = () => (query().get("tab") ?? "easy") as Tab;
  const formats = useQuery("respack.formats");
  const versions = createMemo(() => {
    const list = (formats() ?? []).flatMap((f) => [...f.versions].reverse());
    const now = p()?.target.mcVersion;
    return (now && !list.includes(now) ? [now, ...list] : list).map((v) => ({ value: v, label: v }));
  });
  const over = useFileDrop((paths) => p() && void m.addSources(paths).catch(toastError));
  const rename = async () => {
    const name = await prompt({ title: t("tools.merge.renameTitle"), label: t("shell.name"), value: p()!.name, confirm: t("common.rename") });
    if (name) await m.rename(name);
  };
  const ready = () => !!p()?.sources?.length;
  const serious = () => (m.plan()?.warnings ?? []).filter((w) => w.severity !== "info").length;

  useCommands(() => [
    { id: "merge:build", title: t("tools.merge.build"), group: t("tools.merge.title"), icon: "hammer", run: () => ready() && setBuilding({}) },
    { id: "merge:add", title: t("tools.merge.addPacks"), group: t("tools.merge.title"), icon: "plus", run: () => setPicking(true) },
  ]);
  onMount(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z" && !(e.target as Element).closest("input, textarea") && m.canUndo()) {
        e.preventDefault();
        void m.undo();
      }
    };
    addEventListener("keydown", key);
    onCleanup(() => removeEventListener("keydown", key));
  });

  return (
    <Show
      when={!m.missing()}
      fallback={
        <>
          <ToolHead title={t("tools.merge.title")} back="/tools/merge" />
          <Empty icon="layers" title={t("tools.merge.gone")} />
        </>
      }
    >
      <ToolHead
        back="/tools/merge"
        title={
          <button type="button" class="mg-title" disabled={!p()} onClick={rename} aria-label={t("tools.merge.renameTitle")}>
            <span class="truncate">{p()?.name ?? " "}</span>
            <Icon name="pencil" size={16} />
          </button>
        }
        end={
          <>
            <Button icon="undo-2" tip={t("tools.merge.undo")} disabled={!m.canUndo()} onClick={() => m.undo()} />
            <Select icon="box" label={t("tools.merge.target")} value={p()?.target.mcVersion ?? undefined} options={versions()} onChange={(v) => void m.retarget(v)} searchable />
            <Show when={tab() !== "easy"}>
              <Button icon="wand" onClick={() => setQuery({ tab: null })}>
                {t("tools.merge.simple")}
              </Button>
              <Button tone="primary" icon="hammer" disabled={!ready()} onClick={() => void setBuilding({})}>
                {t("tools.merge.build")}
              </Button>
            </Show>
          </>
        }
      />
      <Show when={p()} fallback={<Loading error={m.error()} retry={m.retry} />}>
        <div class="mg-wrap">
          <div class="mg" data-over={over() ? "" : undefined}>
            <Packs merge={m} onAdd={() => setPicking(true)} />
            <section class="mg-main">
              <Show
                when={ready()}
                fallback={
                  <div class="card">
                    <Empty
                      icon="layers"
                      title={t("tools.merge.emptyTitle")}
                      actions={
                        <Button tone="primary" icon="plus" onClick={() => void setPicking(true)}>
                          {t("tools.merge.choosePacks")}
                        </Button>
                      }
                    >
                      {t("tools.merge.emptyHint")}
                    </Empty>
                  </div>
                }
              >
                <Show
                  when={tab() !== "easy"}
                  fallback={<Easy merge={m} tile={(i) => <Sample merge={m} index={i} />} onAdd={() => setPicking(true)} onCustomise={(tab) => setQuery({ tab })} onBuild={(now) => setBuilding({ now })} />}
                >
                  <Tabs<Tab>
                    label={t("tools.merge.title")}
                    value={tab()}
                    onChange={(v) => setQuery({ tab: v })}
                    tabs={[
                      { value: "files", label: t("tools.merge.tabFiles") },
                      { value: "choices", label: t("tools.merge.tabChoices"), badge: m.choices().length + (p()!.excluded?.length ?? 0) ? <span class="badge num">{num(m.choices().length + (p()!.excluded?.length ?? 0))}</span> : undefined },
                      { value: "notes", label: t("tools.merge.tabNotes"), badge: m.plan()?.warnings.length ? <span class="badge num" data-tone={serious() ? "warn" : undefined}>{num(m.plan()!.warnings.length)}</span> : undefined },
                      { value: "result", label: t("tools.merge.tabResult") },
                    ]}
                  />
                  <Switch>
                    <Match when={tab() === "files"}>
                      <Files merge={m} />
                    </Match>
                    <Match when={tab() === "choices"}>
                      <Choices merge={m} />
                    </Match>
                    <Match when={tab() === "notes"}>
                      <Notes merge={m} />
                    </Match>
                    <Match when={tab() === "result"}>
                      <Result merge={m} />
                    </Match>
                  </Switch>
                </Show>
              </Show>
            </section>
          </div>
        </div>
      </Show>
      <Show when={picking()}>
        <PackPicker instance={p()?.instance ?? undefined} mcVersion={p()?.target.mcVersion} have={(p()?.sources ?? []).map((s) => s.path)} onClose={stopPicking} onAdd={(paths) => m.addSources(paths)} />
      </Show>
      <Show when={building()}>
        <BuildDialog merge={m} now={building()!.now} onClose={() => setBuilding()} />
      </Show>
    </Show>
  );
}

const Loading = (props: { error: unknown; retry: () => void }) => (
  <Show when={!props.error} fallback={<ErrorNote error={props.error} retry={props.retry} />}>
    <div class="mg-wrap">
      <div class="mg">
        <Skeleton h="330px" r="18px" />
        <Skeleton h="520px" r="18px" />
      </div>
    </div>
  </Show>
);

// ---- the packs -----------------------------------------------------------------------------

const ROW = 66;

function Packs(props: { merge: Merge; onAdd: () => void }) {
  const m = props.merge;
  const sources = () => m.project()?.sources ?? [];
  const info = (id: string) => m.plan()?.sources.find((s) => s.id === id);
  const menu = (i: number): MenuEntry[] => [
    { label: t("tools.merge.toTop"), icon: "arrow-up", disabled: i === 0, onSelect: () => m.move(i, 0) },
    { label: t("tools.merge.moveUp"), icon: "chevron-up", disabled: i === 0, onSelect: () => m.move(i, i - 1) },
    { label: t("tools.merge.moveDown"), icon: "chevron-down", disabled: i === sources().length - 1, onSelect: () => m.move(i, i + 1) },
    { separator: true },
    { label: t("tools.merge.removePack"), icon: "x", tone: "danger", onSelect: () => m.removeSource(i) },
  ];
  return (
    <aside class="mg-side">
      <div class="card mg-packs">
        <header>
          <b>{t("tools.merge.yourPacks")}</b>
          <Button size="s" tone="soft" icon="plus" onClick={props.onAdd}>
            {t("common.add")}
          </Button>
        </header>
        <Show when={sources().length} fallback={<p class="muted mg-side-hint">{t("tools.merge.noPacks")}</p>}>
          <p class="muted mg-side-hint">{t("tools.merge.topWins")}</p>
          <Reorder items={sources()} rowHeight={ROW} label={t("tools.merge.yourPacks")} onMove={(a, b) => void m.move(a, b)}>
            {(s, i, grip) => {
              const x = () => info(s.id);
              const only = () => m.filter().source === i();
              return (
                <div class="mg-source" data-on={only() ? "" : undefined} onContextMenu={(e) => openMenu(e, menu(i()))}>
                  <button type="button" class="tl-cover" aria-pressed={only()} aria-label={t("tools.merge.showOnly", { name: packName(s.name) })} onClick={() => m.setFilter({ source: only() ? undefined : i() })} />
                  <button type="button" class="mg-grip" data-grip aria-label={t("tools.merge.grip", { name: packName(s.name) })} {...grip}>
                    <Icon name="grip-vertical" />
                  </button>
                  <PackPicture url={x()?.iconUrl} size={42} n={i() + 1} />
                  <div class="grow">
                    <b class="truncate">{packName(s.name)}</b>
                    <Show when={x()} fallback={<Skeleton h="8px" w="70%" />}>
                      {(v) => (
                        <>
                          <span class="muted num truncate">{v().files ? t("tools.merge.usedOf", { used: v().used, files: v().files }) : t("tools.merge.nothingUsed")}</span>
                          <span class="mg-meter">
                            <i style={{ transform: `scaleX(${v().files ? v().used / v().files : 0})` }} />
                          </span>
                        </>
                      )}
                    </Show>
                  </div>
                  <Show when={x() && ["too_old", "too_new", "rejected"].includes(x()!.compat)}>
                    <span class="mg-compat" ref={(el) => tooltip(el, () => t(`tools.merge.compat_${x()!.compat}`))}>
                      <Icon name="triangle-alert" size={16} />
                    </span>
                  </Show>
                  <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(i())} />
                </div>
              );
            }}
          </Reorder>
        </Show>
      </div>
      <Show when={m.plan() && sources().length > 0}>
        <dl class="mg-totals num">
          <div>
            <dt>{t("tools.merge.totalFiles")}</dt>
            <dd>{num(m.plan()!.totals.files)}</dd>
          </div>
          <div>
            <dt>{t("tools.merge.totalSize")}</dt>
            <dd>{bytes(m.plan()!.totals.bytes)}</dd>
          </div>
          <div>
            <dt>{t("tools.merge.totalCombined")}</dt>
            <dd>{num(m.plan()!.totals.merged)}</dd>
          </div>
        </dl>
      </Show>
    </aside>
  );
}

// ---- the files -----------------------------------------------------------------------------

function Files(props: { merge: Merge }) {
  const m = props.merge;
  const [text, setText] = createSignal(m.filter().text);
  const [open, setOpen] = createSignal<number>();
  const [ref, width] = useWidth();
  let timer: ReturnType<typeof setTimeout>;
  onCleanup(() => clearTimeout(timer));
  const search = (v: string) => {
    setText(v);
    clearTimeout(timer);
    timer = setTimeout(() => m.setFilter({ text: v.trim() }), 180);
  };
  const plan = m.plan;
  const f = m.filter;
  const count = (v: View) => {
    const x = plan()?.totals;
    return x ? { conflict: x.conflicts, merged: x.merged, all: x.files, left_out: x.leftOut }[v] : 0;
  };
  // Kinds only carry numbers for conflicts and for everything.
  const kinds = createMemo(() => {
    const by = new Map((plan()?.categories ?? []).map((c) => [c.category, c]));
    return CATEGORIES.flatMap((c) => {
      const x = by.get(c.id);
      const n = x ? (f().view === "conflict" ? x.conflicts : x.files) : 0;
      return n ? [{ ...c, n }] : [];
    });
  });
  const total = () => plan()?.total ?? 0;
  const list = createMemo(() => Array.from({ length: total() }, (_, i) => i));
  const columns = () => Math.max(1, Math.floor((width() + 10) / 262));
  const sourceName = () => packName(plan()?.sources[f().source ?? -1]?.name ?? "");

  return (
    <div class="mg-files" ref={ref}>
      <div class="mg-tools">
        <div class="mg-views">
          <Segmented<View>
            label={t("tools.merge.show")}
            value={f().view}
            onChange={(view) => m.setFilter({ view, category: undefined })}
            options={(["conflict", "merged", "all", "left_out"] as const).map((v) => ({ value: v, label: plan() ? `${t(`tools.merge.view_${v}`)} · ${compact(count(v))}` : t(`tools.merge.view_${v}`) }))}
          />
        </div>
        <SearchField value={text()} onInput={search} placeholder={t("tools.merge.search")} fieldClass="grow" />
      </div>
      <p class="muted">{t(`tools.merge.explain_${f().view}`)}</p>
      <div class="mg-kinds">
        <Show when={f().source !== undefined}>
          <button type="button" class="chip" aria-pressed="true" onClick={() => m.setFilter({ source: undefined })}>
            <Icon name="x" />
            {t("tools.merge.onlyFrom", { name: sourceName() })}
          </button>
        </Show>
        <Show when={f().view === "conflict" || f().view === "all"}>
          <For each={kinds()}>
            {(c) => (
              <button type="button" class="chip num" aria-pressed={f().category === c.id} onClick={() => m.setFilter({ category: f().category === c.id ? undefined : c.id })}>
                <Icon name={c.icon} />
                {t(`tools.merge.cat_${c.id}`)}
                <span class="muted">{compact(c.n)}</span>
              </button>
            )}
          </For>
        </Show>
      </div>

      <Show when={!m.error()} fallback={<ErrorNote error={m.error()} retry={m.retry} />}>
        <Show
          when={plan()}
          fallback={
            <div class="mg-grid-loading">
              <For each={[1, 2, 3, 4, 5, 6, 7, 8, 9]}>{() => <Skeleton h="92px" r="14px" />}</For>
            </div>
          }
        >
          <Show
            when={total() > 0}
            fallback={
              <Empty icon={f().text ? "search" : f().view === "conflict" ? "circle-check" : "layers"} title={f().text || f().category || f().source !== undefined ? t("common.noResults") : t(`tools.merge.none_${f().view}`)}>
                {f().text || f().category || f().source !== undefined ? undefined : t(`tools.merge.noneHint_${f().view}`)}
              </Empty>
            }
          >
            <VirtualList items={list()} rowHeight={92} gap={10} columns={columns()} overscan={3}>
              {(i) => <Tile merge={m} index={i} onOpen={() => setOpen(i)} />}
            </VirtualList>
          </Show>
        </Show>
      </Show>
      <Show when={open() !== undefined}>
        <Compare merge={m} index={open()!} total={total()} onIndex={setOpen} onClose={() => setOpen()} />
      </Show>
    </div>
  );
}

/** One conflict with its comparison, for the short way. */
function Sample(props: { merge: Merge; index: number }) {
  const [open, setOpen] = createSignal<number>();
  return (
    <>
      <Tile merge={props.merge} index={props.index} onOpen={() => setOpen(props.index)} />
      <Show when={open() !== undefined}>
        <Compare merge={props.merge} index={open()!} total={props.merge.plan()?.total ?? 0} onIndex={setOpen} onClose={() => setOpen()} />
      </Show>
    </>
  );
}

function Tile(props: { merge: Merge; index: number; onOpen: () => void }) {
  const m = props.merge;
  createEffect(() => m.need(props.index));
  const a = () => m.row(props.index);
  const [peek, setPeek] = createSignal<number>();
  const shown = () => {
    const x = a()!;
    return x.candidates.find((c) => c.source === (peek() ?? x.winners[0])) ?? x.candidates[0];
  };
  const menu = (): MenuEntry[] => {
    const x = a()!;
    const w = x.winners[0];
    return [
      { label: t("tools.merge.compare"), icon: "columns-2", onSelect: props.onOpen },
      ...(x.state === "conflict" && w !== undefined ? widerChoices(m, x, w) : []),
      { separator: true },
      x.state === "left_out"
        ? { label: t("tools.merge.putBack"), icon: "undo-2", disabled: !(m.project()?.excluded ?? []).includes(x.path), onSelect: () => m.exclude(x.path, false) }
        : { label: t("tools.merge.leaveOut"), icon: "eye-off", onSelect: () => m.exclude(x.path, true) },
    ];
  };
  return (
    <Show when={a()} fallback={<Skeleton h="92px" r="14px" />}>
      {(x) => (
        <div class="mg-tile" data-part="merge-file" data-out={x().state === "left_out" ? "" : undefined} data-ruled={x().rule != null ? "" : undefined} onContextMenu={(e) => openMenu(e, menu())} onPointerLeave={() => setPeek()}>
          <button type="button" class="tl-cover" aria-label={`${assetName(x().path)}, ${assetPlace(x())}`} onClick={props.onOpen} />
          <Thumb candidate={shown()} category={x().category} size={68} />
          <div class="grow">
            <b class="truncate">{assetName(x().path)}</b>
            <span class="muted truncate">
              <Show when={peek() !== undefined} fallback={x().state === "left_out" ? t(`tools.merge.out_${x().leftOut ?? "excluded"}`) : assetPlace(x())}>
                {packName(m.plan()?.sources[peek()!]?.name ?? "")}
              </Show>
            </span>
            <div class="mg-versions">
              <Show when={x().state === "merged"}>
                <Icon name="combine" size={15} />
              </Show>
              <For each={x().candidates.slice(0, 5)}>
                {(c) => {
                  const won = () => x().winners.includes(c.source);
                  const name = () => packName(m.plan()?.sources[c.source]?.name ?? "");
                  return (
                    <Show when={x().state === "conflict"} fallback={<PackIcon merge={m} source={c.source} size={24} badge={false} />}>
                      <button
                        type="button"
                        aria-pressed={won()}
                        aria-label={t("tools.merge.useFrom", { name: name() })}
                        onPointerEnter={() => setPeek(c.source)}
                        onFocus={(e) => e.currentTarget.matches(":focus-visible") && setPeek(c.source)}
                        onBlur={() => setPeek()}
                        onClick={() => m.pick(x(), props.index, c.source)}
                      >
                        <Show when={c.width} fallback={<PackIcon merge={m} source={c.source} size={24} badge={false} />}>
                          <Thumb candidate={c} category={x().category} size={24} />
                        </Show>
                      </button>
                    </Show>
                  );
                }}
              </For>
              <Show when={x().candidates.length > 5}>
                <span class="muted num">+{x().candidates.length - 5}</span>
              </Show>
            </div>
          </div>
          <Show when={x().rule != null}>
            <span class="mg-pin" ref={(el) => tooltip(el, () => t("tools.merge.yourChoice"))}>
              <Icon name="pin" size={14} />
            </span>
          </Show>
        </div>
      )}
    </Show>
  );
}

// ---- the choices ---------------------------------------------------------------------------

function Choices(props: { merge: Merge }) {
  const m = props.merge;
  const indexOf = (id: string) => (m.project()?.sources ?? []).findIndex((s) => s.id === id);
  const excluded = () => m.project()?.excluded ?? [];
  return (
    <Show
      when={m.choices().length || excluded().length}
      fallback={
        <Empty icon="mouse-pointer-click" title={t("tools.merge.noChoices")}>
          {t("tools.merge.noChoicesHint")}
        </Empty>
      }
    >
      <div class="col gap-l" style={{ "margin-top": "16px" }}>
        <Show when={m.choices().length}>
          <div class="list">
            <VirtualList items={m.choices()} rowHeight={58}>
              {(c) => (
                <div class="list-row mg-choice">
                  <Icon name={c.many ? "folder" : "file"} class="muted" />
                  <div class="grow">
                    <b class="truncate">{c.label}</b>
                    <span class="muted truncate mono">{c.place}</span>
                  </div>
                  <span class="muted">{t("tools.merge.from")}</span>
                  <PackIcon merge={m} source={indexOf(c.source)} size={28} />
                  <span class="truncate mg-choice-pack">{packName(m.project()?.sources?.[indexOf(c.source)]?.name ?? "")}</span>
                  <Button tone="ghost" size="s" icon="x" tip={t("tools.merge.forget")} onClick={() => void m.dropRules(c.rules)} />
                </div>
              )}
            </VirtualList>
          </div>
        </Show>
        <Show when={excluded().length}>
          <section>
            <h2 class="mg-h">{t("tools.merge.leftOutByYou")}</h2>
            <div class="list">
              <For each={excluded()}>
                {(x) => (
                  <div class="list-row mg-choice">
                    <Icon name="eye-off" class="muted" />
                    <div class="grow">
                      <b class="truncate">{assetName(x)}</b>
                      <span class="muted truncate mono">{x}</span>
                    </div>
                    <Button tone="ghost" size="s" icon="undo-2" onClick={() => void m.exclude(x, false)}>
                      {t("tools.merge.putBack")}
                    </Button>
                  </div>
                )}
              </For>
            </div>
          </section>
        </Show>
      </div>
    </Show>
  );
}

// ---- the notes -----------------------------------------------------------------------------

function Notes(props: { merge: Merge }) {
  const m = props.merge;
  const tone = (w: RespackWarning) => (w.severity === "error" ? "danger" : w.severity === "warning" ? "warn" : "info");
  const list = () => m.plan()?.warnings ?? [];
  return (
    <Show
      when={list().length}
      fallback={
        <Empty icon="circle-check" title={t("tools.merge.noNotes")}>
          {t("tools.merge.noNotesHint")}
        </Empty>
      }
    >
      <div class="col" style={{ "margin-top": "16px" }}>
        <For each={list()}>
          {(w) => (
            <Callout
              tone={tone(w)}
              title={
                <span class="row gap-s">
                  <Show when={w.source != null}>
                    <PackIcon merge={m} source={w.source!} size={22} badge={false} />
                  </Show>
                  <span class="truncate">{w.source != null ? packName(m.plan()?.sources[w.source]?.name ?? "") : t("tools.merge.wholeMix")}</span>
                </span>
              }
              actions={
                <Show when={w.code === "source_missing" && w.source != null}>
                  <Button size="s" icon="x" onClick={() => m.removeSource(w.source!)}>
                    {t("tools.merge.removePack")}
                  </Button>
                </Show>
              }
            >
              {tx(w.text)}
              <Show when={w.paths.length}>
                <details class="mg-paths">
                  <summary>{t("tools.merge.showFiles")}</summary>
                  <ul class="mono selectable">
                    <For each={w.paths}>{(x) => <li>{x}</li>}</For>
                    <Show when={w.count > w.paths.length}>
                      <li>{t("tools.merge.andMore", { n: w.count - w.paths.length })}</li>
                    </Show>
                  </ul>
                </details>
              </Show>
            </Callout>
          )}
        </For>
      </div>
    </Show>
  );
}

// ---- the finished pack ---------------------------------------------------------------------

function Result(props: { merge: Merge }) {
  const m = props.merge;
  const p = () => m.project()!;
  const o = () => p().output ?? {};
  const auto = () => (p().sources ?? []).map((s) => packName(s.name)).join(", ");
  const withIcon = () => (m.plan()?.sources ?? []).filter((s) => s.iconUrl);
  const icon = () => withIcon().find((s) => s.id === o().icon) ?? withIcon()[0];
  const Flag = (f: { k: "keepCompanions" | "combineItems" | "combineSplashes" | "stripJunk" | "minifyJson" | "optimizePng" | "dropVanillaCopies" }) => (
    <Setting title={t(`tools.merge.opt_${f.k}`)} hint={t(`tools.merge.opt_${f.k}Hint`)}>
      <Toggle checked={!!o()[f.k]} label={t(`tools.merge.opt_${f.k}`)} onChange={(v) => m.setOutput({ [f.k]: v })} />
    </Setting>
  );
  return (
    <div class="col gap-l" style={{ "margin-top": "16px" }}>
      <div class="mg-preview" aria-label={t("tools.merge.preview")}>
        <PackPicture url={icon()?.iconUrl} size={64} />
        <div class="grow">
          <b class="truncate">{(o().fileName || p().name) + ".zip"}</b>
          <span class="clamp-2">{o().description || auto()}</span>
        </div>
        <Badge>{t("tools.merge.preview")}</Badge>
      </div>
      <div class="card">
        <Setting title={t("tools.merge.fileName")} hint={t("tools.merge.fileNameHint")}>
          <TextField value={o().fileName ?? ""} placeholder={p().name} onCommit={(v) => void m.setOutput({ fileName: v.trim() })} fieldStyle={{ width: "260px" }} />
        </Setting>
        <Setting title={t("tools.merge.description")} hint={t("tools.merge.descriptionHint")}>
          <TextField value={o().description ?? ""} placeholder={auto()} onCommit={(v) => void m.setOutput({ description: v })} fieldStyle={{ width: "260px" }} />
        </Setting>
        <Show when={withIcon().length > 1}>
          <Setting title={t("tools.merge.icon")} hint={t("tools.merge.iconHint")}>
            <div class="mg-icons" role="radiogroup" aria-label={t("tools.merge.icon")}>
              <For each={withIcon()}>
                {(s) => (
                  <button type="button" role="radio" aria-checked={icon()?.id === s.id} aria-label={packName(s.name)} onClick={() => void m.setOutput({ icon: s.id })}>
                    <PackPicture url={s.iconUrl} size={40} tip={packName(s.name)} />
                  </button>
                )}
              </For>
            </div>
          </Setting>
        </Show>
      </div>
      <section>
        <h2 class="mg-h">{t("tools.merge.howCombine")}</h2>
        <div class="card">
          <Flag k="keepCompanions" />
          <Flag k="combineItems" />
          <Flag k="combineSplashes" />
          <Setting title={t("tools.merge.opt_overlays")} hint={t("tools.merge.opt_overlaysHint")}>
            <Toggle checked={o().overlays === "keep"} label={t("tools.merge.opt_overlays")} onChange={(v) => m.setOutput({ overlays: v ? "keep" : "flatten" })} />
          </Setting>
        </div>
      </section>
      <section>
        <h2 class="mg-h">{t("tools.merge.howSmall")}</h2>
        <div class="card">
          <Flag k="stripJunk" />
          <Flag k="minifyJson" />
          <Flag k="dropVanillaCopies" />
          <Flag k="optimizePng" />
        </div>
      </section>
    </div>
  );
}
