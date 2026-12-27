// Turn the project into a pack: where it goes, the progress, and what came out.
import { createSignal, Match, Show, Switch } from "solid-js";
import { ApiError, call } from "../../../api/client";
import type { RespackBuildReport, TaskInfo } from "../../../api/types";
import { saveFile } from "../../../lib/files";
import { bytes, t, tx } from "../../../lib/i18n";
import { gameOf, instanceById, instances, taskFor, waitTask } from "../../../lib/state";
import { openFolder, play } from "../../../shell/actions";
import { Button, Callout, Dialog, ErrorNote, Icon, Progress, Segmented, Select, Setting, Switch as Toggle } from "../../../ui/kit";
import type { Merge } from "./model";
import { MergeArt } from "./MergeArt";

export function BuildDialog(props: { merge: Merge; onClose: () => void }) {
  const m = props.merge;
  const p = () => m.project()!;
  const [where, setWhere] = createSignal<"instance" | "file">(p().instance || instances().length ? "instance" : "file");
  const [inst, setInst] = createSignal(instanceById(p().instance)?.id ?? instances().find((i) => i.mcVersion === p().target.mcVersion)?.id ?? instances()[0]?.id);
  const [enable, setEnable] = createSignal(true);
  const [state, setState] = createSignal<"ask" | "work" | "done">("ask");
  const [error, setError] = createSignal<unknown>();
  const [report, setReport] = createSignal<RespackBuildReport>();
  const running = () => !!inst() && !!gameOf(inst()!);
  const task = () => taskFor(p().id, "respack.build");
  const totals = () => m.plan()?.totals;
  const conflict = () => {
    const e = error();
    return e && typeof e === "object" && "code" in e && (e as ApiError).code === "conflict" && !m.working();
  };

  const go = async (overwrite = false) => {
    let path: string | undefined;
    if (where() === "file") {
      path = await saveFile({ title: t("tools.merge.saveAs"), name: `${p().output?.fileName || p().name}.zip`, extension: "zip" });
      if (!path) return;
    }
    setError();
    setState("work");
    try {
      const info = await call("respack.build", path ? { project: p().id, path, overwrite: true } : { project: p().id, instance: inst(), enable: enable() && !running(), overwrite });
      const done: TaskInfo = await waitTask(info);
      setReport(done.result as RespackBuildReport);
      setState("done");
    } catch (e) {
      setError(e);
      setState("ask");
    }
  };

  return (
    <Dialog
      open
      width={560}
      sticky={state() === "work"}
      title={state() === "done" ? t("tools.merge.doneTitle") : t("tools.merge.buildTitle", { name: p().name })}
      onClose={props.onClose}
      footer={
        <Switch>
          <Match when={state() === "ask"}>
            <Button onClick={props.onClose}>{t("common.cancel")}</Button>
            <Button tone="primary" icon="hammer" disabled={m.working() || (where() === "instance" && !inst())} onClick={() => go()}>
              {t("tools.merge.build")}
            </Button>
          </Match>
          <Match when={state() === "work"}>
            <Button onClick={() => task() && call("tasks.cancel", { id: task()!.id })}>{t("common.cancel")}</Button>
          </Match>
          <Match when={state() === "done"}>
            <Show when={where() === "instance" && inst()}>
              <Button icon="folder-open" onClick={() => openFolder(inst()!, "resourcepacks")}>
                {t("common.openFolder")}
              </Button>
              <Button
                icon="play"
                onClick={() => {
                  props.onClose();
                  return play(inst()!);
                }}
              >
                {t("tools.merge.playNow")}
              </Button>
            </Show>
            <Button tone="primary" onClick={props.onClose}>
              {t("common.done")}
            </Button>
          </Match>
        </Switch>
      }
    >
      <Switch>
        <Match when={state() === "ask"}>
          <div class="col">
            <Show when={error()}>
              <Show when={conflict()} fallback={<ErrorNote error={error()} />}>
                <Callout
                  tone="warn"
                  title={(error() as ApiError).message}
                  actions={
                    <Button size="s" onClick={() => go(true)}>
                      {t("tools.merge.replaceIt")}
                    </Button>
                  }
                >
                  {(error() as ApiError).hint}
                </Callout>
              </Show>
            </Show>
            <Segmented
              label={t("tools.merge.where")}
              value={where()}
              onChange={setWhere}
              options={[
                { value: "instance", label: t("tools.merge.toInstance"), icon: "box" },
                { value: "file", label: t("tools.merge.toFile"), icon: "file-archive" },
              ]}
            />
            <Show when={where() === "instance"} fallback={<p class="muted">{t("tools.merge.toFileHint")}</p>}>
              <div class="card">
                <Setting title={t("tools.merge.instance")}>
                  <Select label={t("tools.merge.instance")} value={inst()} onChange={setInst} options={instances().map((i) => ({ value: i.id, label: i.name, hint: i.mcVersion }))} style={{ width: "250px" }} />
                </Setting>
                <Setting title={t("tools.merge.enable")} hint={running() ? t("tools.merge.enableRunning") : t("tools.merge.enableHint")}>
                  <Toggle checked={enable() && !running()} disabled={running()} label={t("tools.merge.enable")} onChange={setEnable} />
                </Setting>
              </div>
              <Show when={instanceById(inst())?.mcVersion !== p().target.mcVersion && p().target.mcVersion}>
                <Callout tone="warn">{t("tools.merge.versionDiffers", { made: p().target.mcVersion!, has: instanceById(inst())?.mcVersion ?? "" })}</Callout>
              </Show>
            </Show>
            <Show when={totals()}>{(x) => <p class="muted num">{t("tools.merge.willHold", { files: x().files, size: bytes(x().bytes) })}</p>}</Show>
          </div>
        </Match>
        <Match when={state() === "work"}>
          <div class="mg-building">
            <MergeArt />
            <b>{tx(task()?.stage) || t("tools.merge.working")}</b>
            <Progress value={task()?.progress} label={t("tools.merge.working")} />
          </div>
        </Match>
        <Match when={state() === "done" && report()}>
          {(r) => (
            <div class="col">
              <div class="mg-done">
                <Icon name="circle-check" size={40} />
                <div>
                  <b>{p().name}</b>
                  <span class="muted num">{t("tools.merge.holds", { files: r().files, size: bytes(r().size) })}</span>
                </div>
              </div>
              <ul class="mg-facts">
                <Show when={r().enabled}>
                  <li>
                    <Icon name="check" />
                    {t("tools.merge.isOn", { name: instanceById(inst())?.name ?? "" })}
                  </li>
                </Show>
                <Show when={r().merged}>
                  <li>
                    <Icon name="check" />
                    {t("tools.merge.combinedCount", { count: r().merged })}
                  </li>
                </Show>
                <Show when={r().saved > 0}>
                  <li>
                    <Icon name="check" />
                    {t("tools.merge.savedSpace", { size: bytes(r().saved) })}
                  </li>
                </Show>
              </ul>
              <Show when={r().wrongVersion}>
                <Callout tone="warn" title={t("tools.merge.wrongVersion")}>
                  {t("tools.merge.wrongVersionHint")}
                </Callout>
              </Show>
              <Show when={r().skipped.length}>
                <Callout tone="warn" title={t("tools.merge.skippedFiles", { count: r().skipped.length })}>
                  <details class="mg-paths">
                    <summary>{t("tools.merge.showFiles")}</summary>
                    <ul class="mono selectable">
                      {r()
                        .skipped.slice(0, 50)
                        .map((s) => (
                          <li>
                            {s.path}: {s.reason}
                          </li>
                        ))}
                    </ul>
                  </details>
                </Callout>
              </Show>
            </div>
          )}
        </Match>
      </Switch>
    </Dialog>
  );
}
