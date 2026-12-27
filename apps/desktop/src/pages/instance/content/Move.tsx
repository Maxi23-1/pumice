// Take mods to another instance. Every mod gets the version that fits over there.
import { createEffect, createSignal, For, Show } from "solid-js";
import { call } from "../../../api/client";
import type { ContentEntry, InstallPlan, Instance } from "../../../api/types";
import { t, tx } from "../../../lib/i18n";
import { navigate } from "../../../lib/router";
import { instances, runTask, waitTask } from "../../../lib/state";
import { loaderName } from "../../../shell/loaders";
import { InstanceIcon } from "../../../ui/art";
import { Button, Checkbox, Dialog, Empty, ErrorNote, Icon, Spinner, toast, toastError } from "../../../ui/kit";
import type { InstData } from "../data";
import { reload, what } from "../ops";

export function MoveDialog(props: { d: InstData; entries: ContentEntry[]; onClose: () => void }) {
  // Those where the files are most likely to work come first.
  const fit = (i: Instance) => Number(i.mcVersion === props.d.inst().mcVersion) * 2 + Number(i.loader?.kind === props.d.inst().loader?.kind);
  const others = () => instances().filter((i) => i.id !== props.d.id && (i.game ?? "java") === "java").sort((a, b) => fit(b) - fit(a));
  const [to, setTo] = createSignal<string>();
  const [plan, setPlan] = createSignal<InstallPlan>();
  const [error, setError] = createSignal<unknown>();
  const [away, setAway] = createSignal(false);
  const known = () => props.entries.filter((e) => e.origin);
  const local = () => props.entries.filter((e) => !e.origin);
  const items = () => known().map((e) => ({ provider: e.origin!.provider, projectId: e.origin!.projectId, kind: e.kind }));
  createEffect(() => {
    const target = to();
    setPlan();
    setError();
    if (!target || !known().length) return;
    call("content.install", { instance: target, items: items(), dryRun: true }).then(
      (r) => to() === target && setPlan(r.plan ?? undefined),
      (e) => to() === target && setError(e),
    );
  });
  const missing = () => plan()?.problems.filter((p) => p.serious) ?? [];
  const name = () => instances().find((i) => i.id === to())?.name ?? "";
  const go = async () => {
    const target = to()!;
    // The list belongs to the dialog and is gone once it closes.
    const { d, entries } = { d: props.d, entries: [...props.entries] };
    const files = local();
    const leave = away();
    const there = name();
    const steps = plan()?.steps.filter((s) => s.reason === "requested") ?? [];
    props.onClose();
    try {
      // What has no version over there stays here.
      if (steps.length) {
        const r = await call("content.install", { instance: target, items: steps.map((s) => ({ provider: s.provider, projectId: s.projectId, versionId: s.versionId, kind: s.kind })), force: true });
        if (r.task) await waitTask(r.task);
      }
      if (files.length) {
        const info = await call("app.info");
        const sep = info.instancesDir.includes("\\") ? "\\" : "/";
        const path = (e: ContentEntry) => [info.instancesDir, d.id, "minecraft", ...`${e.path}${e.enabled ? "" : ".disabled"}`.split("/")].join(sep);
        await runTask("content.installFiles", { instance: target, paths: files.map(path) });
      }
      // Only what is really over there may leave this instance.
      const over = await call("content.list", { instance: target });
      const gone = entries.filter((e) => over.some((i) => (e.origin ? i.entry.origin?.projectId === e.origin.projectId : i.entry.sha1 === e.sha1)));
      if (leave && gone.length) {
        await call("content.remove", { instance: d.id, paths: gone.map((e) => e.path) });
        await reload(d);
      }
      toast({ tone: "ok", title: t(leave ? "instance.moved" : "instance.copied", { count: gone.length, name: there }), action: { label: t("common.open"), run: () => navigate(`/instance/${encodeURIComponent(target)}/content`) } });
    } catch (e) {
      toastError(e);
    }
  };
  const waiting = () => !!to() && known().length > 0 && !plan() && !error();
  return (
    <Dialog
      open
      title={t("instance.moveTitle", { what: what(props.entries.length, props.entries[0]!.name) })}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="arrow-right" disabled={!to() || waiting() || !!error()} onClick={go}>
            {t(away() ? "instance.move" : "common.copy")}
          </Button>
        </>
      }
    >
      <div class="col">
        <Show when={others().length} fallback={<Empty icon="box" title={t("instance.noOther")} />}>
          <div class="ins-targets" role="radiogroup" aria-label={t("instance.instanceToUse")}>
            <For each={others()}>
              {(i) => (
                <button type="button" role="radio" aria-checked={to() === i.id} onClick={() => setTo(i.id)}>
                  <InstanceIcon instance={i} size={34} />
                  <span class="grow">
                    <b class="truncate">{i.name}</b>
                    <span class="muted">
                      {loaderName(i.loader?.kind)} {i.mcVersion}
                    </span>
                  </span>
                  <Show when={to() === i.id}>
                    <Icon name="check" />
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={waiting()}>
          <p class="row gap-s muted">
            <Spinner size={16} /> {t("instance.checkingFit")}
          </p>
        </Show>
        <Show when={error()}>
          <ErrorNote error={error()} />
        </Show>
        <Show when={plan()}>
          <Show when={missing().length} fallback={<p class="row gap-s soft"><Icon name="circle-check" style={{ color: "var(--p-ok)" }} /> {t("instance.allFit", { name: name() })}</p>}>
            <div class="callout" data-tone="warn">
              <Icon name="triangle-alert" />
              <div>
                <For each={missing()}>{(p) => <div>{tx(p.message)}</div>}</For>
              </div>
            </div>
          </Show>
        </Show>
        <button type="button" class="row gap-s" onClick={() => setAway(!away())}>
          <Checkbox checked={away()} onChange={(v) => setAway(v)} label={t("instance.removeHere")} />
          <span>{t("instance.removeHere")}</span>
        </button>
      </div>
    </Dialog>
  );
}
