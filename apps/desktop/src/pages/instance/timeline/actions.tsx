// Everything that can be done with a point of the history.
import { createSignal, For, onMount, Show } from "solid-js";
import { call } from "../../../api/client";
import type { Instance, Retention, Timeline, TimelineEntry, TimelineUsage } from "../../../api/types";
import { bytes, num, t } from "../../../lib/i18n";
import { useQuery } from "../../../lib/query";
import { navigate, setQuery } from "../../../lib/router";
import { gameOf, runTask } from "../../../lib/state";
import { Button, Checkbox, confirm, Dialog, type MenuEntry, prompt, Segmented, Skeleton, TextField, toast, toastError } from "../../../ui/kit";
import type { InstData } from "../data";
import { moment } from "./model";

interface Restored {
  before: string;
  snapshot: string;
  filesChanged: number;
}

export const nameOf = (e: TimelineEntry) => e.label ?? moment(e.at);
export const running = (d: InstData) => !!gameOf(d.id);

/** Bring a point back, whole or only `only`. The present is recorded by the core, so there is always a way back. */
export async function restore(d: InstData, snapshot: string, opts: { only?: string[]; title: string; back?: string }): Promise<Restored | undefined> {
  try {
    const r = (await runTask("timeline.restore", { instance: d.id, snapshot, only: opts.only ?? [] })) as Restored;
    await d.content.refetch();
    if (r.before === r.snapshot) toast({ tone: "info", title: t("timeline.alreadySame") });
    else toast({ tone: "ok", title: opts.title, body: t("timeline.changedFiles", { count: r.filesChanged }), action: { label: opts.back ?? t("common.undo"), run: () => restore(d, r.before, { title: t("timeline.undone") }) } });
    return r;
  } catch (e) {
    toastError(e);
    return undefined;
  }
}

export async function goBack(d: InstData, e: TimelineEntry) {
  const yes = await confirm({
    title: t("timeline.goBackTitle", { when: nameOf(e) }),
    body: (
      <div class="col">
        <p>{t("timeline.goBackBody")}</p>
        <p>{t("timeline.goBackSafe")}</p>
      </div>
    ),
    confirm: t("timeline.goBack"),
    icon: "history",
  });
  if (yes && (await restore(d, e.id, { title: t("timeline.youAreAt", { when: nameOf(e) }) }))) setQuery({ p: null, vs: null });
}

export async function undoLast(d: InstData) {
  try {
    const r = (await runTask("timeline.undo", { instance: d.id })) as Restored;
    await d.content.refetch();
    setQuery({ p: null, vs: null });
    toast({ tone: "ok", title: t("timeline.undone"), body: t("timeline.changedFiles", { count: r.filesChanged }), action: { label: t("timeline.redo"), run: () => restore(d, r.before, { title: t("timeline.redone") }) } });
  } catch (e) {
    toastError(e);
  }
}

async function rename(d: InstData, e: TimelineEntry) {
  const label = await prompt({ title: t("timeline.nameTitle"), label: t("timeline.nameLabel"), value: e.label ?? "", placeholder: t("timeline.namePlaceholder"), confirm: t("common.save") });
  if (label !== undefined) await call("timeline.update", { instance: d.id, snapshot: e.id, label });
}

async function fork(d: InstData, snapshot: string) {
  const name = await prompt({ title: t("timeline.forkTitle"), label: t("timeline.forkLabel"), value: `${d.inst().name} 2`, confirm: t("timeline.create") });
  if (!name) return;
  const i = (await runTask("timeline.fork", { instance: d.id, snapshot, name })) as Instance;
  toast({ tone: "ok", title: t("timeline.forked", { name: i.name }), action: { label: t("common.open"), run: () => navigate(`/instance/${encodeURIComponent(i.id)}`) } });
}

export async function branch(d: InstData, tl: Timeline, from?: string) {
  const taken = new Set(tl.branches.map((b) => b.name));
  const name = await prompt({
    title: t("timeline.branchTitle"),
    label: t("timeline.branchLabel"),
    placeholder: t("timeline.branchPlaceholder"),
    confirm: t("timeline.create"),
    validate: (v) => (taken.has(v.trim()) ? t("timeline.branchTaken") : undefined),
  });
  if (!name) return;
  await runTask("timeline.branch", { instance: d.id, name, from: from ?? null });
  await d.content.refetch();
  setQuery({ p: null, vs: null });
  toast({ tone: "ok", title: t("timeline.onBranch", { name }) });
}

export async function switchTo(d: InstData, name: string) {
  await runTask("timeline.switchBranch", { instance: d.id, name });
  await d.content.refetch();
  setQuery({ p: null, vs: null });
  toast({ tone: "ok", title: t("timeline.onBranch", { name }) });
}

async function deleteBranch(d: InstData, name: string) {
  const yes = await confirm({ title: t("timeline.deleteBranchTitle", { name }), body: t("timeline.deleteBranchBody"), confirm: t("common.delete"), tone: "danger", icon: "trash-2" });
  if (yes) await call("timeline.deleteBranch", { instance: d.id, name });
}

export function branchMenu(d: InstData, tl: Timeline): MenuEntry[] {
  const others = tl.branches.filter((b) => !b.current);
  return [
    ...(others.length ? [{ title: t("timeline.branches") }] : []),
    ...(others.length ? tl.branches : []).map((b): MenuEntry => ({ label: b.name, icon: "git-branch", checked: b.current, disabled: !b.current && running(d), onSelect: () => (b.current ? undefined : switchTo(d, b.name)) })),
    others.length > 0 && { separator: true },
    { label: t("timeline.newBranch"), icon: "git-branch", disabled: running(d), onSelect: () => branch(d, tl) },
    ...others.map((b): MenuEntry => ({ label: t("timeline.deleteBranch", { name: b.name }), icon: "trash-2", tone: "danger", onSelect: () => deleteBranch(d, b.name) })),
  ];
}

async function forget(d: InstData, e: TimelineEntry) {
  const yes = await confirm({ title: t("timeline.deleteTitle"), body: t("timeline.deleteBody", { when: nameOf(e) }), confirm: t("common.delete"), tone: "danger", icon: "trash-2" });
  if (!yes) return;
  await call("timeline.delete", { instance: d.id, snapshots: [e.id] });
  setQuery({ p: null, vs: null });
}

export function pointMenu(d: InstData, tl: Timeline, e: TimelineEntry, more: { choose?: () => void } = {}): MenuEntry[] {
  const present = tl.head === e.id && !tl.pending;
  return [
    !present && { label: t("timeline.goBack"), icon: "history", disabled: running(d), onSelect: () => goBack(d, e) },
    !present && !!more.choose && { label: t("timeline.chooseParts"), icon: "list-filter", disabled: running(d), onSelect: more.choose },
    { label: t("timeline.compareWith"), icon: "git-compare", onSelect: () => setQuery({ p: e.id, vs: "pick" }) },
    { separator: true },
    { label: t("timeline.branchHere"), icon: "git-branch", disabled: running(d), onSelect: () => branch(d, tl, e.id) },
    { label: t("timeline.forkHere"), icon: "copy", onSelect: () => fork(d, e.id) },
    { label: t("timeline.brokeAfter"), icon: "scan-search", onSelect: () => navigate(`${d.at("timeline/search")}?good=${e.id}`) },
    { separator: true },
    { label: t(e.label ? "timeline.renamePoint" : "timeline.namePoint"), icon: "pencil", onSelect: () => rename(d, e) },
    !!e.label && { label: t("timeline.removeName"), icon: "eraser", onSelect: () => call("timeline.update", { instance: d.id, snapshot: e.id, label: "" }) },
    { label: t(e.pinned ? "timeline.unpin" : "timeline.pin"), icon: e.pinned ? "pin-off" : "pin", onSelect: () => call("timeline.update", { instance: d.id, snapshot: e.id, pinned: !e.pinned }) },
    { label: t("common.delete"), icon: "trash-2", tone: "danger", onSelect: () => forget(d, e) },
  ];
}

// ---- save this moment ----------------------------------------------------------------------

export function SaveDialog(props: { d: InstData; onClose: () => void }) {
  const [name, setName] = createSignal("");
  const [picked, setPicked] = createSignal<ReadonlySet<string>>(new Set());
  const worlds = useQuery("worlds.list", () => ({ instance: props.d.id }));
  const save = async () => {
    const r = (await runTask("timeline.snapshot", { instance: props.d.id, label: name().trim() || null, pinned: false, worlds: [...picked()] })) as { created: boolean };
    toast({ tone: "ok", title: t(r.created || name().trim() ? "timeline.saved" : "timeline.nothingNew") });
    props.onClose();
  };
  return (
    <Dialog
      open
      width={460}
      title={t("timeline.saveTitle")}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" icon="bookmark" onClick={save}>
            {t("common.save")}
          </Button>
        </>
      }
    >
      <form
        class="col gap-l"
        onSubmit={(e) => {
          e.preventDefault();
          save().catch(toastError);
        }}
      >
        <label class="label">
          <span>{t("timeline.nameLabel")}</span>
          <TextField value={name()} onInput={setName} placeholder={t("timeline.namePlaceholder")} maxLength={80} autofocus />
          <span class="hint">{t("timeline.saveHint")}</span>
        </label>
        <Show when={worlds()?.length}>
          <div class="label">
            <span>{t("timeline.saveWorlds")}</span>
            <span class="hint">{t("timeline.saveWorldsHint")}</span>
            <div class="tl-worlds">
              <For each={worlds()}>
                {(w) => {
                  const flip = () =>
                    setPicked((s) => {
                      const n = new Set(s);
                      n.has(w.folder) ? n.delete(w.folder) : n.add(w.folder);
                      return n;
                    });
                  return (
                    <div class="tl-pick" onClick={flip}>
                      <Checkbox checked={picked().has(w.folder)} onChange={flip} label={w.name} />
                      <span class="truncate">{w.name}</span>
                    </div>
                  );
                }}
              </For>
            </div>
          </div>
        </Show>
      </form>
    </Dialog>
  );
}

// ---- clean up ------------------------------------------------------------------------------

const POLICIES: Record<"less" | "normal" | "more", Required<Retention>> = {
  less: { keepLast: 10, daily: 7, weekly: 8 },
  normal: { keepLast: 40, daily: 14, weekly: 26 },
  more: { keepLast: 200, daily: 60, weekly: 104 },
};
type Policy = keyof typeof POLICIES;

export function CleanDialog(props: { d: InstData; usage: TimelineUsage; onClose: () => void }) {
  const known = (Object.keys(POLICIES) as Policy[]).find((k) => JSON.stringify(POLICIES[k]) === JSON.stringify({ ...POLICIES[k], ...props.usage.policy }));
  const [policy, setPolicy] = createSignal<Policy>(known ?? "normal");
  const [plan, setPlan] = createSignal<{ points: number; bytes: number }>();
  let ticket = 0;
  const prune = async (dryRun: boolean) => {
    const r = (await runTask("timeline.prune", { instance: props.d.id, policy: POLICIES[policy()], savePolicy: !dryRun, dryRun })) as { snapshots: Record<string, number>; freed: { bytes: number } };
    return { points: Object.values(r.snapshots).reduce((a, b) => a + b, 0), bytes: r.freed.bytes };
  };
  const look = async (p: Policy) => {
    const mine = ++ticket;
    setPolicy(p);
    setPlan();
    try {
      const r = await prune(true);
      if (mine === ticket) setPlan(r);
    } catch (e) {
      toastError(e);
    }
  };
  onMount(() => void look(policy()));
  const go = async () => {
    const r = await prune(false);
    toast({ tone: "ok", title: r.points || r.bytes ? t("timeline.cleaned", { count: r.points, size: bytes(r.bytes) }) : t("timeline.policySaved") });
    props.onClose();
  };
  return (
    <Dialog
      open
      width={520}
      title={t("timeline.cleanTitle")}
      onClose={props.onClose}
      footer={
        <>
          <Button onClick={props.onClose}>{t("common.cancel")}</Button>
          <Button tone="primary" disabled={!plan()} onClick={go}>
            {t(plan()?.points || plan()?.bytes ? "timeline.cleanGo" : "common.save")}
          </Button>
        </>
      }
    >
      <div class="col gap-l">
        <p class="soft">{t("timeline.cleanBody")}</p>
        <Segmented label={t("timeline.cleanTitle")} value={policy()} onChange={(p) => void look(p)} options={(Object.keys(POLICIES) as Policy[]).map((value) => ({ value, label: t(`timeline.keep_${value}`) }))} />
        <p class="muted">{t("timeline.policy", { last: num(POLICIES[policy()].keepLast), days: num(POLICIES[policy()].daily), weeks: num(POLICIES[policy()].weekly) })}</p>
        <Show when={plan()} fallback={<Skeleton h="22px" w="70%" />}>
          {(p) => <b>{p().points || p().bytes ? t("timeline.willFree", { count: p().points, size: bytes(p().bytes) }) : t("timeline.nothingToFree")}</b>}
        </Show>
      </div>
    </Dialog>
  );
}
