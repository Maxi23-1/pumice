// One texture pack: every picture of the game to choose from, texts, sounds, and what is different.
import { createEffect, createMemo, createSignal, For, Match, onCleanup, Show, Switch } from "solid-js";
import { assetUrl, call } from "../../../api/client";
import type { PackCategory, StudioDraftInfo, StudioFile, StudioFiles } from "../../../api/types";
import { pickFile, useFileDrop } from "../../../lib/files";
import { compact, num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, query, setQuery } from "../../../lib/router";
import { runTask, taskFor } from "../../../lib/state";
import { toTrash } from "../../../lib/trash";
import { useCommands } from "../../../shell/CommandPalette";
import { Button, Callout, confirm, Dialog, Empty, ErrorNote, Icon, type MenuEntry, MenuButton, openMenu, Progress, prompt, SearchField, Select, Setting, Skeleton, Switch as Toggle, Tabs, TextField, toast, toastError, useWidth, VirtualList } from "../../../ui/kit";
import { assetPlace, categoryIcon } from "../merge/model";
import { PackPicture } from "../merge/parts";
import { ToolHead } from "../parts";
import { useVersions } from "./Home";
import { InstallDialog, saveZip } from "./InstallDialog";
import { base, fileUrl, full, KINDS, nameOf, open, touched } from "./model";
import { Sounds, Texts } from "./Words";

type Tab = "pictures" | "texts" | "sounds" | "changes";

// The list of a version is long and the same every time, so it is kept while going back and forth.
const kept = new Map<string, StudioFiles>();

export default function Pack(props: { id: string }) {
  const draft = useQuery("studio.get", () => ({ id: props.id }), { on: (e) => touched(e) && (e as { payload?: { id: string } }).payload?.id === props.id });
  const [files, setFiles] = createSignal<StudioFiles | undefined>(kept.get(props.id));
  const [error, setError] = createSignal<unknown>();
  const [installing, setInstalling] = createSignal(false);
  const [settings, setSettings] = createSignal(false);
  const load = async () => {
    try {
      const f = await call("studio.files", { id: props.id });
      kept.set(props.id, f);
      setFiles(f);
      setError();
    } catch (e) {
      setError(e);
    }
  };
  createEffect(() => draft() && void load());
  const tab = () => (query().get("tab") ?? "pictures") as Tab;
  const changed = createMemo(() => (files()?.textures ?? []).filter((x) => x.changed));
  const count = () => changed().length + (files()?.others.length ?? 0);
  const d = () => draft()!;

  const replaceMany = async (paths: string[]) => {
    const pictures = paths.filter((p) => /\.(png|jpe?g|webp)$/i.test(p));
    let done = 0;
    let last = "";
    for (const p of pictures) {
      const name = p.replace(/\\/g, "/").split("/").pop()!.replace(/\.\w+$/, "").toLowerCase();
      const hit = files()?.textures.find((x) => x.path.endsWith(`/${name}.png`));
      if (!hit) continue;
      await call("studio.replace", { id: props.id, path: full(hit.path), file: p });
      last = hit.path;
      done++;
    }
    if (done === 1 && pictures.length === 1) open(props.id, full(last));
    else toast(done ? { tone: "ok", title: t("tools.tex.replaced", { count: done }) } : { tone: "info", title: t("tools.tex.noNameFits"), body: t("tools.tex.noNameFitsBody") });
  };
  const over = useFileDrop((paths) => void replaceMany(paths).catch(toastError));

  const setIcon = async (item?: string) => {
    try {
      if (item) return void draft.set(await call("studio.icon", { id: props.id, item }));
      const file = await pickFile({ title: t("tools.tex.iconFile"), extensions: ["png", "jpg", "jpeg", "webp"] });
      if (file) await call("studio.replace", { id: props.id, path: "pack.png", file });
    } catch (e) {
      toastError(e);
    }
  };
  const rename = async () => {
    const name = await prompt({ title: t("tools.tex.rename"), label: t("shell.name"), value: d().name, confirm: t("common.rename") });
    if (name) draft.set(await call("studio.update", { id: props.id, name }));
  };
  const remove = async () => {
    if (!(await confirm({ title: t("tools.tex.deleteTitle", { name: d().name }), body: t("tools.tex.deleteBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" }))) return;
    if (await toTrash("studio.delete", { id: props.id })) navigate(base);
  };
  const more = (): MenuEntry[] => [
    { label: t("tools.tex.saveZip"), icon: "file-archive", onSelect: () => saveZip(d()) },
    { label: t("tools.tex.settings"), icon: "settings-2", onSelect: () => void setSettings(true) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: remove },
  ];
  useCommands(() => (draft() ? [{ id: "tex:install", title: t("tools.tex.install"), group: d().name, icon: "box", run: () => setInstalling(true) }] : []));

  return (
    <Show
      when={!draft.error() || draft()}
      fallback={
        <>
          <ToolHead title={t("tools.tex.title")} back={base} />
          <ErrorNote error={draft.error()} />
        </>
      }
    >
      <Show when={draft()} fallback={<Skeleton h="60vh" r="18px" />}>
        <ToolHead
          back={base}
          title={
            <span class="tx-head">
              <button type="button" class="tx-icon" aria-label={t("tools.tex.changeIcon")} onClick={(e) => openMenu(e, iconMenu())}>
                <PackPicture url={d().iconUrl} size={46} />
                <Icon name="pencil" size={14} />
              </button>
              <button type="button" class="mg-title" onClick={rename} aria-label={t("tools.tex.rename")}>
                <span class="truncate">{d().name}</span>
                <Icon name="pencil" size={16} />
              </button>
            </span>
          }
          end={
            <>
              <MenuButton icon="ellipsis-vertical" tip={t("common.more")} items={more} />
              <Button tone="primary" icon="box" onClick={() => void setInstalling(true)}>
                {t("tools.tex.install")}
              </Button>
            </>
          }
        />
        <Tabs<Tab>
          label={d().name}
          value={tab()}
          onChange={(v) => setQuery({ tab: v === "pictures" ? null : v, q: null })}
          tabs={[
            { value: "pictures", label: t("tools.tex.tabPictures"), icon: "image" },
            { value: "texts", label: t("tools.tex.tabTexts"), icon: "type" },
            { value: "sounds", label: t("tools.tex.tabSounds"), icon: "volume-2" },
            { value: "changes", label: t("tools.tex.tabChanges"), icon: "check", badge: count() ? <span class="badge num">{num(count())}</span> : undefined },
          ]}
        />
        <div class="tx-body" data-over={over() ? "" : undefined}>
          <Show when={error()}>
            <ErrorNote error={error()} retry={load} />
          </Show>
          <Show when={files()}>{(f) => <Source files={f()} draft={d()} reload={load} />}</Show>
          <Switch>
            <Match when={tab() === "pictures"}>
              <Show when={files()} fallback={<Skeleton h="420px" r="18px" />}>
                <Pictures draft={d()} list={files()!.textures} />
              </Show>
            </Match>
            <Match when={tab() === "changes"}>
              <Changes draft={d()} pictures={changed()} others={files()?.others ?? []} />
            </Match>
            <Match when={tab() === "texts"}>
              <Texts id={props.id} />
            </Match>
            <Match when={tab() === "sounds"}>
              <Sounds id={props.id} version={d().mcVersion} />
            </Match>
          </Switch>
        </div>
        <Show when={installing()}>
          <InstallDialog draft={d()} onClose={() => setInstalling(false)} />
        </Show>
        <Show when={settings()}>
          <Settings draft={d()} onClose={() => setSettings(false)} set={draft.set} />
        </Show>
      </Show>
    </Show>
  );

  function iconMenu(): MenuEntry[] {
    const items = ["grass_block", "diamond", "creeper_head", "diamond_sword", "enchanting_table"];
    return [
      { title: t("tools.tex.changeIcon") },
      { label: t("tools.tex.iconFile"), icon: "image-plus", onSelect: () => setIcon() },
      { label: t("tools.tex.iconPaint"), icon: "paintbrush", disabled: !d().iconUrl, onSelect: () => open(props.id, "pack.png") },
      { separator: true },
      ...items.map((i) => ({ label: t(`tools.tex.icon_${i}`), icon: "sparkles" as const, onSelect: () => setIcon(`minecraft/${i}`) })),
    ];
  }
}

/** Says whose pictures are shown when they are not those of the version, and gets the right ones. */
function Source(props: { files: StudioFiles; draft: StudioDraftInfo; reload: () => Promise<void> }) {
  const version = () => props.draft.mcVersion;
  const task = () => taskFor(version(), "textures.download");
  const get = async () => {
    try {
      await runTask("textures.download", { version: version() });
      await props.reload();
    } catch (e) {
      toastError(e);
    }
  };
  const action = (
    <Show when={!task()} fallback={<div class="tx-get"><Progress value={task()?.progress} label={t("tools.tex.getting")} /></div>}>
      <Button size="s" icon="image-down" onClick={get}>
        {t("tools.tex.getPictures", { version: version() })}
      </Button>
    </Show>
  );
  return (
    <Show when={!props.files.exact}>
      <Callout tone="warn" title={props.files.version ? t("tools.tex.otherPictures", { has: props.files.version }) : t("tools.tex.noPictures")} actions={action}>
        {t(props.files.version ? "tools.tex.otherPicturesBody" : "tools.tex.noPicturesBody", { wants: version() })}
      </Callout>
    </Show>
  );
}

function pictureMenu(d: StudioDraftInfo, x: StudioFile): MenuEntry[] {
  const path = full(x.path);
  return [
    { label: t("tools.tex.paint"), icon: "paintbrush", onSelect: () => open(d.id, path) },
    {
      label: t("tools.tex.useFile"),
      icon: "image-plus",
      onSelect: async () => {
        const file = await pickFile({ title: t("tools.tex.useFile"), extensions: ["png", "jpg", "jpeg", "webp"] });
        if (!file) return;
        await call("studio.replace", { id: d.id, path, file });
        open(d.id, path);
      },
    },
    !!x.changed && { separator: true },
    !!x.changed && { label: t("tools.tex.backToOriginal"), icon: "rotate-ccw", onSelect: () => reset(d.id, [path]) },
  ];
}

export async function reset(id: string, paths: string[], after?: () => unknown) {
  try {
    const { token } = await call("studio.reset", { id, paths });
    await after?.();
    toast({
      tone: "ok",
      title: paths.length === 1 ? t("tools.tex.isOriginal", { name: nameOf(paths[0]!) }) : t("tools.tex.areOriginal", { count: paths.length }),
      action: { label: t("common.undo"), run: async () => (await call("studio.restore", { id, token }), void (await after?.())) },
    });
  } catch (e) {
    toastError(e);
  }
}

function Pictures(props: { draft: StudioDraftInfo; list: StudioFile[] }) {
  const [ref, width] = useWidth();
  const [text, setText] = createSignal(query().get("q") ?? "");
  const kind = () => (query().get("kind") as PackCategory | "all" | null) ?? "block";
  let timer: ReturnType<typeof setTimeout>;
  onCleanup(() => clearTimeout(timer));
  const search = (v: string) => {
    setText(v);
    clearTimeout(timer);
    timer = setTimeout(() => setQuery({ q: v.trim() || null }), 160);
  };
  const named = createMemo(() => props.list.map((x) => ({ x, name: nameOf(x.path), low: `${nameOf(x.path)} ${x.path}`.toLowerCase() })));
  const kindOf = (x: StudioFile): PackCategory => (KINDS.includes(x.category) ? x.category : "other");
  const wanted = () => (query().get("q") ?? "").toLowerCase();
  const found = createMemo(() => (wanted() ? named().filter((n) => wanted().split(/\s+/).every((w) => n.low.includes(w))) : named()));
  const counts = createMemo(() => {
    const m = new Map<PackCategory, number>();
    for (const n of found()) m.set(kindOf(n.x), (m.get(kindOf(n.x)) ?? 0) + 1);
    return m;
  });
  // A search looks everywhere: when the chosen kind has nothing, the others may.
  const shown = createMemo(() => {
    const k = kind();
    const all = k === "all" || (wanted() && !counts().get(k));
    const list = all ? found() : found().filter((n) => kindOf(n.x) === k);
    if (!wanted()) return list;
    const rank = (n: (typeof list)[number]) => (n.name.toLowerCase().startsWith(wanted()) ? 0 : 1) * 1000 + n.name.length;
    return [...list].sort((a, b) => rank(a) - rank(b));
  });
  const columns = () => Math.max(2, Math.floor((width() + 8) / 116));
  return (
    <div ref={ref}>
      <div class="tx-tools">
        <SearchField value={text()} onInput={search} placeholder={t("tools.tex.search")} fieldClass="grow" autofocus />
      </div>
      <div class="mg-kinds">
        <button type="button" class="chip num" aria-pressed={kind() === "all"} onClick={() => setQuery({ kind: "all" })}>
          {t("common.all")}
          <span class="muted">{compact(found().length)}</span>
        </button>
        <For each={KINDS.filter((k) => counts().get(k) || kind() === k)}>
          {(k) => (
            <button type="button" class="chip num" aria-pressed={kind() === k} onClick={() => setQuery({ kind: k === "block" ? null : k })}>
              <Icon name={categoryIcon(k)} />
              {t(`tools.merge.cat_${k}`)}
              <span class="muted">{compact(counts().get(k) ?? 0)}</span>
            </button>
          )}
        </For>
      </div>
      <Show when={shown().length} fallback={<Empty icon="search" title={t("common.noResults")}>{t("tools.tex.searchHint")}</Empty>}>
        <VirtualList items={shown()} rowHeight={116} gap={8} columns={columns()} overscan={2}>
          {(n) => <Tile draft={props.draft} file={n.x} name={n.name} />}
        </VirtualList>
      </Show>
    </div>
  );
}

function Tile(props: { draft: StudioDraftInfo; file: StudioFile; name: string }) {
  const path = () => full(props.file.path);
  return (
    <button type="button" class="tx-tile" data-changed={props.file.changed ? "" : undefined} title={props.file.path} onClick={() => open(props.draft.id, path())} onContextMenu={(e) => openMenu(e, pictureMenu(props.draft, props.file))}>
      <span class="tx-thumb">
        <img class="pixelated" src={assetUrl(fileUrl(props.draft.id, "now", path(), `frame=0&size=128&v=${props.file.changed ? props.draft.updatedAt : props.draft.mcVersion}`))} alt="" loading="lazy" decoding="async" />
      </span>
      <span class="truncate">{props.name}</span>
      <Show when={props.file.animated}>
        <Icon name="circle-play" size={15} class="tx-moves" />
      </Show>
    </button>
  );
}

function Changes(props: { draft: StudioDraftInfo; pictures: StudioFile[]; others: string[] }) {
  const all = () => [...props.pictures.map((p) => full(p.path)), ...props.others];
  const resetAll = async () => {
    if (await confirm({ title: t("tools.tex.resetAllTitle"), body: t("tools.tex.resetAllBody"), confirm: t("tools.tex.resetAll"), tone: "danger", icon: "rotate-ccw" })) await reset(props.draft.id, all());
  };
  return (
    <Show
      when={all().length}
      fallback={
        <Empty icon="paintbrush" title={t("tools.tex.nothingYet")} actions={<Button tone="soft" onClick={() => setQuery({ tab: null })}>{t("tools.tex.choosePicture")}</Button>}>
          {t("tools.tex.nothingYetBody")}
        </Empty>
      }
    >
      <div class="row tx-changes-head">
        <span class="muted grow">{t("tools.tex.changesHint")}</span>
        <Button size="s" tone="ghost" icon="rotate-ccw" onClick={resetAll}>
          {t("tools.tex.resetAll")}
        </Button>
      </div>
      <div class="list">
        <VirtualList items={props.pictures} rowHeight={62}>
          {(p) => (
            <div class="list-row tx-change" data-hover onContextMenu={(e) => openMenu(e, pictureMenu(props.draft, p))}>
              <button type="button" class="tl-cover" aria-label={nameOf(p.path)} onClick={() => open(props.draft.id, full(p.path))} />
              <span class="tx-pair">
                <img class="pixelated" src={assetUrl(fileUrl(props.draft.id, "was", full(p.path), "frame=0&size=64"))} alt="" onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
                <Icon name="arrow-right" size={14} class="muted" />
                <img class="pixelated" src={assetUrl(fileUrl(props.draft.id, "now", full(p.path), `frame=0&size=64&v=${props.draft.updatedAt}`))} alt="" />
              </span>
              <div class="grow">
                <b class="truncate">{nameOf(p.path)}</b>
                <span class="muted truncate">{assetPlace({ path: full(p.path), category: p.category } as Parameters<typeof assetPlace>[0])}</span>
              </div>
              <Button tone="ghost" size="s" icon="rotate-ccw" tip={t("tools.tex.backToOriginal")} onClick={() => reset(props.draft.id, [full(p.path)])} />
            </div>
          )}
        </VirtualList>
        <For each={props.others}>
          {(p) => (
            <div class="list-row tx-change">
              <Icon name={p.includes("/lang/") ? "languages" : p.endsWith(".ogg") ? "volume-2" : "file"} class="muted" />
              <div class="grow">
                <b class="truncate">{nameOf(p)}</b>
                <span class="muted truncate mono">{p}</span>
              </div>
              <Button tone="ghost" size="s" icon="rotate-ccw" tip={t("tools.tex.backToOriginal")} onClick={() => reset(props.draft.id, [p])} />
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}

function Settings(props: { draft: StudioDraftInfo; onClose: () => void; set: (d: StudioDraftInfo) => void }) {
  const versions = useVersions(() => props.draft.mcVersion);
  const put = async (patch: { description?: string; mcVersion?: string; wide?: boolean }) => {
    try {
      props.set(await call("studio.update", { id: props.draft.id, ...patch }));
    } catch (e) {
      toastError(e);
    }
  };
  const format = () => `${props.draft.format.major}${props.draft.format.minor ? `.${props.draft.format.minor}` : ""}`;
  return (
    <Dialog open width={600} title={t("tools.tex.settings")} onClose={props.onClose} footer={<Button tone="primary" onClick={props.onClose}>{t("common.done")}</Button>}>
      <div class="card">
        <Setting title={t("tools.tex.about")} hint={t("tools.merge.descriptionHint")}>
          <TextField value={props.draft.description} aria-label={t("tools.tex.about")} onCommit={(description) => void put({ description })} fieldStyle={{ width: "260px" }} />
        </Setting>
        <Setting title={t("tools.tex.version")} hint={t("tools.tex.format", { n: format() })}>
          <Select label={t("tools.tex.version")} value={props.draft.mcVersion} onChange={(mcVersion) => void put({ mcVersion })} options={versions()} searchable style={{ width: "200px" }} />
        </Setting>
        <Setting title={t("tools.tex.wide")} hint={t("tools.tex.wideHint")}>
          <Toggle checked={!!props.draft.wide} label={t("tools.tex.wide")} onChange={(wide) => put({ wide })} />
        </Setting>
      </div>
    </Dialog>
  );
}
