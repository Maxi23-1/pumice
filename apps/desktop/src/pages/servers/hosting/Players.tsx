// Everybody the server knows, as one list: who plays, who may come in, who decides, who may not.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { PlayerActionParams, PlayersView } from "../../../api/types";
import { num, t, tx } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { Badge, Button, Callout, confirm, Dialog, Empty, ErrorNote, Icon, MenuButton, type MenuEntry, openMenu, SearchField, Segmented, Setting, Skeleton, Switch, TextField, toast, VirtualList } from "../../../ui/kit";
import { openDialog } from "../../worlds/shared";
import type { TabProps } from "./Server";
import { clock, Face, isRunning, serverPath } from "./shared";

interface Person {
  name: string;
  uuid?: string | null;
  since?: number;
  invited: boolean;
  op: boolean;
  banned?: string;
  here: boolean;
}
type Action = PlayerActionParams["action"];
type Filter = "all" | "online" | "invited" | "banned";
const ROW = 64;

function people(v: PlayersView): Person[] {
  const map = new Map<string, Person>();
  const of = (p: { name: string; uuid?: string | null }) => {
    const k = p.name.toLowerCase();
    const old = map.get(k) ?? { name: p.name, uuid: p.uuid, invited: false, op: false, here: false };
    if (!old.uuid && p.uuid) old.uuid = p.uuid;
    map.set(k, old);
    return old;
  };
  for (const p of v.online) Object.assign(of(p), { since: p.since, here: true });
  for (const p of v.ops) of(p).op = true;
  for (const p of v.whitelist) of(p).invited = true;
  for (const p of v.banned) of(p).banned = p.reason ?? "";
  for (const p of v.known) of(p);
  const rank = (p: Person) => (p.here ? 0 : p.banned !== undefined ? 4 : p.op ? 1 : p.invited ? 2 : 3);
  return [...map.values()].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

/** Whether the lists already show what an action was meant to do. */
function landed(v: PlayersView, name: string, action: Action): boolean {
  const p = people(v).find((x) => x.name.toLowerCase() === name.toLowerCase());
  switch (action) {
    case "invite":
      return !!p?.invited;
    case "uninvite":
      return !p?.invited;
    case "op":
      return !!p?.op;
    case "deop":
      return !p?.op;
    case "ban":
      return p?.banned !== undefined;
    case "unban":
      return p?.banned === undefined;
    case "kick":
      return !p?.here;
  }
}

export default function Players(props: TabProps) {
  const id = props.server.id;
  const view = useQuery("hosting.players", () => ({ server: id }), { on: (e) => e.type === "hostingChanged" && e.server === id });
  const accounts = useQuery("accounts.list");
  const [name, setName] = createSignal("");
  const [find, setFind] = createSignal("");
  const [show, setShow] = createSignal<Filter>("all");
  const all = createMemo(() => (view() ? people(view()!) : []));
  const counts = () => ({ all: all().length, online: all().filter((p) => p.here).length, invited: all().filter((p) => p.invited || p.op).length, banned: all().filter((p) => p.banned !== undefined).length });
  const shown = createMemo(() => {
    const f = find().trim().toLowerCase();
    const s = show();
    return all().filter((p) => (!f || p.name.toLowerCase().includes(f)) && (s === "all" || (s === "online" ? p.here : s === "invited" ? p.invited || p.op : p.banned !== undefined)));
  });
  const running = () => isRunning(props.server);
  /** Starting and stopping: the lists of the server are in motion. */
  const locked = () => ["starting", "stopping"].includes(props.server.status.phase);
  const valid = () => /^[.*]?\w{1,16}$/.test(name().trim());
  const me = () => (accounts() ?? []).filter((a) => !all().some((p) => p.name.toLowerCase() === a.name.toLowerCase() && (p.op || p.invited))).slice(0, 2);

  const act = async (player: string, action: Action, reason?: string) => {
    let now = await call("hosting.playerAction", { server: id, player, action, reason });
    view.set(now);
    // A running server writes its lists itself, and later when it has to look up a new name first.
    for (const ms of [400, 900, 1800]) {
      if (landed(now, player, action)) break;
      await new Promise((r) => setTimeout(r, ms));
      await view.refetch();
      now = view() ?? now;
    }
    if (landed(now, player, action)) toast({ tone: "ok", title: t(`hosting.did_${action}`, { name: player }) });
    else
      toast({
        tone: "warn",
        title: t("hosting.notLanded", { name: player }),
        body: t("hosting.notLandedBody"),
        action: { label: t("hosting.toConsole"), run: () => navigate(serverPath(id)) },
      });
  };
  const add = async (action: Action) => {
    await act(name().trim(), action);
    setName("");
  };
  const makeOp = async (p: string) => {
    if (await confirm({ title: t("hosting.opTitle", { name: p }), body: t("hosting.opBody"), confirm: t("hosting.act_op"), icon: "crown" })) await act(p, "op");
  };
  const remove = (p: string, action: "kick" | "ban") => openDialog((close) => <ReasonDialog player={p} action={action} close={close} onYes={(reason) => act(p, action, reason)} />);

  const menu = (p: Person): MenuEntry[] =>
    p.banned !== undefined
      ? [{ label: t("hosting.act_unban"), icon: "undo-2", disabled: locked(), onSelect: () => act(p.name, "unban") }]
      : [
          p.op
            ? { label: t("hosting.act_deop"), icon: "crown", disabled: locked(), onSelect: () => act(p.name, "deop") }
            : { label: t("hosting.act_op"), icon: "crown", disabled: locked(), onSelect: () => makeOp(p.name) },
          p.invited
            ? { label: t("hosting.act_uninvite"), icon: "x", disabled: locked(), onSelect: () => act(p.name, "uninvite") }
            : { label: t("hosting.act_invite"), icon: "user-plus", disabled: locked(), onSelect: () => act(p.name, "invite") },
          { separator: true },
          p.here && { label: t("hosting.act_kick"), icon: "log-out", tone: "danger", onSelect: () => remove(p.name, "kick") },
          { label: t("hosting.act_ban"), icon: "ban", tone: "danger", disabled: locked(), onSelect: () => remove(p.name, "ban") },
        ];

  return (
    <Show when={view()} fallback={<Show when={view.error()} fallback={<Skeleton h="320px" r="var(--p-radius-l)" />}>{(e) => <ErrorNote error={e()} retry={view.refetch} />}</Show>}>
      {(v) => (
        <div class="hst-stack" data-part="hosting-players">
          <Show when={v().warning}>
            {(w) => (
              <Callout
                tone={v().whitelistEnabled ? "warn" : "danger"}
                title={t("hosting.openTitle")}
                actions={
                  <Button size="s" onClick={() => navigate(`${serverPath(id, "settings")}?q=${encodeURIComponent("online-mode")}`)}>
                    {t("hosting.toSettings")}
                  </Button>
                }
              >
                {tx(w())}
              </Callout>
            )}
          </Show>
          <div class="card">
            <Setting title={t("hosting.whitelist")} hint={t(v().whitelistEnabled ? "hosting.whitelistOn" : "hosting.whitelistOff")}>
              <Switch label={t("hosting.whitelist")} checked={v().whitelistEnabled} disabled={locked()} onChange={async (enabled) => view.set(await call("hosting.whitelist", { server: id, enabled }))} />
            </Setting>
            <div class="setting" data-stack>
              <form
                class="hst-add"
                onSubmit={(e) => {
                  e.preventDefault();
                }}
              >
                <TextField
                  fieldClass="grow"
                  icon="user-plus"
                  value={name()}
                  onInput={setName}
                  placeholder={t("hosting.playerName")}
                  maxLength={17}
                  invalid={!!name().trim() && !valid()}
                  aria-label={t("hosting.playerName")}
                />
                <Button tone="primary" type="submit" disabled={!valid() || locked()} onClick={() => add("invite")}>
                  {t("hosting.act_invite")}
                </Button>
                <MenuButton
                  icon="ellipsis"
                  tip={t("common.more")}
                  disabled={!valid() || locked()}
                  items={() => [
                    { label: t("hosting.act_op"), icon: "crown", onSelect: async () => (await makeOp(name().trim()), setName("")) },
                    { label: t("hosting.act_ban"), icon: "ban", tone: "danger", onSelect: () => (remove(name().trim(), "ban"), setName("")) },
                  ]}
                />
              </form>
              <Show when={me().length && !locked()}>
                <div class="row wrap gap-s">
                  <For each={me()}>
                    {(a) => (
                      <button type="button" class="chip" onClick={() => makeOp(a.name).catch(() => {})}>
                        <Icon name="crown" />
                        {t("hosting.addMe", { name: a.name })}
                      </button>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </div>
          <Show
            when={all().length}
            fallback={
              <Empty icon="users" title={t("hosting.noPlayers")}>
                {t("hosting.noPlayersBody")}
              </Empty>
            }
          >
            <div class="hst-list-tools">
              <Segmented
                label={t("hosting.tab_players")}
                value={show()}
                onChange={setShow}
                options={(["all", "online", "invited", "banned"] as const).map((x) => ({ value: x, label: `${t(`hosting.show_${x}`)} ${num(counts()[x])}` }))}
              />
              <span class="grow" />
              <Show when={all().length > 8}>
                <SearchField size="s" value={find()} onInput={setFind} placeholder={t("hosting.findPlayer")} fieldClass="hst-find" />
              </Show>
            </div>
            <Show when={shown().length} fallback={<Empty icon="search" title={t("common.noResults")} />}>
              <div class="list">
                <VirtualList items={shown()} rowHeight={ROW}>
                  {(p) => (
                    <div class="hst-person" data-off={p.banned !== undefined ? "" : undefined} onContextMenu={(e) => openMenu(e, menu(p))}>
                      <Face name={p.name} uuid={p.uuid} size={38} />
                      <span class="grow">
                        <b class="truncate selectable">{p.name}</b>
                        <span class="muted truncate">
                          {p.here ? t("hosting.playsSince", { time: clock(p.since!) }) : p.banned !== undefined ? p.banned || t("hosting.bannedNote") : p.op ? t("hosting.opNote") : p.invited ? t("hosting.invitedNote") : t("hosting.knownNote")}
                        </span>
                      </span>
                      <span class="row gap-s hst-person-tags">
                        <Show when={p.here}>
                          <Badge tone="ok">{t("hosting.online")}</Badge>
                        </Show>
                        <Show when={p.op}>
                          <Badge tone="accent" icon="crown">
                            {t("hosting.operator")}
                          </Badge>
                        </Show>
                        <Show when={p.invited && p.banned === undefined}>
                          <Badge icon="user-check">{t("hosting.invited")}</Badge>
                        </Show>
                        <Show when={p.banned !== undefined}>
                          <Badge tone="danger" icon="ban">
                            {t("hosting.banned")}
                          </Badge>
                        </Show>
                      </span>
                      <Show when={p.here && running()}>
                        <Button size="s" onClick={() => remove(p.name, "kick")}>
                          {t("hosting.act_kick")}
                        </Button>
                      </Show>
                      <Show when={p.banned !== undefined}>
                        <Button size="s" disabled={locked()} onClick={() => act(p.name, "unban")}>
                          {t("hosting.act_unban")}
                        </Button>
                      </Show>
                      <Show when={p.banned === undefined && !p.here && !p.invited && !p.op}>
                        <Button size="s" disabled={locked()} onClick={() => act(p.name, "invite")}>
                          {t("hosting.act_invite")}
                        </Button>
                      </Show>
                      <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(p)} />
                    </div>
                  )}
                </VirtualList>
              </div>
            </Show>
          </Show>
        </div>
      )}
    </Show>
  );
}

function ReasonDialog(props: { player: string; action: "kick" | "ban"; close: () => void; onYes: (reason?: string) => Promise<unknown> }) {
  const [reason, setReason] = createSignal("");
  return (
    <Dialog
      open
      secure
      width={440}
      title={t(`hosting.${props.action}Title`, { name: props.player })}
      onClose={props.close}
      footer={
        <>
          <Button onClick={props.close}>{t("common.cancel")}</Button>
          <Button
            tone="danger"
            icon={props.action === "ban" ? "ban" : "log-out"}
            onClick={async () => {
              await props.onYes(reason().trim() || undefined);
              props.close();
            }}
          >
            {t(`hosting.act_${props.action}`)}
          </Button>
        </>
      }
    >
      <div class="col">
        <p class="soft">{t(`hosting.${props.action}Body`)}</p>
        <label class="label">
          <span>{t("hosting.reason")}</span>
          <TextField value={reason()} onInput={setReason} maxLength={200} placeholder={t("hosting.reasonHint")} autofocus />
        </label>
      </div>
    </Dialog>
  );
}
