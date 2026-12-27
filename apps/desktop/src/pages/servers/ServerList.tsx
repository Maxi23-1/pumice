// The multiplayer list. Without `instance` it merges the lists of all instances.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { KnownServer } from "../../api/types";
import { compact, num, t } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { navigate } from "../../lib/router";
import { dragSort } from "../../lib/sort";
import { instanceById, instances } from "../../lib/state";
import { play } from "../../shell/actions";
import { openCreate } from "../../shell/create";
import { InstanceIcon } from "../../ui/art";
import { Button, Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, SearchField, Skeleton, toastError, tooltip } from "../../ui/kit";
import { cleanName, onVisible } from "../worlds/shared";
import { addServer, chooseInstance, copyAddress, copyServer, editServer, removeServer } from "./dialogs";
import { accepts, isPinging, Latency, MotdView, ping, pingError, publicAddress, ServerIcon, statusOf } from "./shared";
import "../worlds/worlds.css";
import "./servers.css";

function reorder(keys: string[], key: string, to: number) {
  const rest = keys.filter((k) => k !== key);
  rest.splice(to, 0, key);
  return rest;
}

export function ServerList(props: { instance?: string }) {
  const [text, setText] = createSignal("");
  const one = () => props.instance;
  const mine = useQuery("servers.list", () => (one() ? { instance: one()! } : undefined), { on: (e) => e.type === "serversChanged" && (!e.instance || e.instance === one()) });
  const merged = useQuery("servers.overview", () => (one() ? undefined : {}), { on: ["serversChanged", "instancesChanged"] });
  const source = () => (one() ? mine : merged);
  const rows = createMemo<(KnownServer & { index?: number })[] | undefined>(() =>
    one()
      ? mine()
          ?.filter((e) => !e.hidden)
          .map((e) => ({ address: e.address, name: e.name, icon: e.icon, instances: [one()!], index: e.index }))
      : merged(),
  );
  const shown = createMemo(() => {
    const f = text().trim().toLowerCase();
    return (rows() ?? []).filter((r) => !f || `${r.name} ${publicAddress(r.address)}`.toLowerCase().includes(f));
  });
  // Rows are plain data that a refetch replaces; key them by address so that they stay mounted.
  // While one is dragged, the order on screen is only a preview.
  const [preview, setPreview] = createSignal<string[]>();
  const keys = createMemo(() => preview() ?? [...new Set(shown().map((r) => r.address))]);
  const [drag, setDrag] = createSignal<string>();

  const move = async (address: string, to: number) => {
    const list = mine()!;
    const seen = list.filter((e) => !e.hidden);
    const from = seen.findIndex((e) => e.address === address);
    if (from < 0 || to < 0 || to >= seen.length || from === to) return;
    seen.splice(to, 0, seen.splice(from, 1)[0]!);
    mine.set(await call("servers.reorder", { instance: one()!, order: [...seen, ...list.filter((e) => e.hidden)].map((e) => e.index) }));
  };

  const menu = (r: KnownServer): MenuEntry[] => {
    const at = keys().indexOf(r.address);
    return [
      { label: t("servers.playWithOther"), icon: "play", onSelect: () => chooseInstance(r) },
      { label: t("servers.copyAddress"), icon: "clipboard", onSelect: () => copyAddress(r.address) },
      { label: t("common.refresh"), icon: "rotate-cw", onSelect: () => ping(r.address, true) },
      { separator: true },
      { label: t("common.edit"), icon: "pencil", onSelect: () => editServer(r, one()) },
      instances().length > 1 && { label: t("servers.copyTo"), icon: "copy", onSelect: () => copyServer(r) },
      !!one() && !text() && { label: t("servers.moveUp"), icon: "arrow-up", disabled: at === 0, onSelect: () => move(r.address, at - 1) },
      !!one() && !text() && { label: t("servers.moveDown"), icon: "arrow-down", disabled: at === keys().length - 1, onSelect: () => move(r.address, at + 1) },
      { separator: true },
      { label: t("common.remove"), icon: "trash-2", tone: "danger", onSelect: () => removeServer(r, r.instances) },
    ];
  };

  return (
    <div class="wl" data-part="server-list">
      <div class="wl-tools">
        <Show when={(rows()?.length ?? 0) > 5}>
          <SearchField value={text()} onInput={setText} placeholder={t("servers.search")} fieldClass="wl-search" />
        </Show>
        <span class="grow" />
        <Show when={rows()?.length}>
          <Button tone="ghost" icon="rotate-cw" tip={t("servers.refreshAll")} onClick={() => keys().forEach((a) => ping(a, true))} />
        </Show>
        <Button icon="plus" disabled={!instances().length} onClick={() => addServer({ instance: one() })}>
          {t("servers.add")}
        </Button>
      </div>
      <Show when={source().error()}>{(e) => <ErrorNote error={e()} retry={source().refetch} />}</Show>
      <Show
        when={rows()}
        fallback={
          <Show when={!source().error()}>
            <div class="col">
              <For each={[1, 2, 3]}>{() => <Skeleton h="88px" r="var(--p-radius-l)" />}</For>
            </div>
          </Show>
        }
      >
        <Show
          when={keys().length}
          fallback={
            <Show when={!text()} fallback={<Empty icon="search" title={t("common.noResults")} />}>
              <Empty
                icon="server"
                title={t("servers.emptyTitle")}
                actions={
                  <Show when={instances().length} fallback={<Button tone="primary" icon="plus" onClick={() => openCreate()}>{t("shell.newInstance")}</Button>}>
                    <Button tone="primary" icon="radar" onClick={() => navigate("/servers/find")}>
                      {t("servers.tab_find")}
                    </Button>
                    <Button icon="plus" onClick={() => addServer({ instance: one() })}>
                      {t("servers.add")}
                    </Button>
                  </Show>
                }
              >
                {t("servers.emptyBody")}
              </Empty>
            </Show>
          }
        >
          <div class="list sv-list">
            <For each={keys()}>
              {(address) => {
                const row = createMemo((old: KnownServer | undefined) => shown().find((r) => r.address === address) ?? old, undefined);
                return (
                  <Show when={row()}>
                    {(r) => (
                      <div
                        data-drag={drag() === address ? "" : undefined}
                        onPointerDown={dragSort({
                          disabled: () => !one() || !!text(),
                          move: (_, to) => setPreview(reorder(keys(), address, to)),
                          drag: (on) => {
                            setDrag(on ? address : undefined);
                            const to = preview()?.indexOf(address) ?? -1;
                            if (!on && to >= 0) move(address, to).catch(toastError).finally(() => setPreview());
                          },
                        })}
                      >
                        <Row server={r()} single={!!one()} menu={() => menu(r())} />
                      </div>
                    )}
                  </Show>
                );
              }}
            </For>
          </div>
        </Show>
      </Show>
    </div>
  );
}

function Row(props: { server: KnownServer; single: boolean; menu: () => MenuEntry[] }) {
  const s = () => props.server;
  const status = () => statusOf(s().address);
  const up = () => status()?.online;
  /** Instance that would be used by the play button: the one played last that fits. */
  const best = createMemo(() => {
    const own = s().instances.map(instanceById).filter((i) => !!i);
    const fit = (i: (typeof own)[number]) => (up() ? accepts(status()!.version, undefined, i.mcVersion) : "maybe");
    return own.find((i) => fit(i) === "yes") ?? own.find((i) => fit(i) === "maybe") ?? own[0];
  });
  const fits = () => (up() && best() ? accepts(status()!.version, undefined, best()!.mcVersion) : undefined);
  const people = () =>
    (status()?.players?.sample ?? [])
      .slice(0, 12)
      .map((p) => cleanName(p.name))
      .filter((n) => n.trim())
      .join("\n");
  const start = () => (best() && fits() !== "no" ? play(best()!.id, { type: "server", address: s().address }) : chooseInstance(s()));
  return (
    <div class="sv-row" ref={(el) => onVisible(el, () => ping(s().address))} onContextMenu={(e) => openMenu(e, props.menu())} onDblClick={() => void start()}>
      <ServerIcon src={status()?.icon ?? s().icon} size={56} />
      <div class="sv-name">
        <b class="truncate">{cleanName(s().name)}</b>
        <span class="muted wl-small truncate selectable">{publicAddress(s().address)}</span>
        <Show when={!props.single}>
          <span class="sv-has">
            <For each={s().instances.slice(0, 5)}>
              {(id) => <Show when={instanceById(id)}>{(i) => <span ref={(el) => tooltip(el, () => i().name)}><InstanceIcon instance={i()} size={18} /></span>}</Show>}
            </For>
          </span>
        </Show>
      </div>
      <div class="sv-mid">
        <Show
          when={status()}
          fallback={<Skeleton h="44px" r="var(--p-radius-s)" />}
        >
          <Show
            when={up()}
            fallback={
              <span class="sv-off">
                <Icon name="wifi-off" size={16} />
                {status()!.error ? pingError(status()!.error).title : t("shell.offline")}
              </span>
            }
          >
            <MotdView motd={status()!.motd} />
          </Show>
        </Show>
      </div>
      <div class="sv-side" data-old={isPinging(s().address) ? "" : undefined}>
        <Show when={up()}>
          <span class="sv-count" ref={(el) => tooltip(el, () => people() || t("servers.playersOf", { n: num(status()!.players?.online ?? 0), max: num(status()!.players?.max ?? 0) }))}>
            <Icon name="users" size={15} />
            <span class="num">{compact(status()!.players?.online ?? 0)}</span>
            <Latency ms={status()!.latencyMs} />
          </span>
          <Show when={fits() === "no"} fallback={<span class="muted wl-small truncate">{t("servers.withInstance", { version: best()?.mcVersion ?? "" })}</span>}>
            <span class="sv-warn wl-small truncate" ref={(el) => tooltip(el, () => t("servers.serverSays", { text: cleanName(status()!.version ?? "") }))}>
              <Icon name="triangle-alert" size={14} />
              {t("servers.wrongVersion")}
            </span>
          </Show>
        </Show>
      </div>
      <Button tone="soft" icon="play" tip={best() ? t("servers.playOn", { name: best()!.name }) : t("common.play")} onClick={start} />
      <MenuButton tone="ghost" size="s" icon="ellipsis-vertical" tip={t("common.more")} items={props.menu} />
    </div>
  );
}
