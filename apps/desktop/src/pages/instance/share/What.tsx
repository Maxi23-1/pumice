// What goes along with the mods, in a code and for followers.
import { type Accessor, createMemo, createSignal, For, type JSX, Show } from "solid-js";
import type { ExportItem, ExportPreview, LeftOut, ShareInclude } from "../../../api/types";
import { bytes, t } from "../../../lib/i18n";
import type { Query } from "../../../lib/query";
import { Badge, Button, Callout, Checkbox, Icon, type IconName, SearchField, Switch } from "../../../ui/kit";
import type { InstData } from "../data";

/** Settings files that fit into one code. */
const ROOM = 48 * 1024;
type Part = "look" | "options" | "keybinds" | "settings" | "servers";
const PARTS: [Part, IconName][] = [
  ["look", "palette"],
  ["options", "sliders-horizontal"],
  ["keybinds", "keyboard"],
  ["settings", "memory-stick"],
  ["servers", "server"],
];
/** The core never puts these into a code, whatever is asked for. */
export const refused = (i: ExportItem) => i.risks.some((r) => r !== "server_address") || i.size > ROOM;

export interface What {
  include: Accessor<ShareInclude>;
  on: (p: Part) => boolean;
  flip: (p: Part) => void;
  /** Why a part has nothing to give, or nothing. */
  lacks: (p: Part) => string | undefined;
  configs: Accessor<ExportItem[]>;
  picked: (path: string) => boolean;
  pick: (paths: string[], on: boolean) => void;
  size: Accessor<number>;
}

export function createWhat(d: InstData, disk: Query<ExportPreview>): What {
  const [parts, setParts] = createSignal<ReadonlySet<Part>>(new Set(["look"]));
  const [files, setFiles] = createSignal<ReadonlySet<string>>(new Set());
  const items = (kind: string) => disk()?.groups.find((g) => g.kind === kind)?.items ?? [];
  const has = (file: string) => !disk() || items("game_files").some((i) => i.path === file);
  const lacks = (p: Part) => {
    if (p === "servers") return has("servers.dat") ? undefined : t("share.noServers");
    if (p === "options" || p === "keybinds") return has("options.txt") ? undefined : t("share.noOptions");
    if (p !== "settings") return;
    const o = d.inst().overrides;
    return o?.memory?.mode === "fixed" || o?.jvmArgs?.length || o?.jvmPreset ? undefined : t("share.noSettings");
  };
  const on = (p: Part) => parts().has(p) && !lacks(p);
  const configs = createMemo(() => items("configs"));
  const chosen = createMemo(() => configs().filter((c) => files().has(c.path) && !refused(c)));
  return {
    include: createMemo(() => ({ look: on("look"), options: on("options"), keybinds: on("keybinds"), settings: on("settings"), servers: on("servers"), configs: chosen().map((c) => c.path) })),
    on,
    flip: (p) =>
      setParts((s) => {
        const next = new Set(s);
        if (!next.delete(p)) next.add(p);
        return next;
      }),
    lacks,
    configs,
    picked: (p) => files().has(p),
    pick: (paths, v) =>
      setFiles((s) => {
        const next = new Set(s);
        for (const p of paths) v ? next.add(p) : next.delete(p);
        return next;
      }),
    size: createMemo(() => chosen().reduce((n, c) => n + c.size, 0)),
  };
}

export function WhatList(props: { what: What; mods: JSX.Element }) {
  const w = props.what;
  const [open, setOpen] = createSignal(false);
  const [find, setFind] = createSignal("");
  const free = () => w.configs().filter((c) => !refused(c));
  const count = () => w.include().configs!.length;
  const shown = () => w.configs().filter((c) => c.path.toLowerCase().includes(find().trim().toLowerCase()));
  return (
    <div class="card sh-what">
      <h3>{t("share.goesIn")}</h3>
      <div class="setting">
        <Icon name="blocks" />
        <div class="text">
          <b>{t("share.mods")}</b>
          <span>{props.mods}</span>
        </div>
        <span class="sh-always">
          <Icon name="check" size={16} /> {t("share.always")}
        </span>
      </div>
      <For each={PARTS}>
        {([p, icon]) => (
          <div class="setting" data-off={w.lacks(p) ? "" : undefined}>
            <Icon name={icon} />
            <div class="text">
              <b>{t(`share.part_${p}`)}</b>
              <span>{w.lacks(p) ?? t(`share.part_${p}Hint`)}</span>
            </div>
            <div class="control">
              <Switch checked={w.on(p)} disabled={!!w.lacks(p)} label={t(`share.part_${p}`)} onChange={() => w.flip(p)} />
            </div>
          </div>
        )}
      </For>
      <Show when={w.on("servers")}>
        <Callout tone="warn" title={t("share.serversWarn")}>
          {t("share.serversWarnBody")}
        </Callout>
      </Show>
      <div class="setting" data-off={w.configs().length ? undefined : ""}>
        <Icon name="file-code" />
        <div class="text">
          <b>{t("share.configs")}</b>
          <span>{!w.configs().length ? t("share.noConfigs") : count() ? t("share.configsChosen", { count: count(), size: bytes(w.size()) }) : t("share.configsHint")}</span>
        </div>
        <Show when={w.configs().length}>
          <Button size="s" iconEnd={open() ? "chevron-up" : "chevron-down"} aria-expanded={open()} onClick={() => setOpen(!open())}>
            {t("share.choose")}
          </Button>
        </Show>
      </div>
      <Show when={open() && w.configs().length}>
        <div class="sh-configs">
          <div class="row">
            <Checkbox label={t("common.all")} checked={count() === 0 ? false : count() === free().length ? true : "mixed"} onChange={(v) => w.pick(free().map((c) => c.path), v)} />
            <Show when={w.configs().length > 8} fallback={<span class="grow muted">{t("common.all")}</span>}>
              <SearchField size="s" fieldClass="grow" value={find()} onInput={setFind} placeholder={t("common.search")} aria-label={t("common.search")} />
            </Show>
          </div>
          <div class="sh-scroll">
            <For each={shown()} fallback={<p class="muted">{t("common.noResults")}</p>}>
              {(c) => (
                <div class="sh-config" data-off={refused(c) ? "" : undefined} onClick={() => !refused(c) && w.pick([c.path], !w.picked(c.path))}>
                  <Show when={!refused(c)} fallback={<Icon name="lock" size={18} />}>
                    <Checkbox label={c.name} checked={w.picked(c.path)} onChange={(v) => w.pick([c.path], v)} />
                  </Show>
                  <span class="grow truncate">{c.path.replace(/^config\//, "")}</span>
                  <Show when={refused(c)} fallback={<span class="muted">{bytes(c.size)}</span>}>
                    <Badge tone="warn">{t(c.size > ROOM ? "share.tooLarge" : `share.risk_${c.risks[0]}`)}</Badge>
                  </Show>
                </div>
              )}
            </For>
          </div>
        </div>
        <Show when={w.size() > ROOM}>
          <Callout tone="warn">{t("share.configsTooMuch", { max: bytes(ROOM) })}</Callout>
        </Show>
      </Show>
    </div>
  );
}

/** Things that stay behind, with the reason once and not per file. */
export function LeftOutList(props: { items: LeftOut[]; hint?: boolean }) {
  const groups = () => (["not_public", "licence", "private", "too_large"] as const).map((reason) => ({ reason, items: props.items.filter((i) => i.reason === reason) })).filter((g) => g.items.length);
  return (
    <Show when={props.items.length}>
      <div class="sh-left">
        <b>
          <Icon name="circle-alert" size={17} /> {t("share.left", { count: props.items.length })}
        </b>
        <For each={groups()}>
          {(g) => (
            <div>
              <span class="muted">{t(`share.left_${g.reason}`)}</span>
              <ul>
                <For each={g.items.slice(0, 8)}>{(i) => <li>{i.name}</li>}</For>
                <Show when={g.items.length > 8}>
                  <li class="muted">{t("share.andMore", { count: g.items.length - 8 })}</li>
                </Show>
              </ul>
            </div>
          )}
        </For>
      </div>
    </Show>
  );
}
