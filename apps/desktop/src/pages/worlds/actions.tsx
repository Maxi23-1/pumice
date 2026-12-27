// What can be done to a world, from a card, a menu or the page of the world.
import { createMemo, createSignal, For, Show } from "solid-js";
import { call } from "../../api/client";
import type { Instance, WorldBackup, WorldInfo } from "../../api/types";
import { pickFile, pickFolder, saveFile } from "../../lib/files";
import { t } from "../../lib/i18n";
import { navigate, pathname } from "../../lib/router";
import { gameOf, instanceById, instances, runTask, waitTask } from "../../lib/state";
import { toTrash } from "../../lib/trash";
import { openFolder, play } from "../../shell/actions";
import { loaderName } from "../../shell/loaders";
import { InstanceIcon } from "../../ui/art";
import { Button, Callout, Checkbox, confirm, Dialog, Icon, type MenuEntry, prompt, SearchField, Segmented, toast } from "../../ui/kit";
import { cleanName, compareVersions, openDialog, sizeOf, worldPath } from "./shared";

const ref = (w: WorldInfo) => ({ instance: w.instance, world: w.folder });

export const playWorld = (w: WorldInfo) => play(w.instance, { type: "world", folder: w.folder });

export async function backupWorld(w: WorldInfo, label?: string) {
  await waitTask(await call("worlds.backup", { ...ref(w), label }));
  toast({ tone: "ok", title: t("worlds.backedUp", { name: cleanName(w.name) }) });
}

export async function renameWorld(w: WorldInfo) {
  const name = await prompt({ title: t("worlds.renameTitle"), label: t("worlds.name"), value: cleanName(w.name), confirm: t("common.rename") });
  if (name && name !== w.name) await call("worlds.rename", { ...ref(w), name });
}

export async function duplicateWorld(w: WorldInfo) {
  const name = await prompt({ title: t("worlds.duplicateTitle"), label: t("worlds.name"), value: t("worlds.copyOf", { name: cleanName(w.name) }), confirm: t("common.duplicate") });
  if (!name) return;
  await waitTask(await call("worlds.duplicate", { ...ref(w), name }));
  toast({ tone: "ok", title: t("worlds.duplicated", { name }) });
}

export async function exportWorld(w: WorldInfo) {
  const dest = await saveFile({ title: t("worlds.exportTitle"), name: `${w.folder}.zip`, extension: "zip" });
  if (!dest) return;
  await waitTask(await call("worlds.export", { ...ref(w), dest }));
  toast({ tone: "ok", title: t("worlds.exported", { name: cleanName(w.name) }) });
}

export async function deleteWorld(w: WorldInfo) {
  const [keep, setKeep] = createSignal(true);
  const big = (sizeOf(w) ?? 0) > 2 ** 30;
  const yes = await confirm({
    title: t("worlds.deleteTitle", { name: cleanName(w.name) }),
    confirm: t("shell.moveToTrash"),
    tone: "danger",
    icon: "trash-2",
    body: (
      <div class="col">
        <p>{t("worlds.deleteBody")}</p>
        <Show when={!w.problem}>
          <div class="row" onClick={() => setKeep(!keep())}>
            <Checkbox checked={keep()} onChange={setKeep} label={t("worlds.deleteBackup")} />
            <span>
              {t("worlds.deleteBackup")}
              <span class="muted" style={{ display: "block", "font-size": "var(--p-text-s)" }}>
                {big ? t("worlds.deleteBackupBig") : t("worlds.deleteBackupHint")}
              </span>
            </span>
          </div>
        </Show>
      </div>
    ),
  });
  if (!yes) return;
  const backup = keep() && !w.problem ? ((await waitTask(await call("worlds.backup", { ...ref(w), reason: "automatic" }))).result as WorldBackup) : undefined;
  const gone = await toTrash("worlds.delete", ref(w));
  if (!gone) return;
  if (pathname().startsWith(worldPath(w))) navigate("/worlds", { replace: true });
  toast({
    tone: "ok",
    title: t("worlds.deleted", { name: cleanName(w.name) }),
    body: backup || gone.permanent ? undefined : t("worlds.inTrash"),
    action: backup && { label: t("common.undo"), run: () => restore(backup) },
  });
}

/** Also brings back a world that is gone. */
export async function restore(b: WorldBackup) {
  const info = await call("worlds.restoreBackup", { instance: b.instance, world: b.world, backup: b.id });
  await waitTask(info);
  toast({ tone: "ok", title: t("worlds.restored", { name: cleanName(b.name) }) });
}

/** Bring worlds from a zip or a folder into an instance, asking for the instance when it is not known. */
export function importWorld(o: { instance?: string; source?: string } = {}) {
  openDialog((close) => <ImportDialog instance={o.instance} source={o.source} close={close} />);
}

function ImportDialog(props: { instance?: string; source?: string; close: () => void }) {
  const [source, setSource] = createSignal(props.source);
  const [to, setTo] = createSignal(props.instance ?? instances()[0]?.id);
  const run = async () => {
    const made = (await runTask("worlds.import", { instance: to()!, source: source()! })) as WorldInfo[];
    props.close();
    toast({
      tone: "ok",
      title: made.length === 1 ? t("worlds.imported", { name: cleanName(made[0]!.name) }) : t("worlds.importedMany", { count: made.length }),
      action: made.length === 1 ? { label: t("common.open"), run: () => navigate(worldPath(made[0]!)) } : undefined,
    });
  };
  return (
    <Dialog
      open
      title={t("worlds.importTitle")}
      onClose={props.close}
      footer={
        <Button tone="primary" icon="folder-input" disabled={!source() || !to()} onClick={run}>
          {t("common.import")}
        </Button>
      }
    >
      <div class="col gap-l">
        <Show
          when={source()}
          fallback={
            <div class="wl-choices">
              <button type="button" class="card" data-pad data-hover onClick={async () => setSource((await pickFile({ title: t("worlds.importZip"), extensions: ["zip"] })) ?? source())}>
                <Icon name="file-archive" size={26} />
                <b>{t("worlds.importZip")}</b>
                <span class="muted">{t("worlds.importZipHint")}</span>
              </button>
              <button type="button" class="card" data-pad data-hover onClick={async () => setSource((await pickFolder(t("worlds.importFolder"))) ?? source())}>
                <Icon name="folder-open" size={26} />
                <b>{t("worlds.importFolder")}</b>
                <span class="muted">{t("worlds.importFolderHint")}</span>
              </button>
            </div>
          }
        >
          <div class="row wl-source">
            <Icon name={/\.zip$/i.test(source()!) ? "file-archive" : "folder-open"} />
            <b class="truncate grow">{source()!.split(/[\\/]/).filter(Boolean).pop()}</b>
            <Button size="s" onClick={() => setSource()}>
              {t("worlds.importOther")}
            </Button>
          </div>
        </Show>
        <div class="col gap-s">
          <b>{t("worlds.importInto")}</b>
          <InstancePicker value={to()} onChange={setTo} />
        </div>
      </div>
    </Dialog>
  );
}

/** A short list of instances to choose from, with a filter when there are many. */
export function InstancePicker(props: { value?: string; onChange: (id: string) => void; exclude?: string; note?: (i: Instance) => { text: string; warn?: boolean } | undefined; order?: (i: Instance) => number }) {
  const [filter, setFilter] = createSignal("");
  const shown = createMemo(() => {
    const f = filter().trim().toLowerCase();
    const list = instances().filter((i) => i.id !== props.exclude && (!f || `${i.name} ${i.mcVersion}`.toLowerCase().includes(f)));
    return props.order ? [...list].sort((a, b) => props.order!(a) - props.order!(b)) : list;
  });
  return (
    <div class="col gap-s">
      <Show when={instances().length > 7}>
        <SearchField size="s" value={filter()} onInput={setFilter} placeholder={t("worlds.findInstance")} />
      </Show>
      <div class="wl-picker" role="radiogroup" aria-label={t("worlds.instance")}>
        <For each={shown()} fallback={<div class="menu-title">{t("common.noResults")}</div>}>
          {(i) => {
            const note = () => props.note?.(i);
            return (
              <button type="button" role="radio" class="menu-item" aria-checked={props.value === i.id} data-active={props.value === i.id ? "" : undefined} onClick={() => props.onChange(i.id)}>
                <InstanceIcon instance={i} size={30} />
                <span class="grow">
                  <span class="truncate" style={{ display: "block" }}>
                    {i.name}
                  </span>
                  <span class="muted wl-small">
                    {loaderName(i.loader?.kind)} {i.mcVersion}
                  </span>
                </span>
                <Show when={note()}>{(n) => <span class="wl-note" data-warn={n().warn ? "" : undefined}>{n().text}</span>}</Show>
                <Show when={props.value === i.id}>
                  <Icon name="check" />
                </Show>
              </button>
            );
          }}
        </For>
      </div>
    </div>
  );
}

export const transferWorld = (w: WorldInfo, move = false) => openDialog((close) => <TransferDialog world={w} move={move} close={close} />);

function TransferDialog(props: { world: WorldInfo; move: boolean; close: () => void }) {
  const w = props.world;
  const [mode, setMode] = createSignal<"copy" | "move">(props.move ? "move" : "copy");
  const [to, setTo] = createSignal<string>();
  const target = () => instanceById(to());
  // The core refuses a downgrade unless forced. Snapshots cannot be ordered, so it lets them pass and we only advise.
  const cmp = (v: string) => compareVersions(w.version, v);
  const older = () => !!target() && cmp(target()!.mcVersion) === 1;
  const unsure = () => !!target() && !!w.version && cmp(target()!.mcVersion) === undefined && w.version !== target()!.mcVersion;
  const newer = () => !!target() && cmp(target()!.mcVersion) === -1;
  const fewerMods = () => !!target() && w.modded && (target()!.loader?.kind ?? "") !== (instanceById(w.instance)?.loader?.kind ?? "");
  const run = async () => {
    const made = (await runTask("worlds.transfer", { ...ref(w), to: to()!, move: mode() === "move", force: older() })) as WorldInfo;
    props.close();
    if (pathname().startsWith(worldPath(w)) && mode() === "move") navigate(worldPath(made), { replace: true });
    toast({
      tone: "ok",
      title: t(mode() === "move" ? "worlds.moved" : "worlds.copied", { name: cleanName(w.name), instance: target()!.name }),
      action: { label: t("common.open"), run: () => navigate(worldPath(made)) },
    });
  };
  return (
    <Dialog
      open
      title={t("worlds.transferTitle", { name: cleanName(w.name) })}
      onClose={props.close}
      footer={
        <Button tone={older() ? "danger" : "primary"} icon={mode() === "move" ? "folder-output" : "copy"} disabled={!to()} onClick={run}>
          {older() ? t("worlds.transferAnyway") : mode() === "move" ? t("worlds.move") : t("common.copy")}
        </Button>
      }
    >
      <div class="col gap-l">
        <Segmented
          label={t("worlds.transferTitle", { name: w.name })}
          value={mode()}
          onChange={setMode}
          options={[
            { value: "copy", label: t("worlds.transferCopy"), icon: "copy" },
            { value: "move", label: t("worlds.transferMove"), icon: "folder-output" },
          ]}
        />
        <InstancePicker
          value={to()}
          onChange={setTo}
          exclude={w.instance}
          order={(i) => ({ 0: 0, "-1": 1, 1: 3 })[String(cmp(i.mcVersion))] ?? 2}
          note={(i) => (cmp(i.mcVersion) === 1 ? { text: t("worlds.olderVersion"), warn: true } : cmp(i.mcVersion) === 0 ? { text: t("worlds.sameVersion") } : undefined)}
        />
        <Show when={older()}>
          <Callout tone="danger" title={t("worlds.downgradeTitle", { from: w.version!, to: target()!.mcVersion })}>
            {t("worlds.downgradeBody")}
          </Callout>
        </Show>
        <Show when={newer()}>
          <Callout tone="info">{t("worlds.upgradeBody", { version: target()!.mcVersion })}</Callout>
        </Show>
        <Show when={unsure()}>
          <Callout tone="warn">{t("worlds.unsureBody", { from: w.version!, to: target()!.mcVersion })}</Callout>
        </Show>
        <Show when={fewerMods() && !older()}>
          <Callout tone="warn">{t("worlds.modsBody")}</Callout>
        </Show>
      </div>
    </Dialog>
  );
}

export function worldMenu(w: WorldInfo, o: { open?: boolean } = {}): MenuEntry[] {
  const busy = w.open;
  return [
    !w.problem && { label: t("common.play"), icon: "play", disabled: !!gameOf(w.instance), onSelect: () => playWorld(w) },
    o.open !== false && { label: t("common.open"), icon: "arrow-right", onSelect: () => navigate(worldPath(w)) },
    { separator: true },
    { label: t("worlds.backUp"), icon: "archive", disabled: busy, onSelect: () => backupWorld(w) },
    { label: t("common.rename"), icon: "pencil", disabled: busy || !!w.problem, onSelect: () => renameWorld(w) },
    { label: t("common.duplicate"), icon: "copy", disabled: busy || !!w.problem, onSelect: () => duplicateWorld(w) },
    instances().length > 1 && { label: t("worlds.transfer"), icon: "folder-output", disabled: busy, onSelect: () => transferWorld(w) },
    { label: t("worlds.export"), icon: "file-archive", disabled: busy, onSelect: () => exportWorld(w) },
    { label: t("common.openFolder"), icon: "folder-open", onSelect: () => openFolder(w.instance, `saves/${w.folder}`) },
    { separator: true },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", disabled: busy, onSelect: () => deleteWorld(w) },
  ];
}
