// Copies of a server to go back to.
import { createMemo, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { BackupPolicy, HostBackup } from "../../../api/types";
import { ago, bytes, dateTime, num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { toTrash } from "../../../lib/trash";
import { Badge, Button, confirm, Empty, ErrorNote, Icon, type IconName, MenuButton, type MenuEntry, openMenu, prompt, Select, Setting, Skeleton, Switch, toast, toastError, tooltip } from "../../../ui/kit";
import type { TabProps } from "./Server";
import { body, done, fileTask, isActive, run, softwareName } from "./shared";

const ICON: Record<HostBackup["reason"], IconName> = { manual: "bookmark", scheduled: "clock", stopped: "circle-stop", before_update: "download", before_restore: "undo-2" };

export default function Backups(props: TabProps) {
  const s = () => props.server;
  const id = props.server.id;
  const list = useQuery("hosting.backups", () => ({ server: id }), { on: (e) => (e.type === "hostingChanged" && e.server === id) || (e.type === "task" && e.task.subject === id && e.task.state === "done") });
  const busy = () => !!fileTask(id);
  const moving = () => ["starting", "stopping"].includes(s().status.phase);
  const policy = (): Required<BackupPolicy> => ({ everyHours: 6, onStop: false, keep: 8, ...s().backups });
  const save = async (p: Partial<BackupPolicy>) => {
    try {
      await call("hosting.update", { server: id, backups: { ...policy(), ...p } });
      await props.refresh();
    } catch (e) {
      toastError(e);
    }
  };
  const total = createMemo(() => (list() ?? []).reduce((n, b) => n + b.size, 0));

  const make = async () => {
    const b = await run("hosting.backup", { server: id });
    await list.refetch();
    toast({ tone: "ok", title: t("hosting.backedUp"), action: { label: t("hosting.nameIt"), run: () => name(b) } });
  };
  const name = async (b: HostBackup) => {
    const label = await prompt({ title: t("hosting.nameBackup"), label: t("hosting.backupName"), value: b.label ?? "", placeholder: t("hosting.backupNameHint"), confirm: t("common.save") });
    if (label === undefined) return;
    await call("hosting.labelBackup", { server: id, backup: b.id, label });
    await list.refetch();
  };
  const unname = async (b: HostBackup) => {
    await call("hosting.labelBackup", { server: id, backup: b.id, label: null });
    await list.refetch();
  };
  const other = (b: HostBackup) => b.software !== s().software || b.mcVersion !== s().mcVersion;
  const restore = async (b: HostBackup) => {
    const yes = await confirm({
      title: t("hosting.restoreTitle", { when: dateTime(b.createdAt) }),
      confirm: t("hosting.restore"),
      tone: "danger",
      icon: "archive-restore",
      body: body(() => (
        <div class="col">
          <p>{t("hosting.restoreBody")}</p>
          <Show when={other(b)}>
            <p>{t("hosting.restoreVersion", { version: `${softwareName(b.software)} ${b.mcVersion}` })}</p>
          </Show>
          <Show when={isActive(s())}>
            <p>{t("hosting.restoreStops", { count: s().status.players.length })}</p>
          </Show>
        </div>
      )),
    });
    if (!yes) return;
    if (isActive(s())) await done(await call("hosting.stop", { server: id }));
    const r = await run("hosting.restoreBackup", { server: id, backup: b.id });
    await list.refetch();
    toast({ tone: "ok", title: t("hosting.restored"), action: { label: t("common.undo"), run: async () => void (await run("hosting.restoreBackup", { server: id, backup: r.previous.id })) } });
  };
  const remove = async (b: HostBackup) => {
    if (!(await confirm({ title: t("hosting.dropTitle", { when: dateTime(b.createdAt) }), body: t("hosting.dropBody"), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" }))) return;
    await toTrash("hosting.deleteBackup", { server: id, backup: b.id });
    await list.refetch();
  };
  const menu = (b: HostBackup): MenuEntry[] => [
    { label: t("hosting.restore"), icon: "archive-restore", disabled: busy() || moving(), onSelect: () => restore(b) },
    { label: t(b.label ? "common.rename" : "hosting.nameIt"), icon: "pencil", onSelect: () => name(b) },
    !!b.label && { label: t("hosting.unname"), icon: "x", onSelect: () => unname(b) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: busy(), onSelect: () => remove(b) },
  ];

  return (
    <div class="hst-stack" data-part="hosting-backups">
      <div class="card">
        <Setting title={t("hosting.backupNow")} hint={t("hosting.backupNowHint")}>
          <Button tone="primary" icon="archive" busy={busy()} disabled={moving() || s().status.phase === "not_installed"} onClick={make}>
            {t("hosting.backUp")}
          </Button>
        </Setting>
        <Setting title={t("hosting.every")} hint={t("hosting.everyHint")}>
          <Select
            label={t("hosting.every")}
            value={policy().everyHours}
            onChange={(everyHours) => save({ everyHours })}
            style={{ "min-width": "170px" }}
            options={[...new Set([0, 1, 3, 6, 12, 24, policy().everyHours])].sort((a, b) => a - b).map((h) => ({ value: h, label: h ? t("hosting.everyHours", { count: h }) : t("common.never") }))}
          />
        </Setting>
        <Setting title={t("hosting.onStop")} hint={t("hosting.onStopHint")}>
          <Switch label={t("hosting.onStop")} checked={policy().onStop} onChange={(onStop) => save({ onStop })} />
        </Setting>
        <Setting title={t("hosting.keep")} hint={t("hosting.keepHint")}>
          <Select
            label={t("hosting.keep")}
            value={policy().keep}
            onChange={(keep) => save({ keep })}
            style={{ "min-width": "170px" }}
            options={[...new Set([3, 5, 8, 15, 30, 0, policy().keep])].sort((a, b) => (a || 1e9) - (b || 1e9)).map((n) => ({ value: n, label: n ? t("hosting.keepLast", { count: n }) : t("common.all") }))}
          />
        </Setting>
      </div>
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show when={list()} fallback={<Show when={!list.error()}><Skeleton h="180px" r="var(--p-radius-l)" /></Show>}>
        <Show
          when={list()!.length}
          fallback={
            <Empty icon="history" title={t("hosting.noBackups")}>
              {t("hosting.noBackupsBody")}
            </Empty>
          }
        >
          <section class="hst-group">
            <h2>
              {t("hosting.backupCount", { count: list()!.length })} <span class="muted num">{bytes(total())}</span>
            </h2>
            <div class="list">
              <For each={list()}>
                {(b) => (
                  <div class="hst-item" onContextMenu={(e) => openMenu(e, menu(b))}>
                    <span class="hst-round" data-named={b.label ? "" : undefined}>
                      <Icon name={ICON[b.reason]} />
                    </span>
                    <span class="grow">
                      <b class="truncate">{b.label ?? t(`hosting.why_${b.reason}`)}</b>
                      <span class="muted truncate" title={dateTime(b.createdAt)}>
                        {[ago(b.createdAt), dateTime(b.createdAt), bytes(b.size), other(b) ? `${softwareName(b.software)} ${b.mcVersion}` : ""].filter(Boolean).join(" · ")}
                      </span>
                    </span>
                    <Show when={b.skipped?.length}>
                      <span ref={(el) => tooltip(el, () => b.skipped!.slice(0, 8).join("\n"))}>
                        <Badge tone="warn" icon="triangle-alert">
                          {t("hosting.skippedFiles", { n: num(b.skipped!.length) })}
                        </Badge>
                      </span>
                    </Show>
                    <Button size="s" icon="archive-restore" disabled={busy() || moving()} onClick={() => restore(b)}>
                      {t("hosting.restore")}
                    </Button>
                    <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(b)} />
                  </div>
                )}
              </For>
            </div>
          </section>
        </Show>
      </Show>
    </div>
  );
}
