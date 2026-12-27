// Plugins or mods of a server: what is there, what is new, and more to choose from.
import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ContentEntry, SearchHit, ServerContentChange, ServerContentUpdate } from "../../../api/types";
import { openExternal, pickFiles, useFileDrop } from "../../../lib/files";
import { bytes, compact, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { toTrash } from "../../../lib/trash";
import { navigate, query, setQuery } from "../../../lib/router";
import { RemoteIcon } from "../../../ui/art";
import { Badge, Button, Callout, confirm, Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, SearchField, Segmented, Skeleton, Switch, toast, toastError, tooltip } from "../../../ui/kit";
import type { TabProps } from "./Server";
import { asError, fileTask, hasMods, isActive, restartServer, run, softwareName, stopServer, takes } from "./shared";
import { changeVersion } from "./version";

type View = "have" | "find";

export default function Content(props: TabProps) {
  const s = () => props.server;
  const kind = () => takes(s().software);
  return (
    <Show
      when={kind() !== "nothing"}
      fallback={
        <Empty
          icon="puzzle"
          title={t("hosting.plainTitle")}
          actions={
            <>
              <Button tone="primary" icon="blocks" onClick={() => changeVersion(s(), "paper")}>
                {t("hosting.toPaper")}
              </Button>
              <Button icon="puzzle" onClick={() => changeVersion(s(), "fabric")}>
                {t("hosting.toFabric")}
              </Button>
            </>
          }
        >
          {t("hosting.plainBody")}
        </Empty>
      }
    >
      <Inside {...props} />
    </Show>
  );
}

function Inside(props: TabProps) {
  const id = props.server.id;
  const both = () => takes(props.server.software) === "both";
  /** What is looked for, on servers that take both. */
  const [kind, setKind] = createSignal<"mod" | "plugin">("mod");
  const mods = () => (both() ? kind() === "mod" : hasMods(props.server.software));
  /** The word for what this server takes. */
  const w = (key: string, args?: Record<string, string | number>) => t(`hosting.${key}_${mods() ? "mods" : "plugins"}`, args);
  const list = useQuery("hosting.content.list", () => ({ server: id }), { on: (e) => e.type === "hostingChanged" && e.server === id });
  const [updates, setUpdates] = createSignal<ServerContentUpdate[]>();
  const [text, setText] = createSignal(query().get("q") ?? "");
  // A fix of the crash page can send the user here with a search.
  createEffect(() => query().get("q") && query().get("q") !== text() && setText(query().get("q")!));
  const view = (): View => (query().get("view") === "find" ? "find" : query().get("view") === "have" ? "have" : list() && !list()!.length ? "find" : "have");
  const active = () => isActive(props.server);
  const busy = () => !!fileTask(id);
  /** Something came after the start, so the server has not noticed it yet. */
  const restart = () => active() && (list() ?? []).some((e) => e.enabled && (e.addedAt ?? 0) > (props.server.status.startedAt ?? Infinity));

  const changed = (r: ServerContentChange) => {
    if (r.missing.length) toast({ tone: "warn", title: t("hosting.missingTitle", { count: r.missing.length }), body: r.missing.map((m) => t("hosting.missingLine", { name: m.name, by: m.needed_by })).join("\n"), ms: 12000 });
    if (r.installed.length) toast({ tone: "ok", title: t("hosting.installed", { count: r.installed.length, name: r.installed[0]!.name }), body: r.restartNeeded ? t("hosting.afterRestart") : undefined });
    void list.refetch();
  };
  const check = async () => {
    const u = await call("hosting.content.checkUpdates", { server: id });
    setUpdates(u);
    if (!u.length) toast({ tone: "ok", title: t("hosting.allNew") });
  };
  const update = async (paths: string[]) => {
    changed(await run("hosting.content.update", { server: id, paths }));
    setUpdates((u) => u?.filter((x) => paths.length && !paths.includes(x.path)));
  };
  const remove = async (e: ContentEntry) => {
    if (!(await confirm({ title: t("hosting.removeTitle", { name: e.name }), body: t("hosting.removeBody"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" }))) return;
    const gone = await toTrash<ContentEntry[]>("hosting.content.remove", { server: id, paths: [e.path] });
    if (gone) list.set(gone.result);
  };
  const addFiles = async (paths: string[]) => {
    let good = 0;
    for (const path of paths) {
      try {
        await call("hosting.content.addFile", { server: id, path });
        good++;
      } catch (e) {
        toastError(e);
      }
    }
    if (!good) return;
    toast({ tone: "ok", title: w("filesAdded", { count: good }) });
    await list.refetch();
    setQuery({ view: "have" });
  };
  const over = useFileDrop((paths) => void addFiles(paths));
  const newer = (e: ContentEntry) => updates()?.find((u) => u.path === e.path);
  const menu = (e: ContentEntry): MenuEntry[] => [
    !!newer(e) && { label: t("common.update"), icon: "download", disabled: active() || busy(), onSelect: () => update([e.path]) },
    !!e.origin && ["modrinth", "hangar"].includes(e.origin.provider) && { label: t("hosting.about"), icon: "info", onSelect: () => navigate(`/project/${e.origin!.provider}/${encodeURIComponent(e.origin!.projectId)}`) },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", disabled: active() || busy(), onSelect: () => remove(e) },
  ];

  return (
    <div class="hst-stack hst-content" data-part="hosting-content" data-over={over() ? "" : undefined}>
      <div class="hst-list-tools">
        <Segmented
          label={t("hosting.tab_content")}
          value={view()}
          onChange={(v) => setQuery({ view: v })}
          options={[
            { value: "have", label: `${t("common.installed")} ${list()?.length ?? ""}`.trim() },
            { value: "find", label: w("find") },
          ]}
        />
        <Show when={both() && view() === "find"}>
          <Segmented
            label={t("hosting.kindOf")}
            value={kind()}
            onChange={setKind}
            options={[
              { value: "mod", label: t("hosting.tab_mods") },
              { value: "plugin", label: t("hosting.tab_content") },
            ]}
          />
        </Show>
        <span class="grow" />
        <Show when={view() === "have" && list()?.some((e) => e.origin)}>
          <Button icon="refresh-cw" onClick={check}>
            {t("hosting.checkUpdates")}
          </Button>
        </Show>
        <Button icon="file-plus" onClick={async () => addFiles(await pickFiles({ title: w("pickFile"), extensions: ["jar"] }))}>
          {t("hosting.addFile")}
        </Button>
      </div>
      <Show when={restart()}>
        <Callout
          tone="warn"
          icon="rotate-cw"
          title={t("hosting.afterRestart")}
          actions={
            <Button size="s" tone="primary" icon="rotate-cw" onClick={() => restartServer(props.server)}>
              {t("hosting.restart")}
            </Button>
          }
        />
      </Show>
      <Show when={view() === "have"} fallback={<Find {...props} kind={both() ? kind() : undefined} text={text()} setText={(v) => (setText(v), setQuery({ q: v, view: "find" }))} placeholder={w("search", { version: `${softwareName(props.server.software)} ${props.server.mcVersion}` })} have={list() ?? []} onDone={changed} />}>
        <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
        <Show when={list()} fallback={<Show when={!list.error()}><Skeleton h="240px" r="var(--p-radius-l)" /></Show>}>
          <Show
            when={list()!.length}
            fallback={
              <Empty icon="puzzle" title={w("none")} actions={<Button tone="primary" icon="search" onClick={() => setQuery({ view: "find" })}>{w("find")}</Button>}>
                {w("noneBody")}
              </Empty>
            }
          >
            <Show when={active()}>
              <Callout tone="info" icon="lock" actions={<Button size="s" onClick={async () => void (await stopServer(props.server))}>{t("common.stop")}</Button>}>
                {w("inUse")}
              </Callout>
            </Show>
            <Show when={updates()?.length}>
              <Callout
                tone="accent"
                icon="download"
                title={t("hosting.updatesFound", { count: updates()!.length })}
                actions={
                  <Button size="s" tone="primary" disabled={active()} busy={busy()} onClick={() => update([])}>
                    {t("hosting.updateAll")}
                  </Button>
                }
              >
                {t("hosting.updatesNote")}
              </Callout>
            </Show>
            <div class="list">
              <For each={list()}>
                {(e) => (
                  <div class="hst-item" data-off={e.enabled ? undefined : ""} onContextMenu={(x) => openMenu(x, menu(e))}>
                    <RemoteIcon url={e.icon?.startsWith("https:") ? e.icon : undefined} name={e.name} size={40} />
                    <span class="grow">
                      <b class="truncate">{e.name}</b>
                      <span class="muted truncate">
                        {[both() ? t(e.kind === "plugin" ? "hosting.aPlugin" : "hosting.aMod") : "", e.version, e.dependency ? t("hosting.dependency") : "", bytes(e.size)].filter(Boolean).join(" · ")}
                      </span>
                      <Show when={!e.enabled && props.server.takenOut?.[e.path]}>{(x) => <span class="hst-why">{tx(x().reason)}</span>}</Show>
                    </span>
                    <Show when={newer(e)}>
                      {(u) => (
                        <Button size="s" tone="soft" icon="download" disabled={active() || busy()} onClick={() => update([e.path])}>
                          {u().version.number}
                        </Button>
                      )}
                    </Show>
                    <Switch
                      label={t(e.enabled ? "hosting.turnOff" : "hosting.turnOn", { name: e.name })}
                      checked={e.enabled}
                      disabled={active() || busy()}
                      onChange={async (enabled) => list.set(await call("hosting.content.toggle", { server: id, paths: [e.path], enabled }))}
                    />
                    <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(e)} />
                  </div>
                )}
              </For>
            </div>
          </Show>
        </Show>
      </Show>
    </div>
  );
}

function Find(props: TabProps & { kind?: "mod" | "plugin"; text: string; setText: (v: string) => void; placeholder: string; have: ContentEntry[]; onDone: (r: ServerContentChange) => void }) {
  const id = props.server.id;
  const [hits, setHits] = createSignal<SearchHit[]>();
  const [next, setNext] = createSignal<string | null>();
  const [more, setMore] = createSignal(false);
  const [working, setWorking] = createSignal<ReadonlySet<string>>(new Set());
  const first = useQuery("hosting.content.search", () => ({ server: id, query: props.text.trim(), sort: props.text.trim() ? "relevance" : "downloads", limit: 20, kind: props.kind }) as never, { debounce: 220 });
  createEffect(() => {
    const r = first();
    if (!r) return;
    setHits(r.hits);
    setNext(r.next);
  });
  const load = async () => {
    setMore(true);
    try {
      const r = await call("hosting.content.search", { server: id, query: props.text.trim(), sort: props.text.trim() ? "relevance" : "downloads", limit: 20, kind: props.kind, cursor: next() });
      setHits((h) => [...(h ?? []), ...r.hits.filter((x) => !h?.some((y) => y.provider === x.provider && y.projectId === x.projectId))]);
      setNext(r.next);
    } catch (e) {
      toastError(e);
    } finally {
      setMore(false);
    }
  };
  const has = (h: SearchHit) => props.have.some((e) => e.origin && ((e.origin.provider === h.provider && e.origin.projectId === h.projectId) || h.alsoOn.some((a) => a.provider === e.origin!.provider && a.projectId === e.origin!.projectId)));
  const key = (h: SearchHit) => `${h.provider}/${h.projectId}`;
  const install = async (h: SearchHit) => {
    setWorking((s) => new Set(s).add(key(h)));
    try {
      props.onDone(await run("hosting.content.install", { server: id, picks: [{ provider: h.provider, projectId: h.projectId, kind: props.kind }] }));
    } catch (e) {
      toastError(asError(e));
    } finally {
      setWorking((s) => new Set([...s].filter((k) => k !== key(h))));
    }
  };
  const busy = createMemo(() => !!fileTask(id));
  return (
    <>
      <SearchField value={props.text} onInput={props.setText} placeholder={props.placeholder} autofocus />
      <Show when={first.error()}>{(e) => <ErrorNote error={e()} retry={first.refetch} />}</Show>
      <Show when={hits()} fallback={<Show when={!first.error()}><div class="list"><For each={[1, 2, 3, 4, 5]}>{() => <div class="hst-item"><Skeleton h="44px" w="44px" r="24%" /><Skeleton h="34px" /></div>}</For></div></Show>}>
        <Show when={hits()!.length} fallback={<Empty icon="search" title={t("common.noResults")}>{t("hosting.noHits")}</Empty>}>
          <div class="list" data-old={first.loading() ? "" : undefined}>
            <For each={hits()}>
              {(h) => (
                <div class="hst-item hst-hit">
                  <RemoteIcon url={h.iconUrl} name={h.title} size={48} />
                  <button type="button" class="grow" onClick={() => navigate(`/project/${encodeURIComponent(h.provider)}/${encodeURIComponent(h.projectId)}`)}>
                    <span class="hst-hit-title">
                      <b class="truncate">{h.title}</b>
                      <span class="muted truncate">{t("hosting.by", { author: h.author })}</span>
                    </span>
                    <span class="soft clamp-2">{h.description}</span>
                  </button>
                  <span class="hst-downloads muted num" ref={(el) => tooltip(el, () => t("hosting.downloads"))}>
                    <Icon name="download" size={14} />
                    {compact(h.downloads)}
                  </span>
                  <Show
                    when={!has(h)}
                    fallback={
                      <Badge tone="ok" icon="check">
                        {t("common.installed")}
                      </Badge>
                    }
                  >
                    <Show
                      when={h.downloadable}
                      fallback={
                        <Button size="s" iconEnd="external-link" onClick={() => h.url && openExternal(h.url)}>
                          {t("hosting.website")}
                        </Button>
                      }
                    >
                      <Button size="s" tone="soft" icon="plus" busy={working().has(key(h))} disabled={busy() && !working().has(key(h))} onClick={() => install(h)}>
                        {t("common.add")}
                      </Button>
                    </Show>
                  </Show>
                </div>
              )}
            </For>
          </div>
          <Show when={next()}>
            <Button style={{ "align-self": "center" }} busy={more()} onClick={load}>
              {t("hosting.showMore")}
            </Button>
          </Show>
        </Show>
      </Show>
    </>
  );
}
