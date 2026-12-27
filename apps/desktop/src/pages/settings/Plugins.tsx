import { createMemo, createSignal, For, Match, Show, Switch } from "solid-js";
import { call } from "../../api/client";
import type { PluginInfo } from "../../api/types";
import { openExternal } from "../../lib/files";
import { ago, bytes, t, time, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { query, setQuery } from "../../lib/router";
import { Badge, Button, Callout, confirm, Empty, ErrorNote, Icon, type MenuEntry, MenuButton, openMenu, Select, Setting, Skeleton, type Status, Switch as Toggle, Tabs, TextField, toast, toastError } from "../../ui/kit";
import { Group } from "./parts";
import { asking, fromFile, fromFolder, fromLink, propose, review, stopAsking } from "./plugins/install";
import { PanelHost, panelsAt, usePlugins } from "./plugins/PanelHost";
import { PermissionDialog, PermissionList, PluginIcon } from "./plugins/PermissionDialog";
import { runCommand } from "./plugins/command";
import { usePluginRuntime } from "./plugins/runtime";

const STATE: Record<PluginInfo["status"], Status | undefined> = { running: "ok", idle: "ok", disabled: undefined, needs_approval: "warn", withdrawn: "danger", broken: "danger" };

export default function Plugins() {
  usePluginRuntime();
  const list = useQuery("plugins.list", () => ({}), { on: ["pluginsChanged"] });
  const [updates, setUpdates] = createSignal<{ id: string; latest: string }[]>();
  const open = () => query().get("plugin");
  const check = async () => {
    const r = await call("plugins.checkUpdates", { refresh: true });
    setUpdates(r.updates);
    toast({ tone: r.updates.length ? "info" : "ok", title: r.updates.length ? t("plugins.updatesFound", { count: r.updates.length }) : t("plugins.upToDate") });
  };
  const update = async (p: PluginInfo) => {
    const now = await call("plugins.update", { id: p.id });
    setUpdates((l) => l?.filter((x) => x.id !== p.id));
    if (now.missing.length) await review(now);
    else toast({ tone: "ok", title: t("plugins.updated", { name: p.name, version: now.version }) });
  };
  return (
    <>
      <Group
        title={t("plugins.title")}
        hint={t("plugins.hint")}
        bare
        end={
          <div class="row gap-s" style={{ flex: "none" }}>
            <Show when={list()?.some((p) => !p.dev)}>
              <Button size="s" icon="refresh-cw" onClick={check}>
                {t("plugins.checkUpdates")}
              </Button>
            </Show>
            <MenuButton
              size="s"
              tone="soft"
              icon="plus"
              items={() => [
                { label: t("plugins.fromFile"), icon: "file-input", onSelect: fromFile },
                { label: t("plugins.fromLink"), icon: "link", onSelect: fromLink },
                { separator: true },
                { title: t("plugins.forDevelopers") },
                { label: t("plugins.fromFolder"), icon: "folder-open", onSelect: fromFolder },
              ]}
            >
              {t("plugins.add")}
            </MenuButton>
          </div>
        }
      >
        <Show when={!list.error()} fallback={<ErrorNote error={list.error()} retry={list.refetch} />}>
          <Show when={list()} fallback={<Skeleton h="150px" r="18px" />}>
            <Show
              when={list()!.length}
              fallback={
                <div class="card">
                  <Empty icon="puzzle" title={t("plugins.none")}>
                    {t("plugins.noneHint")}
                  </Empty>
                </div>
              }
            >
              <div class="list">
                <For each={list()!.map((p) => p.id)}>
                  {(id) => {
                    const p = createMemo<PluginInfo>((old) => list()!.find((x) => x.id === id) ?? old!);
                    return (
                      <Row
                        plugin={p()}
                        open={open() === id}
                        onOpen={(v) => setQuery({ plugin: v ? id : null })}
                        latest={updates()?.find((u) => u.id === id)?.latest}
                        onUpdate={() => update(p())}
                      />
                    );
                  }}
                </For>
              </div>
            </Show>
          </Show>
        </Show>
      </Group>
      <Community installed={(list() ?? []).map((p) => p.id)} />
      <Show when={asking()} keyed>
        {(a) => <PermissionDialog ask={a} onClose={stopAsking} />}
      </Show>
    </>
  );
}

function Row(props: { plugin: PluginInfo; open: boolean; onOpen: (v: boolean) => void; latest?: string; onUpdate: () => Promise<void> }) {
  const p = () => props.plugin;
  const works = () => p().status === "running" || p().status === "idle";
  const uninstall = async () => {
    const yes = await confirm({ title: t("plugins.removeTitle", { name: p().name }), body: p().dev ? t("plugins.removeDev") : t("plugins.removeBody"), confirm: t("common.remove"), tone: "danger", icon: "trash-2" });
    if (yes) await call("plugins.uninstall", { id: p().id });
  };
  const menu = (): MenuEntry[] => [
    { label: t("plugins.details"), icon: "info", onSelect: () => props.onOpen(!props.open) },
    { label: t("plugins.reload"), icon: "refresh-cw", onSelect: () => call("plugins.reload", { id: p().id }) },
    /^https:/.test(p().homepage) && { label: t("plugins.homepage"), icon: "external-link", onSelect: () => openExternal(p().homepage) },
    { separator: true },
    { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: uninstall },
  ];
  return (
    <div class="pl" data-open={props.open ? "" : undefined} data-part="plugin">
      <div class="list-row pl-row" onContextMenu={(e) => openMenu(e, menu())}>
        <button type="button" class="pl-cover" aria-expanded={props.open} aria-label={p().name} onClick={() => props.onOpen(!props.open)} />
        <PluginIcon icon={p().icon} />
        <div class="grow">
          <div class="row gap-s">
            <b class="truncate">{p().name}</b>
            <span class="muted num pl-version">{p().version}</span>
            <Show when={p().dev}>
              <Badge icon="code">{t("plugins.dev")}</Badge>
            </Show>
            <Show when={!works()}>
              <Badge tone={STATE[p().status]}>{t(`plugins.status_${p().status}`)}</Badge>
            </Show>
          </div>
          <span class="muted truncate pl-desc">{p().description || (p().author ? t("plugins.by", { author: p().author }) : "")}</span>
        </div>
        <Show when={props.latest}>
          <Button size="s" tone="soft" icon="download" onClick={props.onUpdate}>
            {t("plugins.updateTo", { version: props.latest! })}
          </Button>
        </Show>
        <Show
          when={p().status !== "needs_approval"}
          fallback={
            <Button size="s" tone="primary" icon="shield-check" onClick={() => review(p())}>
              {t("plugins.review")}
            </Button>
          }
        >
          <Toggle
            checked={p().enabled && p().status !== "withdrawn"}
            disabled={p().status === "withdrawn" || p().status === "broken"}
            label={t("plugins.switch", { name: p().name })}
            onChange={(v) => call(v ? "plugins.enable" : "plugins.disable", { id: p().id })}
          />
        </Show>
        <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={menu} />
      </div>
      <Show when={p().lastError}>
        <div class="pl-error">
          <Callout tone={p().status === "withdrawn" || p().status === "broken" ? "danger" : "warn"} title={t(p().status === "withdrawn" ? "plugins.withdrawn" : "plugins.failed")}>
            <span class="selectable">{p().lastError}</span>
          </Callout>
        </div>
      </Show>
      <Show when={props.open}>
        <Details plugin={p()} works={works()} />
      </Show>
    </div>
  );
}

type Tab = "adds" | "settings" | "permissions" | "log";

function Details(props: { plugin: PluginInfo; works: boolean }) {
  const p = () => props.plugin;
  const [tab, setTab] = createSignal<Tab>(p().hasSettings ? "settings" : "adds");
  return (
    <div class="pl-details">
      <Tabs<Tab>
        label={p().name}
        value={tab()}
        onChange={setTab}
        tabs={[
          ...(p().hasSettings ? [{ value: "settings" as const, label: t("plugins.settings") }] : []),
          { value: "adds", label: t("plugins.adds") },
          { value: "permissions", label: t("plugins.permissions") },
          { value: "log", label: t("plugins.log") },
        ]}
      />
      <Switch>
        <Match when={tab() === "settings"}>
          <SettingsForm id={p().id} />
        </Match>
        <Match when={tab() === "adds"}>
          <Adds plugin={p()} works={props.works} />
        </Match>
        <Match when={tab() === "permissions"}>
          <Permissions plugin={p()} />
        </Match>
        <Match when={tab() === "log"}>
          <Log plugin={p()} />
        </Match>
      </Switch>
    </div>
  );
}

function SettingsForm(props: { id: string }) {
  const s = useQuery("plugins.settings", () => ({ id: props.id }));
  const set = async (key: string, value: unknown) => {
    try {
      s.set(await call("plugins.settings", { id: props.id, set: { [key]: value } }));
    } catch (e) {
      toastError(e);
      await s.refetch();
    }
  };
  return (
    <Show when={s()} fallback={<Show when={s.error()} fallback={<Skeleton h="80px" />}>{(e) => <ErrorNote error={e()} retry={s.refetch} />}</Show>}>
      {(v) => (
        <div class="pl-form">
          <For each={v().fields}>
            {(f) => (
              <Setting title={f.title} hint={f.description}>
                <Switch>
                  <Match when={f.type === "switch"}>
                    <Toggle checked={!!v().values[f.key]} label={f.title} onChange={(x) => set(f.key, x)} />
                  </Match>
                  <Match when={f.type === "select"}>
                    <Select label={f.title} value={String(v().values[f.key] ?? "")} options={f.options ?? []} onChange={(x) => void set(f.key, x)} style={{ "min-width": "170px" }} />
                  </Match>
                  <Match when={f.type === "number"}>
                    <TextField
                      type="number"
                      aria-label={f.title}
                      value={String(v().values[f.key] ?? "")}
                      min={f.min ?? undefined}
                      max={f.max ?? undefined}
                      onCommit={(x) => void set(f.key, x === "" ? null : Number(x))}
                      fieldStyle={{ width: "110px" }}
                    />
                  </Match>
                  <Match when={f.type === "text"}>
                    <TextField aria-label={f.title} value={String(v().values[f.key] ?? "")} onCommit={(x) => void set(f.key, x)} fieldStyle={{ width: "240px" }} />
                  </Match>
                </Switch>
              </Setting>
            )}
          </For>
        </div>
      )}
    </Show>
  );
}

/** What the plugin brings, in use: its commands can be run and its panels are live. */
function Adds(props: { plugin: PluginInfo; works: boolean }) {
  const all = usePlugins();
  const mine = () => all()?.find((c) => c.plugin === props.plugin.id);
  const c = () => mine()?.contributes;
  const panels = () => (["settings", "sidebar", "home", "instance-tab"] as const).flatMap((l) => panelsAt(mine() ? [mine()!] : [], l));
  const facts = () => {
    const x = c();
    return x
      ? [
          { n: mine()!.crashRules.length, key: "crashRules", icon: "life-buoy" as const },
          { n: x.contentSources?.length ?? 0, key: "contentSources", icon: "compass" as const },
          { n: x.serverSources?.length ?? 0, key: "serverSources", icon: "server" as const },
          { n: x.themes?.length ?? 0, key: "themes", icon: "palette" as const },
        ].filter((f) => f.n)
      : [];
  };
  return (
    <Show when={props.works} fallback={<p class="muted">{t("plugins.offHint")}</p>}>
      <Show when={all()} fallback={<Skeleton h="80px" />}>
        <div class="col">
          <Show when={facts().length || c()?.commands?.length}>
            <div class="row wrap gap-s">
              <For each={facts()}>
                {(f) => (
                  <Badge icon={f.icon}>{t(`plugins.adds_${f.key}`, { count: f.n })}</Badge>
                )}
              </For>
              <For each={c()?.commands ?? []}>
                {(x) => (
                  <Button size="s" icon="play" tip={x.description || t("plugins.commandTip")} onClick={() => runCommand(props.plugin.id, x.id, x.title)}>
                    {x.title}
                  </Button>
                )}
              </For>
            </div>
          </Show>
          <For each={panels()}>
            {(x) => (
              <section>
                <h3 class="pl-h">
                  {x.def.title}
                  <span class="muted">{t(`plugins.place_${x.def.location.replace("-", "_")}`)}</span>
                </h3>
                <Show when={x.def.location !== "instance-tab"} fallback={<p class="muted">{t("plugins.instanceTabHint")}</p>}>
                  <PanelHost plugin={x.plugin} panel={x.def.id} />
                </Show>
              </section>
            )}
          </For>
          <Show when={!facts().length && !panels().length && !c()?.commands?.length}>
            <p class="muted">{t("plugins.worksQuietly")}</p>
          </Show>
        </div>
      </Show>
    </Show>
  );
}

function Permissions(props: { plugin: PluginInfo }) {
  const q = useQuery("plugins.permissions", () => ({ id: props.plugin.id }), { on: ["pluginsChanged"] });
  const change = async (id: string, on: boolean) => {
    if (on) await call("plugins.approve", { id: props.plugin.id, approve: [...props.plugin.missing, id].filter((x, i, a) => a.indexOf(x) === i) });
    else q.set(await call("plugins.permissions", { id: props.plugin.id, revoke: [id] }));
    await q.refetch();
  };
  const trust = () => (props.plugin.dev ? "folder" : props.plugin.signature.state);
  return (
    <Show when={q()} fallback={<Show when={q.error()} fallback={<Skeleton h="90px" />}>{(e) => <ErrorNote error={e()} retry={q.refetch} />}</Show>}>
      {(v) => (
        <div class="col">
          <Show when={v().permissions.length} fallback={<Callout tone="ok" icon="shield-check" title={t("plugins.asksNothing")} />}>
            <PermissionList
              items={v().permissions}
              control={(p) => (
                <Show when={!props.plugin.missing.includes(p.id)} fallback={<Badge tone="warn">{t("plugins.waiting")}</Badge>}>
                  <Toggle checked={!!v().permissions.find((x) => x.id === p.id)?.granted} label={tx(p.title)} onChange={(on) => change(p.id, on)} />
                </Show>
              )}
            />
            <p class="muted">{t("plugins.takeBack")}</p>
          </Show>
          <p class="muted">
            {t(`plugins.trust_${trust()}`)}. {t(`plugins.trustWhy_${trust()}`)}
          </p>
        </div>
      )}
    </Show>
  );
}

function Log(props: { plugin: PluginInfo }) {
  const q = useQuery("plugins.logs", () => ({ id: props.plugin.id }), { on: ["pluginsChanged"] });
  return (
    <div class="col">
      <div class="row between">
        <span class="muted">{q()?.memory ? t("plugins.memory", { size: bytes(q()!.memory!) }) : t("plugins.logHint")}</span>
        <Button size="s" tone="ghost" icon="refresh-cw" onClick={() => q.refetch()}>
          {t("common.refresh")}
        </Button>
      </div>
      <Show when={q()?.lines.length} fallback={<p class="muted">{t("plugins.logEmpty")}</p>}>
        <div class="pl-log mono selectable">
          <For each={q()!.lines.slice(-300)}>
            {(l) => (
              <div data-level={l.level}>
                <span class="muted num">{time(l.t)}</span> {l.msg}
              </div>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

function Community(props: { installed: string[] }) {
  const q = useQuery("plugins.index", () => ({}));
  const items = () => (q()?.items ?? []).filter((x) => !props.installed.includes(x.id));
  return (
    <Group
      title={t("plugins.community")}
      hint={t("plugins.communityHint")}
      bare
      end={<Button size="s" tone="ghost" icon="refresh-cw" tip={t("common.refresh")} onClick={async () => q.set(await call("plugins.index", { refresh: true }))} />}
    >
      <Show when={!q.error()} fallback={<Callout tone="info" icon="cloud-off" title={t("plugins.offline")}>{t("plugins.offlineHint")}</Callout>}>
        <Show when={q()} fallback={<Skeleton h="90px" r="18px" />}>
          <Show when={q()!.status !== "expired"} fallback={<Callout tone="warn" title={t("plugins.expired")}>{t("plugins.expiredHint")}</Callout>}>
            <Show
              when={items().length}
              fallback={
                <div class="card">
                  <Empty icon="store" title={q()!.items.length ? t("plugins.haveAll") : t("plugins.notOpen")}>
                    {q()!.items.length ? undefined : t("plugins.notOpenHint")}
                  </Empty>
                </div>
              }
            >
              <Show when={q()!.status === "unsigned"}>
                <div style={{ "margin-bottom": "10px" }}>
                  <Callout tone="warn">{t("plugins.indexUnsigned")}</Callout>
                </div>
              </Show>
              <div class="list">
                <For each={items()}>
                  {(x) => {
                    const v = () => x.versions.at(-1);
                    return (
                      <div class="list-row pl-row">
                        <PluginIcon />
                        <div class="grow">
                          <b class="truncate">{x.name}</b>
                          <span class="muted truncate pl-desc">{x.description}</span>
                          <span class="muted pl-desc">
                            {[x.author && t("plugins.by", { author: x.author }), x.license, v()?.publishedAt ? ago(v()!.publishedAt!) : ""].filter(Boolean).join(" · ")}
                          </span>
                        </div>
                        <Show when={v()?.permissions?.length === 0}>
                          <Badge tone="ok" icon="shield-check">
                            {t("plugins.asksNothing")}
                          </Badge>
                        </Show>
                        <Button size="s" tone="soft" icon="download" onClick={() => propose({ id: x.id })}>
                          {t("common.install")}
                        </Button>
                      </div>
                    );
                  }}
                </For>
              </div>
            </Show>
          </Show>
        </Show>
      </Show>
      <button type="button" class="pl-write muted" onClick={() => void openExternal("https://github.com/Maxi23-1/pumice/tree/main/sdk/plugin")}>
        <Icon name="code" size={15} />
        {t("plugins.writeOwn")}
      </button>
    </Group>
  );
}
