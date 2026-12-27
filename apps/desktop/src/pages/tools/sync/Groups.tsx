// The groups of instances that share things, and what was shared before.
import { createSignal, For, Show } from "solid-js";
import { ago, t, tx } from "../../../lib/i18n";
import { type Query, useRaw } from "../../../lib/query";
import { navigate } from "../../../lib/router";
import { instanceById, instances, taskFor } from "../../../lib/state";
import { InstanceIcon } from "../../../ui/art";
import { Badge, Button, Callout, confirm, Dialog, Empty, ErrorNote, MenuButton, openMenu, Skeleton, toast } from "../../../ui/kit";
import { isMissing, raw, type SyncGroup, type SyncPast, type SyncReport, task } from "../api";
import { ToolHead } from "../parts";
import { Changes } from "./Changes";
import { changeName, changeValue, itemNames } from "./model";

export const undoSync = async (id: string) => {
  await task<SyncReport>("sync.undo", { id });
  toast({ tone: "ok", title: t("tools.sync.undone") });
};

/** Say what happened, with the way back. */
export const tell = (r: SyncReport) => {
  const count = r.instances.reduce((n, i) => n + i.changes.filter((c) => !c.skipped).length, 0);
  toast({
    tone: "ok",
    title: count ? t("tools.sync.doneCount", { count }) : t("tools.sync.allSame"),
    ...(r.history ? { action: { label: t("common.undo"), run: () => undoSync(r.history!) } } : {}),
  });
};

export function Groups(props: { groups: Query<SyncGroup[]> }) {
  const [past, setPast] = createSignal<SyncGroup | true>();
  const [look, setLook] = createSignal<SyncGroup>();
  const create = () => navigate("/tools/sync/new");
  const remove = async (g: SyncGroup) => {
    if (await confirm({ title: t("tools.sync.deleteTitle", { name: g.name }), body: t("tools.sync.deleteBody"), confirm: t("common.delete"), tone: "danger", icon: "trash-2" })) await raw("sync.delete", { group: g.id });
    await props.groups.refetch();
  };
  const pause = async (g: SyncGroup) => {
    await raw("sync.update", { group: g.id, paused: !g.paused });
    await props.groups.refetch();
  };
  const menu = (g: SyncGroup) => [
    { label: t("common.edit"), icon: "pencil" as const, onSelect: () => navigate(`/tools/sync/${g.id}`) },
    { label: t("tools.sync.past"), icon: "history" as const, onSelect: () => setPast(g) },
    g.mode === "live" && { label: g.paused ? t("tools.sync.resume") : t("tools.sync.pause"), icon: g.paused ? ("play" as const) : ("pause" as const), onSelect: () => pause(g) },
    { separator: true as const },
    { label: t("common.delete"), icon: "trash-2" as const, tone: "danger" as const, onSelect: () => remove(g) },
  ];
  const status = (g: SyncGroup) => (g.lastSync ? t("tools.sync.last", { when: ago(g.lastSync) }) : t("tools.sync.notYet"));

  return (
    <>
      <ToolHead
        title={t("tools.sync.title")}
        hint={t("tools.sync.hint")}
        end={
          <Show when={props.groups()?.length}>
            <Button icon="history" onClick={() => void setPast(true)}>
              {t("tools.sync.past")}
            </Button>
            <Button tone="primary" icon="plus" onClick={create}>
              {t("tools.sync.new")}
            </Button>
          </Show>
        }
      />
      <Show when={props.groups.error()}>
        {(e) => (
          <Show when={isMissing(e())} fallback={<ErrorNote error={e()} retry={props.groups.refetch} />}>
            <Callout tone="warn" title={t("tools.missing")}>
              {t("tools.missingHint")}
            </Callout>
          </Show>
        )}
      </Show>
      <Show when={!props.groups() && !props.groups.error()}>
        <Skeleton h="130px" r="18px" />
      </Show>
      <Show when={props.groups()?.length === 0}>
        <div class="card">
          <Empty
            icon="folder-sync"
            title={t("tools.sync.empty")}
            actions={
              <Show when={instances().length > 1} fallback={<span class="muted">{t("tools.sync.needTwo")}</span>}>
                <Button tone="primary" icon="plus" onClick={create}>
                  {t("tools.sync.new")}
                </Button>
                <Button icon="history" tone="ghost" onClick={() => void setPast(true)}>
                  {t("tools.sync.past")}
                </Button>
              </Show>
            }
          >
            {t("tools.sync.emptyHint")}
          </Empty>
        </div>
      </Show>
      <div class="col">
        <For each={props.groups()}>
          {(g) => (
            <section class="card tg-group" data-part="sync-group" data-paused={g.paused ? "" : undefined} onContextMenu={(e) => openMenu(e, menu(g))}>
              <header>
                <h2 class="truncate">{g.name}</h2>
                <Badge tone={g.mode === "live" && !g.paused ? "ok" : undefined}>{g.paused ? t("tools.sync.paused") : t(`tools.sync.badge_${g.mode}`)}</Badge>
                <span class="grow muted truncate">{status(g)}</span>
                <Button icon="refresh-cw" busy={!!taskFor(g.id, "sync.")} onClick={() => void setLook(g)}>
                  {t("tools.sync.now")}
                </Button>
                <MenuButton tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(g)} />
              </header>
              <div class="tg-members">
                <For each={g.members.filter((m) => instanceById(m))}>
                  {(m) => (
                    <span>
                      <InstanceIcon instance={instanceById(m)!} size={34} />
                      <span class="truncate">{instanceById(m)!.name}</span>
                    </span>
                  )}
                </For>
              </div>
              <div class="tg-items">
                <For each={itemNames(g.items)}>{(n) => <span class="chip">{n}</span>}</For>
              </div>
              <Show when={g.conflicts.length}>
                <details class="tg-left">
                  <summary>{t("tools.sync.conflicts", { count: g.conflicts.length })}</summary>
                  <ul>
                    <For each={g.conflicts}>
                      {(c) => (
                        <li>
                          <span class="grow">
                            {changeName(c)}
                            <small class="muted">
                              {t("tools.sync.conflict", {
                                kept: changeValue(c.key, c.kept) ?? t("tools.sync.removed"),
                                from: instanceById(c.keptFrom)?.name ?? c.keptFrom,
                                lost: changeValue(c.key, c.lost) ?? t("tools.sync.removed"),
                                other: instanceById(c.lostFrom)?.name ?? c.lostFrom,
                              })}
                            </small>
                          </span>
                          <span class="muted">{ago(c.at)}</span>
                        </li>
                      )}
                    </For>
                  </ul>
                </details>
              </Show>
            </section>
          )}
        </For>
      </div>
      <Show when={look()}>{(g) => <Look group={g()} onClose={() => setLook()} />}</Show>
      <Show when={past()}>{(p) => <Past group={p() === true ? undefined : (p() as SyncGroup)} onClose={() => setPast()} />}</Show>
    </>
  );
}

/** Nothing is changed before the player has seen what will change. */
function Look(props: { group: SyncGroup; onClose: () => void }) {
  const report = useRaw<SyncReport>("sync.preview", () => ({ group: props.group.id }));
  const any = () => report()?.instances.some((i) => i.changes.some((c) => !c.skipped));
  const go = async () => {
    tell(await task<SyncReport>("sync.apply", { group: props.group.id }));
    props.onClose();
  };
  return (
    <Dialog
      open
      width={620}
      title={t("tools.sync.previewOf", { name: props.group.name })}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{any() === false ? t("common.close") : t("common.cancel")}</Button>
          <Show when={any() !== false}>
            <Button tone="primary" disabled={!report()} onClick={go}>
              {t("tools.sync.apply")}
            </Button>
          </Show>
        </>
      }
    >
      <Show when={report.error()}>{(e) => <ErrorNote error={e()} retry={report.refetch} />}</Show>
      <Show when={!report() && !report.error()}>
        <Skeleton h="160px" r="12px" />
      </Show>
      <Show when={any() === false}>
        <Callout tone="ok">{t("tools.sync.allSame")}</Callout>
      </Show>
      <Show when={report()}>{(r) => <Changes report={r()} />}</Show>
    </Dialog>
  );
}

function Past(props: { group?: SyncGroup; onClose: () => void }) {
  const list = useRaw<SyncPast[]>("sync.history", () => (props.group ? { group: props.group.id } : {}));
  const [open, setOpen] = createSignal<string>();
  return (
    <Dialog open width={640} title={t("tools.sync.past")} onClose={props.onClose}>
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show when={!list() && !list.error()}>
        <Skeleton h="120px" r="12px" />
      </Show>
      <Show when={list()?.length === 0}>
        <Empty icon="history" title={t("tools.sync.noPast")} />
      </Show>
      <div class="tg-past">
        <For each={list()}>
          {(p) => (
            <div>
              <div class="row">
                <button type="button" class="grow" aria-expanded={open() === p.id} onClick={() => setOpen(open() === p.id ? undefined : p.id)}>
                  <b>{tx(p.title)}</b>
                  <span class="muted">
                    {ago(p.at)} · {t("tools.sync.changes", { count: p.instances.reduce((n, i) => n + i.changes.length, 0) })}
                  </span>
                </button>
                <Show when={!p.undone} fallback={<span class="muted">{t("tools.sync.wasUndone")}</span>}>
                  <Button
                    size="s"
                    icon="undo-2"
                    onClick={async () => {
                      await undoSync(p.id);
                      await list.refetch();
                    }}
                  >
                    {t("common.undo")}
                  </Button>
                </Show>
              </div>
              <Show when={open() === p.id}>
                <Changes report={p} />
              </Show>
            </div>
          )}
        </For>
      </div>
    </Dialog>
  );
}
