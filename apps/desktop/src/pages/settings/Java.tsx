import { For, Show } from "solid-js";
import { callRaw } from "../../api/client";
import { pickFile, pickFolder } from "../../lib/files";
import { t } from "../../lib/i18n";
import { useRaw } from "../../lib/query";
import { appSettings, setSettings, waitTask } from "../../lib/state";
import type { TaskInfo } from "../../api/types";
import { Badge, Button, confirm, Empty, Icon, MenuButton, Skeleton, toast } from "../../ui/kit";
import { Group } from "./parts";

interface Runtime {
  path: string;
  version: string;
  major: number;
  arch: string;
  vendor: string;
  managed: boolean;
}

/** Majors that some Minecraft version asks for. */
const USEFUL = [8, 17, 21, 25];

export default function JavaSettings() {
  const list = useRaw<Runtime[]>("java.list", () => ({}), { on: (e) => e.type === "task" && e.task.kind.startsWith("java.") && e.task.state !== "running" });
  const install = async (major: number) => {
    await waitTask((await callRaw("java.install", { major })) as TaskInfo);
    await list.refetch();
    toast({ tone: "ok", title: t("settings.javaInstalled", { major }) });
  };
  const remove = async (r: Runtime) => {
    if (!(await confirm({ title: t("settings.javaRemove", { major: r.major }), body: t("settings.javaRemoveBody"), confirm: t("common.remove"), tone: "danger" }))) return;
    await callRaw("java.remove", { major: r.major });
    await list.refetch();
  };
  const check = async () => {
    const path = await pickFile({ title: t("settings.javaPick"), extensions: [] });
    if (!path) return;
    const r = (await callRaw("java.probe", { path })) as Runtime;
    toast({ tone: "ok", title: `Java ${r.version}`, body: `${r.vendor} · ${r.arch}` });
  };
  const addFolder = async () => {
    const path = await pickFolder(t("settings.javaFolder"));
    if (!path) return;
    await setSettings({ dirs: { java: [...(appSettings()!.dirs?.java ?? []), path] } });
    list.set((await callRaw("java.list", { refresh: true })) as Runtime[]);
  };
  const missing = () => USEFUL.filter((m) => !list()?.some((r) => r.managed && r.major === m));

  return (
    <>
      <Group
        title={t("shell.set_java")}
        hint={t("settings.javaHint")}
        end={
          <div class="row gap-s">
            <Button size="s" icon="refresh-cw" tip={t("common.refresh")} onClick={async () => list.set((await callRaw("java.list", { refresh: true })) as Runtime[])} />
            <MenuButton size="s" icon="download" items={() => missing().map((major) => ({ label: `Java ${major}`, icon: "coffee" as const, onSelect: () => install(major) }))} disabled={!missing().length}>
              {t("settings.javaGet")}
            </MenuButton>
          </div>
        }
      >
        <Show when={list()} fallback={<Skeleton h="180px" />}>
          <For
            each={list()}
            fallback={
              <Empty icon="coffee" title={t("settings.javaNone")}>
                {t("settings.javaNoneBody")}
              </Empty>
            }
          >
            {(r) => (
              <div class="setting">
                <span class="tile-icon" style={{ width: "40px", height: "40px", display: "grid", "place-items": "center", background: "var(--p-accent-soft)", color: "var(--p-accent-text)", flex: "none" }}>
                  <Icon name="coffee" />
                </span>
                <div class="text">
                  <b>Java {r.major}</b>
                  <span class="truncate selectable" title={r.path}>
                    {r.vendor} {r.version} · {r.arch}
                  </span>
                </div>
                <div class="control">
                  <Badge tone={r.managed ? "accent" : undefined}>{r.managed ? t("settings.javaManaged") : t("settings.javaSystem")}</Badge>
                  <Show when={r.managed}>
                    <Button size="s" tone="ghost" icon="trash-2" tip={t("common.remove")} onClick={() => remove(r)} />
                  </Show>
                </div>
              </div>
            )}
          </For>
        </Show>
      </Group>
      <div class="row wrap">
        <Button icon="folder-plus" onClick={addFolder}>
          {t("settings.javaFolder")}
        </Button>
        <Button tone="ghost" icon="search" onClick={check}>
          {t("settings.javaCheck")}
        </Button>
      </div>
    </>
  );
}
