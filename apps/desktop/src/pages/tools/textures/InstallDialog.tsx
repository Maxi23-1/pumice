// Where the finished pack goes.
import { createSignal, Show } from "solid-js";
import { call } from "../../../api/client";
import type { StudioDraftInfo } from "../../../api/types";
import { saveFile } from "../../../lib/files";
import { t } from "../../../lib/i18n";
import { gameOf, instanceById, instances, waitTask } from "../../../lib/state";
import { Button, Callout, Dialog, Empty, Select, Setting, Switch, toast, toastError } from "../../../ui/kit";
import { install } from "./model";

export async function saveZip(d: StudioDraftInfo) {
  const path = await saveFile({ title: t("tools.tex.saveZip"), name: `${d.name}.zip`, extension: "zip" });
  if (!path) return;
  try {
    await waitTask(await call("studio.export", { id: d.id, path }));
    toast({ tone: "ok", title: t("tools.tex.saved", { name: d.name }) });
  } catch (e) {
    toastError(e);
  }
}

export function InstallDialog(props: { draft: StudioDraftInfo; onClose: () => void }) {
  const d = props.draft;
  const [inst, setInst] = createSignal((instanceById(d.instance) ?? instances().find((i) => i.mcVersion === d.mcVersion) ?? instances()[0])?.id);
  const [on, setOn] = createSignal(true);
  const running = () => !!inst() && !!gameOf(inst()!);
  const go = async () => {
    try {
      await install(d, inst()!, on() && !running());
      props.onClose();
    } catch (e) {
      toastError(e);
    }
  };
  return (
    <Dialog
      open
      width={500}
      title={t("tools.tex.installTitle", { name: d.name })}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="check" disabled={!inst()} onClick={go}>
            {t("tools.tex.installGo")}
          </Button>
        </>
      }
    >
      <Show when={instances().length} fallback={<Empty icon="box" title={t("tools.tex.noInstances")}>{t("tools.tex.noInstancesBody")}</Empty>}>
        <div class="col">
          <div class="card">
            <Setting title={t("tools.merge.instance")}>
              <Select label={t("tools.merge.instance")} value={inst()} onChange={setInst} options={instances().map((i) => ({ value: i.id, label: i.name, hint: i.mcVersion }))} style={{ width: "250px" }} />
            </Setting>
            <Setting title={t("tools.tex.switchOn")} hint={t(running() ? "tools.merge.enableRunning" : "tools.tex.switchOnHint")}>
              <Switch checked={on() && !running()} disabled={running()} label={t("tools.tex.switchOn")} onChange={setOn} />
            </Setting>
          </div>
          <Show when={instanceById(inst())?.mcVersion !== d.mcVersion && !d.wide}>
            <Callout tone="info">{t("tools.tex.versionDiffers", { made: d.mcVersion, has: instanceById(inst())?.mcVersion ?? "" })}</Callout>
          </Show>
        </div>
      </Show>
    </Dialog>
  );
}
