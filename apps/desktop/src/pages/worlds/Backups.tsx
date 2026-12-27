import { createMemo, For, Show } from "solid-js";
import type { WorldBackup, WorldInfo } from "../../api/types";
import { bytes, date, t, time, tx } from "../../lib/i18n";
import { useQuery } from "../../lib/query";
import { activeTasks, appSettings, runTask, setSettings } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { Badge, Button, confirm, Empty, ErrorNote, Icon, type IconName, type MenuEntry, MenuButton, openMenu, Progress, prompt, Select, Skeleton, toast } from "../../ui/kit";
import { backupWorld } from "./actions";
import { cleanName } from "./shared";

const ICON: Record<string, IconName> = { manual: "archive", automatic: "clock", before_restore: "archive-restore", before_prune: "scissors" };

export default function Backups(props: { world: WorldInfo }) {
  const w = () => props.world;
  const list = useQuery("worlds.backups", () => ({ instance: w().instance, world: w().folder }), { on: (e) => e.type === "worldsChanged" && e.instance === w().instance });
  const total = () => (list() ?? []).reduce((n, b) => n + b.size, 0);
  const task = () => activeTasks().find((x) => x.subject === w().instance && (x.kind === "worlds.backup" || x.kind === "worlds.restore"));
  const days = createMemo(() => {
    const map = new Map<string, WorldBackup[]>();
    for (const b of list() ?? []) map.set(date(b.createdAt), [...(map.get(date(b.createdAt)) ?? []), b]);
    return [...map];
  });
  const module = () => (appSettings()?.modules?.worlds ?? {}) as { keepBackups?: number };
  const keep = () => module().keepBackups ?? 10;

  const withNote = async () => {
    const label = await prompt({ title: t("worlds.noteTitle"), label: t("worlds.noteLabel"), placeholder: t("worlds.notePlaceholder"), confirm: t("worlds.backUp") });
    if (label) await backupWorld(w(), label);
  };
  const restore = async (b: WorldBackup) => {
    const yes = await confirm({ title: t("worlds.restoreTitle", { when: `${date(b.createdAt)}, ${time(b.createdAt)}` }), body: t("worlds.restoreBody"), confirm: t("worlds.restore"), icon: "archive-restore" });
    if (!yes) return;
    const r = (await runTask("worlds.restoreBackup", { instance: b.instance, world: b.world, backup: b.id })) as { previous?: WorldBackup | null };
    toast({
      tone: "ok",
      title: t("worlds.restoredTo", { name: cleanName(b.name) }),
      action: r.previous ? { label: t("common.undo"), run: () => runTask("worlds.restoreBackup", { instance: b.instance, world: b.world, backup: r.previous!.id }) } : undefined,
    });
  };
  const remove = async (b: WorldBackup) => {
    if (await confirm({ title: t("worlds.deleteBackupTitle"), body: t("worlds.deleteBackupBody", { size: bytes(b.size) }), confirm: t("shell.moveToTrash"), tone: "danger", icon: "trash-2" }))
      await toTrash("worlds.deleteBackup", { instance: b.instance, world: b.world, backup: b.id });
  };
  const menu = (b: WorldBackup): MenuEntry[] => [
    { label: t("worlds.restore"), icon: "archive-restore", disabled: w().open, onSelect: () => restore(b) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => remove(b) },
  ];
  return (
    <div class="col gap-l">
      <div class="row wrap">
        <div class="grow">
          <h2 class="wd-h2">{t("worlds.backupsTitle")}</h2>
          <p class="hint">{list()?.length ? t("worlds.backupsTotal", { count: list()!.length, size: bytes(total()) }) : t("worlds.backupsHint")}</p>
        </div>
        <Select
          label={t("worlds.keep")}
          value={keep()}
          onChange={(keepBackups) => setSettings({ modules: { worlds: { ...module(), keepBackups } } })}
          options={[5, 10, 20, 50, 0].map((n) => ({ value: n, label: n ? t("worlds.keepN", { n }) : t("worlds.keepAll") }))}
        />
        <Button icon="tag" disabled={w().open} onClick={withNote}>
          {t("worlds.withNote")}
        </Button>
        <Button tone="soft" icon="archive" disabled={w().open} onClick={() => backupWorld(w())}>
          {t("worlds.backUp")}
        </Button>
      </div>
      <Show when={task()}>
        {(x) => (
          <div class="card col gap-s" data-pad>
            <span class="soft">{tx(x().stage) || tx(x().title)}</span>
            <Progress value={x().progress} />
          </div>
        )}
      </Show>
      <Show when={list.error()}>{(e) => <ErrorNote error={e()} retry={list.refetch} />}</Show>
      <Show when={list()} fallback={<Skeleton h="200px" r="var(--p-radius-l)" />}>
        <Show when={list()!.length} fallback={<Empty icon="history" title={t("worlds.noBackups")}>{t("worlds.noBackupsBody")}</Empty>}>
          <ol class="wd-time">
            <For each={days()}>
              {([day, items]) => (
                <li>
                  <h3>{day}</h3>
                  <ul>
                    <For each={items}>
                      {(b) => (
                        <li class="wd-moment" onContextMenu={(e) => openMenu(e, menu(b))}>
                          <span class="wd-knob" data-reason={b.reason}>
                            <Icon name={ICON[b.reason] ?? "archive"} size={15} />
                          </span>
                          <div class="card">
                            <div class="grow">
                              <b class="truncate" style={{ display: "block" }}>
                                {b.label ?? t(`worlds.reason_${b.reason}`)}
                              </b>
                              <span class="muted wl-small">
                                {time(b.createdAt)} · {bytes(b.size)}
                                {b.version ? ` · ${b.version}` : ""}
                              </span>
                            </div>
                            <Show when={b.label}>
                              <Badge icon="lock" tip={t("worlds.labelKept")}>
                                {t("worlds.kept")}
                              </Badge>
                            </Show>
                            <Button size="s" icon="archive-restore" disabled={w().open} onClick={() => restore(b)}>
                              {t("worlds.restore")}
                            </Button>
                            <MenuButton size="s" tone="ghost" icon="ellipsis-vertical" tip={t("common.more")} items={() => menu(b)} />
                          </div>
                        </li>
                      )}
                    </For>
                  </ul>
                </li>
              )}
            </For>
          </ol>
        </Show>
      </Show>
    </div>
  );
}
