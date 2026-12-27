import { createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { DiskUsage } from "../../../api/types";
import { bytes, t } from "../../../lib/i18n";
import { gameOf, taskFor } from "../../../lib/state";
import { duplicate, openFolder, removeForGood, toBin } from "../../../shell/actions";
import { Button, Setting, toast, toastError } from "../../../ui/kit";
import { Group } from "../../settings/parts";
import { run } from "../api";
import { useInst } from "../data";
import { confirmRepair } from "../ops";

export default function Manage() {
  const d = useInst();
  const busy = () => !!taskFor(d.id);
  const running = () => !!gameOf(d.id);
  const [usage, setUsage] = createSignal<DiskUsage>();
  const repair = async () => {
    if (!(await confirmRepair())) return;
    try {
      await run("game.install", { instance: d.id, repair: true });
      toast({ tone: "ok", title: t("instance.repaired") });
    } catch (e) {
      toastError(e);
    }
  };
  const max = () => Math.max(1, usage()?.folders[0]?.bytes ?? 1);
  return (
    <>
      <Group title={t("instance.care")}>
        <Setting title={t("instance.repair")} hint={t("instance.repairHint")}>
          <Button icon="wrench" disabled={busy() || running()} onClick={repair}>
            {t("instance.repair")}
          </Button>
        </Setting>
        <Setting title={t("common.duplicate")} hint={t("instance.duplicateHint")}>
          <Button icon="copy" disabled={busy()} onClick={() => duplicate(d.inst())}>
            {t("common.duplicate")}
          </Button>
        </Setting>
        <Setting title={t("instance.disk")} hint={usage() ? bytes(usage()!.instanceBytes) : t("instance.diskHint")} stack={!!usage()}>
          <Show when={usage()} fallback={<Button icon="hard-drive" onClick={async () => setUsage(await call("instances.diskUsage", { id: d.id }))}>{t("instance.measure")}</Button>}>
            <div class="ins-disk">
              <For each={usage()!.folders.filter((f) => f.bytes > 0).slice(0, 8)}>
                {(f) => (
                  <button type="button" onClick={() => openFolder(d.id, f.name.includes(".") ? "" : f.name)}>
                    <span class="truncate">{f.name}</span>
                    <span class="progress">
                      <i style={{ transform: `scaleX(${f.bytes / max()})` }} />
                    </span>
                    <span class="muted num">{bytes(f.bytes)}</span>
                  </button>
                )}
              </For>
            </div>
          </Show>
        </Setting>
      </Group>
      <Group title={t("instance.danger")}>
        <Setting title={t("instance.delete")} hint={t("instance.deleteHint")}>
          <Button icon="trash-2" disabled={busy() || running()} onClick={() => toBin(d.inst())}>
            {t("shell.moveToTrash")}
          </Button>
        </Setting>
        <Setting title={t("shell.deleteForGood")} hint={t("instance.deleteForGoodHint")}>
          <Button tone="danger" icon="trash-2" disabled={busy() || running()} onClick={() => removeForGood(d.inst())}>
            {t("shell.deleteForGood")}
          </Button>
        </Setting>
      </Group>
    </>
  );
}
